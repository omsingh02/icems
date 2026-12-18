//! Read-only commands. Each takes a `Ctx`, writes to `w`, and returns a user-facing message on failure.

mod account;
mod exams;
mod info;
mod money;
mod schedule;
mod study;
#[cfg(test)]
mod testkit;
#[cfg(test)]
mod tests;

pub use account::{login, logout, performance, profile};
pub use exams::{admit_card, exam_form, results, seating};
pub use info::{
    calendar, certificates, digilocker, exams_online, feedback, grievance, medical_leave,
    mentorship, notifications, placement, requests,
};
pub use money::fees;
pub use schedule::{attendance, timetable};
pub use study::{assignments, enrollment, lms};

use crate::http::{Me, Net, Res};
use crate::render::*;
use chrono::NaiveDate;
use serde_json::{json, Value};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

pub(crate) const PLAN_TTL: f64 = 12.0 * 3600.0;
pub(crate) const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

const ATT: &str = "corecampus/student/attendance/ctrl_myattendance.php";
const TT_BATCH: &str = "corecampus/student/schedulerand/ctrl_tt_report.php";
const TT_BRANCH: &str = "corecampus/student/schedulerandV1/controller/ctrl_tt_report_data_v1.php";
const RES: &str = "corecampus/student/grades/new/save/myreportcardSave.php";
const REPORT_CARD: &str = "corecampus/student/grades/new/save/myreportcardController.php";
const REPORT_CARD_PRINT: &str = "corecampus/admin/reports/new/save/cutlist_marksheetSave.php";
const SEAT: &str = "corecampus/student/seating_arrangement/seating_arrangementSave.php";
const FORM: &str = "corecampus/student/school/Ctrl_examform.php";
const ADMIT: &str = "corecampus/student/grades/new/save/admitCardController.php";
const ADMIT_PRINT: &str = "corecampus/admin/reports/new/save/cutlist_reportSave.php";
const CIRCULAR: &str = "corecampus/admin/circular_new/save/studCircularList_save.php";
const CIRCULAR_DETAIL: &str = "corecampus/admin/circular_new/save/circular_reportSave.php";
const FEES: &str = "corecampus/student/fees/save/all_fees_save.php";
const RECEIPT_GU: [(&str, &str); 3] = [
    ("1", "corecampus/admin/reports/gu_receipt.php"),
    ("2", "corecampus/admin/reports/gu_hostel_receipt.php"),
    ("3", "corecampus/admin/reports/gu_transport_receipt.php"),
];
const RECEIPT_MREI: [(&str, &str); 2] = [
    ("1", "corecampus/admin/reports/new_common_receipt.php"),
    (
        "2",
        "corecampus/admin/reports/new_common_hostel_receipt.php",
    ),
];
const RECEIPT_MISC: &str = "corecampus/admin/fees/new_common_miscellaneous_receipt.php";
const RECEIPT_LEDGER: &str = "corecampus/admin/reports/new_common_receipt_ledger.php";
const ENROLL: &str = "corecampus/student/school/common_course_reg_save.php";
const PROFILE_SLIP: &str = "corecampus/student/myprofile/myprofile_nw.php";
const UNDERTAKING: &str = "corecampus/student/fees/Controller/Ctrl_UndertakingStud.php";
const NEFT: &str = "corecampus/student/NEFTForm/ctrl_NEFT_Form.php";
const FEEDBACK_SAVE: &str = "corecampus/quiz/save_class_Feedback_Sha.php";
const FEEDBACK_EXIT: &str = "corecampus/quiz/ctrl_class_Feedback_Sha.php";
const SURVEY_CLS: &str = "corecampus/admin/new_survey/getClassesSurvey.php";
const SURVEY_Q: &str = "corecampus/student/new_survey/getClassesSurvey.php";
const GRIEVANCE: &str = "corecampus/student/grievance/grievance_student_manage.php";
const MENTOR: &str = "corecampus/student/proctor/save/proctor_communicationSave.php";
const MENTOR_YR: &str = "corecampus/admin/proctor/save/students_assigned_facultySave.php";
const REQ: &str = "corecampus/student/student_request_service/save/student_request_save.php";
const ASSIGN: &str = "corecampus/student/assignments/MY_ASSIGN_SAVE.php";
const LMS: &str = "corecampus/student/subjects/save/lms_studentSave.php";
const PLACE: &str = "corecampus/admin/placement_managment/save/placementmaster_save.php";
const CERT: &str = "corecampus/admin/certificate_angular/save/apply_certificateSave.php";
const MED_LEAVE: &str = "corecampus/student/attendance/new/save/apply_medical_leaveSave.php";
const NAD: &str = "corecampus/digilocker/nad_api.php";

