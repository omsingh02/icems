//! Attendance and the weekly timetable.

use super::*;
use chrono::Datelike;
use indexmap::IndexMap;
use std::collections::BTreeSet;

pub(crate) struct Subject {
    pub name: String,
    pub parts: IndexMap<String, (i64, i64)>,
    pub avg: f64,
    pub detail: String,
}

/// Course-wise attendance, one entry per subject with its PP/PR parts.
pub(crate) fn group_attendance(r: &Value) -> Vec<Subject> {
    let mut subjects: IndexMap<String, Subject> = IndexMap::new();
    for x in values(&r["table"]) {
        let key = or_str(x, &["sub_code", "subname"]);
        let name = x.get("subname").map_or_else(|| key.clone(), pystr);
        let sub = subjects.entry(key).or_insert_with(|| Subject {
            name,
            parts: IndexMap::new(),
            avg: 0.0,
            detail: String::new(),
        });
        sub.parts.insert(
            pystr(&x["lec_type"]),
            (pyint(&x["AttdPre"]), pyint(&x["AttdAll"])),
        );
    }
    for sub in subjects.values_mut() {
        let counted: Vec<f64> = sub
            .parts
            .values()
            .filter(|(_, d)| *d != 0)
            .map(|(p, d)| *p as f64 / *d as f64)
            .collect();
        sub.avg = if counted.is_empty() {
            0.0
        } else {
            counted.iter().sum::<f64>() / counted.len() as f64 * 100.0
        };
        sub.detail = sub
            .parts
            .iter()
            .map(|(k, (p, d))| format!("{k} {p}/{d}"))
            .collect::<Vec<_>>()
            .join(" · ");
    }
    subjects.into_values().collect()
}

fn has_subject(x: &Value) -> bool {
    !pick(x, &["subjectId", "sub_code", "subname"]).is_empty()
}

/// Day -> its slots sorted by time, keeping only days that have real classes.
fn real_days(r: &Value) -> IndexMap<String, Vec<(String, Value)>> {
    let mut days = IndexMap::new();
    for (day, slots) in r["AttendanceArray"].as_object().into_iter().flatten() {
        let Some(map) = slots.as_object() else {
            continue;
        };
        if map.values().any(has_subject) {
            let mut v: Vec<(String, Value)> =
                map.iter().map(|(k, x)| (k.clone(), x.clone())).collect();
            v.sort_by(|a, b| a.0.cmp(&b.0));
            days.insert(day.clone(), v);
        }
    }
    days
}

fn render_day_attendance(
    w: &mut dyn Write,
    days: &IndexMap<String, Vec<(String, Value)>>,
    today: NaiveDate,
) {
    for (day, slots) in days {
        let real: Vec<&(String, Value)> = slots.iter().filter(|(_, x)| has_subject(x)).collect();
        if real.is_empty() {
            continue;
        }
        let present = |x: &Value| x["isPresent"] == Value::Bool(true);
        let st = |x: &Value| {
            x.get("status").map_or_else(String::new, |v| {
                if truthy(v) {
                    pystr(v)
                } else {
                    String::new()
                }
            })
        };
        let n_pres = real
            .iter()
            .filter(|(_, x)| present(x) || ["P", "CL", "E"].contains(&st(x).as_str()))
            .count() as i64;
        let n_abs = real
            .iter()
            .filter(|(_, x)| x["isPresent"] == Value::Bool(false) || (st(x) == "A" && !present(x)))
            .count() as i64;
        let mut counts = vec![paint("32", &format!("{n_pres} present"))];
        if n_abs > 0 {
            counts.push(paint("31", &format!("{n_abs} absent")));
        }
        let other = real.len() as i64 - n_pres - n_abs;
        if other != 0 {
            counts.push(format!("{other} other"));
        }
        let Some(date) = iso(day) else { continue };
        let (label, rel) = when(date, today);
        say!(w, "{} · {rel}   {}", paint("1", &label), counts.join(" · "));
        for (t, x) in real {
            let s = st(x);
            let mark = if s == "P" {
                paint("32", "✓   ")
            } else if present(x) || s == "CL" || s == "E" {
                paint("32", &format!("✓ {}", ljust(&s, 2)))
            } else if s == "A" {
                paint("31", "✗   ")
            } else {
                paint("33", &ljust(if s.is_empty() { "?" } else { &s }, 4))
            };
            let kind = pick(x, &["lec_type"]);
            let subj = pick(x, &["subjectId", "subname", "sub_code"]);
            let kind = if kind.is_empty() {
                String::new()
            } else {
                format!(" ({kind})")
            };
            say!(w, "  {mark}  {}  {subj}{kind}", t.replace(" TO ", "–"));
        }
    }
}

