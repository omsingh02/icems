//! Command-level tests: each runs a command against a scripted portal and checks what it prints.

use super::testkit::*;
use super::*;
use crate::http::fake::{j, Fake};
use crate::http::Res;
use serde_json::{json, Value};
use std::sync::Mutex;

fn unexpected(url: &str, p: &Value) -> Res<Vec<u8>> {
    Err(format!("unexpected request {url} {p}"))
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

#[test]
fn login_prompts_on_a_terminal_and_accepts_a_positional_otp() {
    let kit = Kit::new();
    // A fresh login: the saved session is replaced by the one the portal returns.
    let reply = kit.session()["response"].clone();
    std::fs::write(kit.tmp.0.join("icems").join("app_token"), "app-tok\n").unwrap();
    let mut s0 = kit.session();
    s0.as_object_mut().unwrap().remove("profile");
    crate::http::save_session(&kit.tmp.0.join("icems"), "default", &s0).unwrap();

    let seen = Mutex::new(vec![]);
    let net = Fake(|url: &str, p: &Value| {
        seen.lock().unwrap().push((
            url.rsplit("icloudems.com/").next().unwrap().to_string(),
            p.clone(),
        ));
        if url.ends_with("users/login") {
            j(json!({"message": "sent"}))
        } else if url.ends_with("users/login/validate") {
            j(reply.clone())
        } else if url.ends_with("users/personaldetails") {
            j(
                json!({"result": {"firstname": "Alex", "lastname": "Student", "academic_year": "2026-2027", "stu_class": "cls-3"}}),
            )
        } else {
            unexpected(url, p)
        }
    });
    let cx = kit.ctx(&net, false);
    let ask = || Some("654321\n".to_string());
    let (r, out) = capture(|w| login(&cx, w, "user@example.com", None, Some(&ask)));
    r.unwrap();
    assert!(out.contains("OTP sent to user@example.com"), "{out}");
    assert!(out.contains("logged in as Alex Student (A1)"), "{out}");
    let calls = seen.lock().unwrap();
    let urls: Vec<&str> = calls.iter().map(|c| c.0.as_str()).collect();
    assert_eq!(&urls[..2], ["users/login", "users/login/validate"]);
    assert!(
        calls[0].1.get("otp").is_none(),
        "the first call only asks for an OTP"
    );
    assert_eq!(calls[1].1["otp"], "654321");
    drop(calls);

    // Without a terminal the OTP request just reports how to continue; a positional OTP signs straight in.
    let (r, out) = capture(|w| login(&cx, w, "user@example.com", None, None));
    r.unwrap();
    assert!(out.contains("icems login user@example.com <code>"), "{out}");
    let (r, out) = capture(|w| login(&cx, w, "user@example.com", Some("111222"), None));
    r.unwrap();
    assert!(out.contains("logged in as Alex Student (A1)"), "{out}");
    let calls = seen.lock().unwrap();
    let validate = calls
        .iter()
        .rev()
        .find(|c| c.0 == "users/login/validate")
        .unwrap();
    assert_eq!(validate.1["otp"], "111222");
}

#[test]
fn attendance_default_and_daywise_cl_extra_skip_empty() {
    let kit = Kit::new();
    let net = Fake(|url: &str, p: &Value| {
        assert!(url.ends_with(ATT), "{url}");
        match s(&p["method"]) {
            "GetDailyReport" => j(json!({"AttendanceArray": {"2026-10-16": {
                "08:30 TO 09:20": {"subjectId": "CS101", "lec_type": "PP", "status": "CL", "isPresent": true},
                "09:20 TO 10:10": {"subjectId": "CS102", "lec_type": "PR", "status": "E", "isPresent": true},
                "10:10 TO 11:00": {"subjectId": "CS103", "lec_type": "PP", "status": "A", "isPresent": false},
                "11:00 TO 11:50": {"subjectId": "", "lec_type": "", "status": ""}
            }}})),
            "GetCourseWiseReport" => j(json!({
                "from_date": "2026-08-01", "to_date": "2026-12-18",
                "endrow": {"AttdPre": 30, "AttdAll": 40, "AttdPerc": 75.0},
                "table": {"0": {"sub_code": "CS101", "subname": "COA", "lec_type": "PP", "AttdPre": 30, "AttdAll": 40}}
            })),
            _ => unexpected(url, p),
        }
    });
    let cx = kit.ctx(&net, false);

    let (r, day) = capture(|w| attendance(&cx, w, Some("2026-10-16")));
    r.unwrap();
    assert!(day.contains("2 present · 1 absent"), "{day}");
    assert!(!day.contains("other"), "{day}");
    assert!(day.contains("✓ CL") && day.contains("✓ E"), "{day}");
    assert!(!day.contains("11:00–11:50"), "{day}");

    let (r, sum) = capture(|w| attendance(&cx, w, None));
    r.unwrap();
    assert!(sum.contains("Overall  30/40 classes = 75.0%"), "{sum}");
    assert!(sum.contains("On track (1)"), "{sum}");
    assert!(sum.contains("2 present · 1 absent"), "{sum}");
}

#[test]
fn timetable_empty_week_explains_holidays_and_seating() {
    let kit = Kit::new();
    let net = Fake(|url: &str, p: &Value| {
        if url.ends_with(TT_BRANCH) || url.ends_with(TT_BATCH) {
            return j(json!({"emp_timetable": {}}));
        }
        if url.ends_with(LMS) && s(&p["action"]) == "lmsCalendarData" {
            return j(
                json!({"calendarData": [{"cal_date": "2026-12-14", "calDesc": "Non Instructional Day"}, {"cal_date": "2026-12-15", "calDesc": "Non Instructional Day"}]}),
            );
        }
        if url.ends_with(SEAT) {
            return match s(&p["action"]) {
                "getMyExamSession" => {
                    j(json!({"examSessionArray": [{"sessionNameStore": "Fall 2026-27"}]}))
                }
                "getMyExam" => j(json!({"myExamArray": [{"exam_name": "ETE"}]})),
                "getMyExamDate" => j(json!({"myExamDateArray": [{"exam_date": "2026-12-16"}]})),
                "stud_seating_plan" => j(
                    json!({"arrange": [{"exam_date": "2026-12-16", "exam_time": "09:30:00", "exam_to_time": "12:30:00", "subject_name": "COA", "sub_code": "CS201", "room_no": "B-101", "seat_no": "12", "exam_name": "ETE"}]}),
                ),
                _ => unexpected(url, p),
            };
        }
        if url.starts_with("https://api.icloudems.com/") {
            return j(json!({"data": []}));
        }
        unexpected(url, p)
    });
    let cx = kit.ctx(&net, false);
    let (r, out) = capture(|w| timetable(&cx, w, Some("2026-12-16")));
    r.unwrap();
    assert!(out.contains("no regular classes"), "{out}");
    assert!(
        out.contains("2026-12-14..2026-12-15  Non Instructional Day"),
        "{out}"
    );
    assert!(out.contains("COA") && out.contains("room B-101"), "{out}");
}

#[test]
fn results_cold_start_fallback_and_save_pdf() {
    let kit = Kit::new();
    let net = Fake(|url: &str, p: &Value| {
        if url.ends_with(ENROLL) && s(&p["method"]) == "student_data" {
            return j(
                json!({"class": "Btech Sem III", "prev_details": [{"classid": "cls-2", "div": "Section-A", "academic_year": "", "class": "Btech Sem II"}]}),
            );
        }
        if url.ends_with(FORM) {
            return j(json!({"subex": []}));
        }
        if url.ends_with(REPORT_CARD_PRINT) {
            return Ok(b"\r\n %PDF-1.4\nmarksheet".to_vec());
        }
        if url.ends_with(REPORT_CARD) {
            if s(&p["semesterNumeric[]"]) == "2" {
                return j(
                    json!({"isResultPublish": true, "tempDataArray": [{"x": 1}], "marksheet_type": "1", "sub_exam_typeAA": "ses-2p", "class_id": "cls-2", "acad_year": "2025-2026"}),
                );
            }
            return j(json!({"isResultPublish": false, "tempDataArray": []}));
        }
        if url.ends_with(RES) {
            return match s(&p["action"]) {
                "allExamSession" => j(
                    json!({"getMyExamSession": [{"idsubexam": "ses-2", "subexamname": "Winter 2025-26"}]}),
                ),
                "getClass" | "getDivision" | "getMyExam" => {
                    j(json!({"getMyClass": [], "getMyDevision": [], "datalist": []}))
                }
                "searchNow" if s(&p["class_id"]) == "cls-2" && s(&p["exam_id"]) == "134" => j(
                    json!([{"subject_code": "CS102", "subject_name": "DSA - PP", "exams": [{"components": [{"component": "Mid Term Examination", "marks_display": "19.00/20"}]}]}]),
                ),
                _ => j(json!([])),
            };
        }
        unexpected(url, p)
    });
    let cx = kit.ctx(&net, false);

    let (r, out) = capture(|w| results(&cx, w, &[]));
    r.unwrap();
    assert!(out.contains("Sem II · 2026-2027 · Winter 2025-26"), "{out}");
    assert!(out.contains("19/20"), "{out}");
    assert!(
        out.contains("Official report card PDFs available: Sem 2"),
        "{out}"
    );
    assert!(
        kit.session()["plans"].get("v2:2026-2027").is_some(),
        "{}",
        kit.session()
    );

    let pdf = kit.tmp.0.join("sem2.pdf");
    let path = pdf.to_string_lossy().into_owned();
    let (r, out) = capture(|w| results(&cx, w, &["save".into(), "sem2".into(), path.clone()]));
    r.unwrap();
    assert_eq!(std::fs::read(&pdf).unwrap(), b"%PDF-1.4\nmarksheet");
    assert!(out.contains(&format!("saved {path}")), "{out}");
}

#[test]
fn admit_card_status_and_save_pdf() {
    let kit = Kit::new();
    let net = Fake(|url: &str, p: &Value| {
        if url.ends_with(ADMIT_PRINT) {
            return Ok(b"  \r\n\n%PDF-1.4\nbody".to_vec());
        }
        match s(&p["method"]) {
            "showSemester" => {
                j(json!({"sessionNameStore": [{"sessionNameStore": "Fall 2026-2027"}]}))
            }
            "showClasses" => j(
                json!({"selectedClassNameArray": [{"class_id": "cls-3", "sem_disp_name": "Sem III"}]}),
            ),
            "showSession" => {
                j(json!({"examNameArray": [{"id": "ETE==", "componentName": "ETE "}]}))
            }
            "SubmitForm" => j(json!({"finalClassListArray": [{
                "class_id": "cls-3", "acad_year": "2026-2027", "admitCardForExamType": "2",
                "admitCardForExamType_sessionNameStore": "Fall 2026-2027", "subexamtype_admitcard": ["ETE=="]
            }]})),
            _ => unexpected(url, p),
        }
    });
    let cx = kit.ctx(&net, false);

    let (r, out) = capture(|w| admit_card(&cx, w, &[]));
    r.unwrap();
    assert!(out.contains("ready  ETE  (Fall 2026-2027)"), "{out}");

    let pdf = kit.tmp.0.join("admit.pdf");
    let path = pdf.to_string_lossy().into_owned();
    let (r, out) = capture(|w| admit_card(&cx, w, &["save".into(), path.clone()]));
    r.unwrap();
    assert_eq!(std::fs::read(&pdf).unwrap(), b"%PDF-1.4\nbody");
    assert!(out.contains(&format!("saved {path}")), "{out}");
}

#[test]
fn fees_list_and_receipt_detail() {
    let kit = Kit::new();
    let net = Fake(|url: &str, p: &Value| {
        if url.ends_with(FEES) {
            if s(&p["method"]) == "getAllFeesDatas" {
                return j(json!({"tblDta": {"total_out_amt": 0}, "fees_list": []}));
            }
            if s(&p["module_id"]) == "1" {
                return j(
                    json!({"finalReceiptArray": [{"transid": "99", "trans_id": "99", "rec_no": "R-99", "paid_date": "01/08/2026", "amount": "50000", "mode": "UPI", "acadYear": "2026-2027", "moduleId": "1"}]}),
                );
            }
            return j(json!({"finalReceiptArray": []}));
        }
        if url.ends_with(NEFT) {
            return j(
                json!({"neft_data": [{"submitDate": "2026-07-15", "type_of_loan": "Self", "amount": "50000", "trans_no": "UTR123", "reconc": "Yes"}]}),
            );
        }
        if url.ends_with(UNDERTAKING) {
            return j(json!({"is_fee_pending": 0, "status": "signed"}));
        }
        if url.contains("receipt") {
            return Ok("<div><h2>FEE RECEIPT</h2><p>Paid ₹50,000</p></div>"
                .as_bytes()
                .to_vec());
        }
        unexpected(url, p)
    });
    let cx = kit.ctx(&net, false);

    let (r, out) = capture(|w| fees(&cx, w, &[]));
    r.unwrap();
    assert!(out.contains("no pending dues"), "{out}");
    assert!(out.contains("R-99") && out.contains("01/08/2026"), "{out}");
    assert!(out.contains("UTR123") && out.contains("Yes"), "{out}");

    let (r, out) = capture(|w| fees(&cx, w, &["R-99".into()]));
    r.unwrap();
    assert!(
        out.contains("FEE RECEIPT") && out.contains("Paid ₹50,000"),
        "{out}"
    );
}