/// What every command needs: the network, where the session lives, today's date, and the --json switch.
pub struct Ctx<'a> {
    pub net: &'a dyn Net,
    pub cfg: PathBuf,
    pub account: String,
    pub today: NaiveDate,
    pub json: bool,
}

impl<'a> Ctx<'a> {
    pub(crate) fn me(&self, refresh_profile: bool) -> Res<Me<'a>> {
        crate::http::context(self.net, &self.cfg, &self.account, refresh_profile)
    }

    pub(crate) fn day(&self, spec: Option<&str>) -> Res<NaiveDate> {
        parse_day(spec, self.today).ok_or_else(|| {
            format!(
                "invalid date {} (expected YYYY-MM-DD, today, yesterday, tomorrow, next, prev)",
                repr_s(spec.unwrap_or(""))
            )
        })
    }
}

pub(crate) fn target() -> Res<f64> {
    let raw = std::env::var("ICEMS_TARGET").unwrap_or_else(|_| "75".into());
    let val: f64 = raw
        .trim()
        .parse()
        .map_err(|_| format!("invalid ICEMS_TARGET {}: expected number", repr_s(&raw)))?;
    if !(1.0..=100.0).contains(&val) {
        return Err(format!(
            "invalid ICEMS_TARGET {}: must be between 1 and 100",
            repr_s(&raw)
        ));
    }
    Ok(val)
}

// --- small value helpers -----------------------------------------------------------

/// `v or ""` as text.
pub(crate) fn blank(v: &Value) -> String {
    if truthy(v) {
        pystr(v)
    } else {
        String::new()
    }
}

/// `str(d.get(k, ""))`: missing is empty, null is "None".
pub(crate) fn gs(d: &Value, k: &str) -> String {
    d.get(k).map_or_else(String::new, pystr)
}

/// `a or b` for text.
pub(crate) fn alt(a: String, b: String) -> String {
    if a.is_empty() {
        b
    } else {
        a
    }
}

/// `v if v else {}` for the object a command expects back.
pub(crate) fn obj(v: Option<&Value>) -> Value {
    v.filter(|x| truthy(x))
        .cloned()
        .unwrap_or_else(|| json!({}))
}

/// Replacement for `float(x or 0)`: unparseable values count as zero.
pub(crate) fn num(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        Value::String(s) => s.replace(',', "").trim().parse().unwrap_or(0.0),
        Value::Bool(b) => *b as i64 as f64,
        _ => 0.0,
    }
}

/// len(v or [])
pub(crate) fn plen(v: &Value) -> usize {
    match v {
        Value::Array(a) => a.len(),
        Value::Object(o) => o.len(),
        Value::String(s) => s.chars().count(),
        _ => 0,
    }
}

/// `v == 1` as Python sees it (True and 1.0 count).
pub(crate) fn is_one(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() == Some(1.0),
        _ => false,
    }
}

/// `a or b or ...` over values: the first truthy one, or Null.
pub(crate) fn first_truthy<'a>(vals: &[&'a Value]) -> &'a Value {
    vals.iter()
        .copied()
        .find(|v| truthy(v))
        .unwrap_or(&Value::Null)
}

/// json.dumps(v, sort_keys=sort) with Python's default separators.
pub(crate) fn pydumps(v: &Value, sort: bool) -> String {
    match v {
        Value::Array(a) => format!(
            "[{}]",
            a.iter()
                .map(|x| pydumps(x, sort))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Value::Object(m) => {
            let mut kv: Vec<(&String, &Value)> = m.iter().collect();
            if sort {
                kv.sort_by(|a, b| a.0.cmp(b.0));
            }
            format!(
                "{{{}}}",
                kv.iter()
                    .map(|(k, x)| format!("{}: {}", Value::String((*k).clone()), pydumps(x, sort)))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        }
        other => other.to_string(),
    }
}

/// Add or replace keys: `{**a, **b}`.
pub(crate) fn merge(mut a: Value, b: Value) -> Value {
    if let (Some(m), Value::Object(extra)) = (a.as_object_mut(), b) {
        for (k, v) in extra {
            m.insert(k, v);
        }
    }
    a
}

// --- requests and concurrency ------------------------------------------------------

/// Map `f` over `items` on up to `workers` threads, keeping the order of `items`.
pub(crate) fn par_map<T: Sync, R: Send>(
    workers: usize,
    items: &[T],
    f: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
    if items.is_empty() {
        return vec![];
    }
    let next = AtomicUsize::new(0);
    let out: Mutex<Vec<Option<R>>> = Mutex::new((0..items.len()).map(|_| None).collect());
    std::thread::scope(|s| {
        for _ in 0..workers.clamp(1, items.len()) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(x) = items.get(i) else { break };
                let r = f(x);
                out.lock().unwrap_or_else(|e| e.into_inner())[i] = Some(r);
            });
        }
    });
    out.into_inner()
        .unwrap_or_else(|e| e.into_inner())
        .into_iter()
        .flatten()
        .collect()
}