fn todo(parts: &[(i64, i64)], t: f64) -> String {
    let g = gap(parts, t);
    let each = if parts.iter().filter(|p| p.1 != 0).count() > 1 {
        " of each"
    } else {
        ""
    };
    if g > 0 {
        format!("attend {g}{each}")
    } else {
        format!("can miss {}{each}", -g)
    }
}

pub fn attendance(cx: &Ctx, w: &mut dyn Write, date: Option<&str>) -> Res<()> {
    let me = cx.me(false)?;
    me.need(&["admno", "br_id", "year"])?;
    let p = json!({"from": "app", "admno": me.admno, "client": me.client, "branch_id": me.br_id, "year": me.year});
    if date.is_some() {
        let d = cx.day(date)?.format("%Y-%m-%d").to_string();
        let r = me.post(
            ATT,
            merge(
                p,
                json!({"method": "GetDailyReport", "from_date": d, "to_date": d}),
            ),
        )?;
        if cx.json {
            return dump_to(w, r);
        }
        let days = real_days(&r);
        if days.is_empty() {
            say!(w, "no attendance recorded for {d}");
            return Ok(());
        }
        render_day_attendance(w, &days, cx.today);
        return Ok(());
    }

    me.need(&["class_id"])?;
    let today_s = cx.today.format("%Y-%m-%d").to_string();
    let (cw, dy) = join2(
        || {
            me.post(ATT, merge(p.clone(), json!({"method": "GetCourseWiseReport", "curyear": me.year, "classid": me.class_id})))
        },
        || {
            me.post_opt(
                ATT,
                merge(
                    p.clone(),
                    json!({"method": "GetDailyReport", "from_date": today_s, "to_date": today_s}),
                ),
            )
        },
    );
    let r = cw?;
    let day_r = dy.ok().filter(truthy).unwrap_or_else(|| json!({}));
    if cx.json {
        return dump_to(w, json!({"coursewise": r, "today": day_r}));
    }

    let target_pct = target()?;
    let t = target_pct.min(99.9) / 100.0;
    let end = &r["endrow"];
    let (pre, tot) = (pyint(&end["AttdPre"]), pyint(&end["AttdAll"]));
    let subjects = group_attendance(&r);

    let span = format!("{} – {}", pystr(&r["from_date"]), pystr(&r["to_date"]));
    say!(
        w,
        "{}   (target {}%)",
        paint("1", &format!("Attendance  {span}")),
        fmt_g(target_pct)
    );
    let overall = if tot != 0 {
        pre as f64 / tot as f64 * 100.0
    } else {
        0.0
    };
    let perc = end
        .get("AttdPerc")
        .map_or_else(|| pyfloat(round2(overall)), pystr);
    say!(
        w,
        "Overall  {pre}/{tot} classes = {perc}%  {}  {}",
        bar(overall, 20),
        todo(&[(pre, tot)], t)
    );
    for (name, below) in [
        (format!("Below {}%", fmt_g(target_pct)), true),
        ("On track".to_string(), false),
    ] {
        let mut group: Vec<&Subject> = subjects
            .iter()
            .filter(|x| (x.avg < target_pct) == below)
            .collect();
        group.sort_by(|a, b| a.avg.total_cmp(&b.avg));
        if !group.is_empty() {
            say!(w, "\n{}", paint("1", &format!("{name} ({})", group.len())));
        }
        for x in group {
            let colour = if below { "31" } else { "32" };
            let pct = paint(colour, &format!("{:>5.1}%", x.avg));
            let parts: Vec<(i64, i64)> = x.parts.values().copied().collect();
            say!(
                w,
                "  {} {pct}  {} {}  {}",
                paint(colour, &bar(x.avg, 10)),
                ljust(&todo(&parts, t), 22),
                x.name,
                paint("2", &x.detail)
            );
        }
    }
    say!(
        w,
        "{}",
        paint(
            "2",
            "\nSubject % = mean of PP and PR; 'of each' = that many classes in both."
        )
    );

    let today_days = real_days(&day_r);
    if !today_days.is_empty() {
        say!(w);
        render_day_attendance(w, &today_days, cx.today);
    }
    Ok(())
}

pub(crate) fn fetch_timetable(me: &Me, mon: NaiveDate) -> Res<Value> {
    let p = json!({"from": "app", "empid": "", "br_id": me.br_id, "admno": me.admno, "client": me.client, "acadyr": me.year});
    let known = me.sess().get("tt_branchwise").and_then(Value::as_bool);
    let branchwise = match known {
        Some(b) => b,
        None => {
            let f = me.post(
                TT_BRANCH,
                merge(p.clone(), json!({"method": "getbatchwisebranchwiseflow"})),
            )?;
            let b = pystr(&f["enble_batch_wise_course_flow"]) == "1";
            me.sess()["tt_branchwise"] = Value::Bool(b);
            me.sess_save()?;
            b
        }
    };
    let body = merge(
        p,
        json!({"action": "wdefault", "method": "getData", "room": "", "startDate": mon.format("%Y-%m-%d").to_string(), "endDate": (mon + chrono::Duration::days(6)).format("%Y-%m-%d").to_string()}),
    );
    let (primary, alt) = if branchwise {
        (TT_BRANCH, TT_BATCH)
    } else {
        (TT_BATCH, TT_BRANCH)
    };
    let r = me
        .post(primary, body.clone())
        .or_else(|_| me.post(alt, body.clone()))?;
    if r.get("emp_timetable").is_none() {
        let r_alt = me.post_opt(alt, body)?;
        if r_alt.get("emp_timetable").is_some() {
            return Ok(r_alt);
        }
    }
    Ok(if r.is_object() { r } else { json!({}) })
}

/// Holidays, LMS calendar notes, and exams falling inside a week.
fn week_context(me: &Me, mon: NaiveDate, sun: NaiveDate) -> (Vec<(String, String)>, Vec<Value>) {
    let (lo, hi) = (
        mon.format("%Y-%m-%d").to_string(),
        sun.format("%Y-%m-%d").to_string(),
    );
    let (hol, (lms_cal, seat)) = join2(
        || {
            me.api("calendar/getholiday", json!({"br_id": me.br_id, "fromdate": lo, "todate": hi, "lastmodifiedby": me.email}))
        },
        || {
            join2(
                || {
                    me.post_opt(LMS, json!({"client": me.client, "From": "App", "action": "lmsCalendarData", "curyear": me.year, "brid": me.br_id, "admno": me.admno}))
                },
                || super::exams::fetch_seating(me),
            )
        },
    );
    let mut notes: BTreeSet<(String, String)> = BTreeSet::new();
    if let Ok(h) = hol {
        for x in api_rows(&h) {
            let d = head(&pick(&x, &["date", "holiday_date", "from_date"]), 10);
            let lbl = pick(&x, &["description", "holiday_name", "title", "name"]);
            if lo <= d && d <= hi && !lbl.is_empty() {
                notes.insert((d, lbl));
            }
        }
    }
    if let Ok(cal) = lms_cal {
        for x in items(&cal["calendarData"])
            .iter()
            .chain(items(&cal["holidays"]))
        {
            if !x.is_object() {
                continue;
            }
            let d = head(
                &pick(x, &["date", "cal_date", "start_date", "from_date"]),
                10,
            );
            let lbl = pick(
                x,
                &["calDesc", "description", "title", "name", "type", "dayType"],
            );
            if lo <= d
                && d <= hi
                && !lbl.is_empty()
                && !["instructional day", "working day"].contains(&lbl.to_lowercase().as_str())
            {
                notes.insert((d, lbl));
            }
        }
    }
    let exams = seat
        .unwrap_or_default()
        .into_iter()
        .filter(|x| {
            (lo.as_str()..=hi.as_str()).contains(&head(&blank(&x["exam_date"]), 10).as_str())
        })
        .collect();
    (
        collapse_spans(&notes.into_iter().collect::<Vec<_>>()),
        exams,
    )
}