/// Run two jobs at once.
pub(crate) fn join2<A: Send, B: Send>(
    a: impl FnOnce() -> A + Send,
    b: impl FnOnce() -> B + Send,
) -> (A, B) {
    std::thread::scope(|s| {
        let (ha, hb) = (s.spawn(a), s.spawn(b));
        (
            ha.join().unwrap_or_else(|e| std::panic::resume_unwind(e)),
            hb.join().unwrap_or_else(|e| std::panic::resume_unwind(e)),
        )
    })
}

// --- shared building blocks --------------------------------------------------------

/// Aligned `key  value` lines; empty values are skipped.
pub(crate) fn kv(w: &mut dyn Write, pairs: &[(&str, String)]) {
    let rows: Vec<(&str, String)> = pairs
        .iter()
        .map(|(k, v)| (*k, v.split_whitespace().collect::<Vec<_>>().join(" ")))
        .filter(|(_, v)| !v.is_empty())
        .collect();
    let width = rows
        .iter()
        .map(|(k, _)| k.chars().count())
        .max()
        .unwrap_or(0);
    for (k, v) in rows {
        say!(w, "  {}  {v}", ljust(k, width));
    }
}

/// Write the PDF found inside a portal reply; portals sometimes pad the body with whitespace.
pub(crate) fn save_pdf(w: &mut dyn Write, path: &str, raw: &[u8], label: &str) -> Res<()> {
    let Some(idx) = raw.windows(4).position(|x| x == b"%PDF") else {
        return Err(format!(
            "{label} PDF not returned: {}",
            String::from_utf8_lossy(&raw[..raw.len().min(200)])
        ));
    };
    let abs = std::path::absolute(path).map_err(|e| format!("cannot write {path}: {e}"))?;
    if let Some(dir) = abs.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot write {path}: {e}"))?;
    }
    std::fs::write(&abs, &raw[idx..]).map_err(|e| format!("cannot write {path}: {e}"))?;
    say!(w, "saved {path} ({} bytes)", raw.len() - idx);
    Ok(())
}

/// `student_data` for the signed-in student; with `safe`, failures give an empty object.
pub(crate) fn stud_data(me: &Me, safe: bool) -> Res<Value> {
    if !truthy(&me.admno) || !truthy(&me.br_id) {
        return Ok(json!({}));
    }
    let p = json!({"admnum": me.admno, "client": me.client, "from": "app", "branch_id": me.br_id, "is_future_class": "", "method": "student_data"});
    match me.post_opt(ENROLL, p) {
        Ok(r) if r.is_object() => Ok(r),
        Ok(_) => Ok(json!({})),
        Err(_) if safe => Ok(json!({})),
        Err(e) => Err(e),
    }
}

/// Academic year bounds ("2026-2027" -> 2026-07-01..2027-06-30), or the current Jul-Jun year.
pub(crate) fn year_bounds(year: &str, today: NaiveDate) -> (String, String) {
    use chrono::Datelike;
    if let Some((a, b)) = year.trim().split_once('-') {
        let (a, b) = (a.trim(), b.trim());
        if [a, b]
            .iter()
            .all(|p| p.len() == 4 && p.bytes().all(|c| c.is_ascii_digit()))
        {
            return (format!("{a}-07-01"), format!("{b}-06-30"));
        }
    }
    let y0 = if today.month() >= 7 {
        today.year()
    } else {
        today.year() - 1
    };
    (format!("{y0}-07-01"), format!("{}-06-30", y0 + 1))
}

/// "Sem III" from "Btech Sem III", else the class name or id.
pub(crate) fn sem_label_from_class(cls_name: &str, fallback: &str) -> String {
    match sem_token(cls_name) {
        Some(t) => format!("Sem {t}"),
        None => [cls_name, fallback, "Class"]
            .into_iter()
            .find(|s| !s.is_empty())
            .unwrap_or("Class")
            .to_string(),
    }
}

pub(crate) fn dump_to(w: &mut dyn Write, v: Value) -> Res<()> {
    dump(w, &v);
    Ok(())
}