pub fn timetable(cx: &Ctx, w: &mut dyn Write, date: Option<&str>) -> Res<()> {
    let me = cx.me(false)?;
    me.need(&["admno", "br_id", "year"])?;
    let d = cx.day(date)?;
    let mon = d - chrono::Duration::days(d.weekday().num_days_from_monday() as i64);
    let sun = mon + chrono::Duration::days(6);
    let r = fetch_timetable(&me, mon)?;
    let tt = &r["emp_timetable"];
    let days: Vec<(&str, Vec<Value>)> = DAYS
        .iter()
        .map(|day| {
            let mut es = items(&tt[*day]).to_vec();
            es.sort_by_cached_key(slot_from);
            (*day, es)
        })
        .collect();
    let n: usize = days.iter().map(|(_, es)| es.len()).sum();
    if cx.json {
        return dump_to(w, r);
    }

    let head_s = format!(
        "Week of {} {} – {} {}",
        mon.day(),
        mon.format("%b"),
        sun.day(),
        sun.format("%b %Y")
    );
    if n == 0 {
        say!(w, "{}   no regular classes", paint("1", &head_s));
        let (cal_notes, exams) = week_context(&me, mon, sun);
        for (span, lbl) in cal_notes {
            say!(w, "  {span}  {lbl}");
        }
        if !exams.is_empty() {
            say!(w, "\n{}", paint("1", "Scheduled exams this week"));
            for x in exams {
                let (label, rel) = when(
                    iso(&pystr(&x["exam_date"])).ok_or("unexpected exam date in seating plan")?,
                    cx.today,
                );
                say!(
                    w,
                    "  {label}  {}–{}  {}  room {} · seat {}  {}",
                    head(&pystr(&x["exam_time"]), 5),
                    head(&pystr(&x["exam_to_time"]), 5),
                    pystr(&x["subject_name"]),
                    pystr(&x["room_no"]),
                    pystr(&x["seat_no"]),
                    paint("2", &rel)
                );
            }
        }
        return Ok(());
    }

    say!(w, "{}   {n} periods", paint("1", &head_s));
    for (_, es) in &days {
        let (Some(first), Some(last)) = (es.first(), es.last()) else {
            continue;
        };
        struct Block {
            key: (String, String, String, String),
            from: String,
            to: String,
            n: usize,
        }
        let mut blocks: Vec<Block> = vec![];
        for e in es {
            let key = (
                slot_title(e),
                gs(e, "lectType"),
                gs(e, "roomno"),
                slot_teacher(e),
            );
            match blocks.last_mut() {
                Some(b) if b.key == key && mins(&slot_from(e)) - mins(&b.to) <= 10 => {
                    b.to = slot_to(e);
                    b.n += 1;
                }
                _ => blocks.push(Block {
                    key,
                    from: slot_from(e),
                    to: slot_to(e),
                    n: 1,
                }),
            }
        }
        let date = iso(&slot_date(first))
            .ok_or_else(|| format!("unexpected date in timetable: {}", slot_date(first)))?;
        let (label, rel) = when(date, cx.today);
        say!(
            w,
            "\n{} · {rel}   {} periods, {}–{}",
            paint("1", &label),
            es.len(),
            slot_from(first),
            slot_to(last)
        );
        for b in blocks {
            let (name, kind, room, who) = &b.key;
            let times = if b.n > 1 {
                format!(" ×{}", b.n)
            } else {
                String::new()
            };
            let meta = [room.as_str(), who.as_str()]
                .into_iter()
                .filter(|x| !x.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            let meta = if meta.is_empty() {
                String::new()
            } else {
                format!("   {meta}")
            };
            say!(w, "  {}–{}  {name} ({kind}){times}{meta}", b.from, b.to);
        }
    }
    let free: Vec<&str> = days
        .iter()
        .filter(|(_, es)| es.is_empty())
        .map(|(d, _)| *d)
        .collect();
    if !free.is_empty() {
        say!(w, "\nNo classes: {}", free.join(", "));
    }
    Ok(())
}
