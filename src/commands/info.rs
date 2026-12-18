//! Calendar, circulars, and the student-services lists: feedback, mentorship, grievances, requests,
//! online exams, placement, certificates, medical leave, and DigiLocker.

use super::*;
use std::collections::BTreeSet;

fn join<T>(h: std::thread::ScopedJoinHandle<'_, T>) -> T {
    h.join().unwrap_or_else(|e| std::panic::resume_unwind(e))
}

/// `r or {}`
fn or_obj(r: Value) -> Value {
    if truthy(&r) {
        r
    } else {
        json!({})
    }
}

/// `r or []`
fn or_list(r: Value) -> Value {
    if truthy(&r) {
        r
    } else {
        json!([])
    }
}

/// `(v.get("data") if isinstance(v, dict) else v) or []`
fn data_rows(v: &Value) -> &[Value] {
    if v.is_object() {
        items(&v["data"])
    } else {
        items(v)
    }
}

/// Print an aligned table, optionally indented by two spaces.
fn table(w: &mut dyn Write, rows: &[Vec<String>], indent: bool) {
    for ln in grid(rows) {
        if indent {
            say!(w, "  {ln}");
        } else {
            say!(w, "{ln}");
        }
    }
}

// --- calendar ---------------------------------------------------------------------

pub fn calendar(cx: &Ctx, w: &mut dyn Write) -> Res<()> {
    let me = cx.me(false)?;
    me.need(&["br_id", "admno", "year"])?;
    let (lo, hi) = year_bounds(&pystr(&me.year), cx.today);
    let range =
        json!({"br_id": me.br_id, "fromdate": lo, "todate": hi, "lastmodifiedby": me.email});
    let lms_p = json!({"client": me.client, "From": "App", "action": "lmsCalendarData", "curyear": me.year, "brid": me.br_id, "admno": me.admno});
    let (hol_r, (evt_r, lms_r)) = join2(
        || me.api("calendar/getholiday", range.clone()),
        || {
            join2(
                || me.api("calendar/getevent", range.clone()),
                || me.post_opt(LMS, lms_p),
            )
        },
    );
    let (hol_r, evt_r) = (hol_r?, evt_r?);
    let lms_r = or_obj(lms_r.unwrap_or(Value::Null));
    if cx.json {
        return dump_to(
            w,
            json!({"holidays": hol_r, "events": evt_r, "academic": lms_r}),
        );
    }

    let collect = |rows: Vec<Value>,
                   extra: &Value,
                   date_keys: &[&str],
                   name_keys: &[&str]|
     -> BTreeSet<(String, String)> {
        rows.iter()
            .chain(items(extra))
            .filter(|x| x.is_object())
            .map(|x| (head(&pick(x, date_keys), 10), pick(x, name_keys)))
            .filter(|(d, name)| !d.is_empty() && !name.is_empty())
            .collect()
    };
    let holidays = collect(
        api_rows(&hol_r),
        &lms_r["holidays"],
        &["date", "holiday_date", "from_date"],
        &["description", "holiday_name", "title", "name"],
    );
    let events = collect(
        api_rows(&evt_r),
        &lms_r["events"],
        &["date", "event_date", "start_date"],
        &["description", "event_name", "title", "name"],
    );
    let mut acad: BTreeSet<(String, String)> = items(&lms_r["calendarData"])
        .iter()
        .filter(|x| x.is_object())
        .map(|x| {
            (
                head(
                    &pick(x, &["date", "cal_date", "start_date", "from_date"]),
                    10,
                ),
                pick(
                    x,
                    &["calDesc", "description", "title", "name", "type", "dayType"],
                ),
            )
        })
        .filter(|(d, lbl)| {
            !d.is_empty()
                && !lbl.is_empty()
                && !["instructional day", "working day"].contains(&lbl.to_lowercase().as_str())
        })
        .collect();
    acad.retain(|x| !holidays.contains(x) && !events.contains(x));

    let mut printed = false;
    for (title, set) in [
        ("Holidays", &holidays),
        ("Events", &events),
        ("Academic schedule", &acad),
    ] {
        if set.is_empty() {
            continue;
        }
        printed = true;
        say!(w, "{}", paint("1", title));
        let sorted: Vec<(String, String)> = set.iter().cloned().collect();
        for (span, lbl) in collapse_spans(&sorted) {
            say!(w, "  {} {lbl}", ljust(&span, 22));
        }
        say!(w);
    }
    if !printed {
        say!(w, "no holidays or events {lo}..{hi}");
    }
    Ok(())
}

// --- notifications and circulars ---------------------------------------------------

pub fn notifications(cx: &Ctx, w: &mut dyn Write, id: Option<&str>) -> Res<()> {
    let me = cx.me(false)?;
    me.need(&["admno"])?;
    if let Some(cid) = id.filter(|s| !s.is_empty()) {
        let r = me.post(CIRCULAR_DETAIL, json!({"client": me.client, "from": "app", "action": "getCircularData", "admnum": me.admno, "id": cid}))?;
        if cx.json {
            return dump_to(w, r);
        }
        let data = if r["getCircularData"].is_object() {
            &r["getCircularData"]
        } else if r.is_object() {
            &r
        } else {
            &Value::Null
        };
        say!(
            w,
            "{}",
            paint(
                "1",
                &alt(
                    pick(data, &["circularTitle", "title", "subject"]),
                    format!("Circular {cid}")
                )
            )
        );
        kv(
            w,
            &[
                ("Date", pick(data, &["circularDate", "date"])),
                ("From", pick(data, &["senderName", "sender", "department"])),
            ],
        );
        for ln in html_text(&pick(data, &["template", "description", "body", "message"])) {
            say!(w, "  {ln}");
        }
        let doc = pick(data, &["documentUrl", "doc_url", "attachment"]);
        if !doc.is_empty() {
            say!(w, "\n  Attachment: {doc}");
        }
        return Ok(());
    }

    let today = cx.today;
    let (lo, hi) = (
        (today - chrono::Duration::days(180))
            .format("%Y-%m-%d")
            .to_string(),
        today.format("%Y-%m-%d").to_string(),
    );
    let circ_p = json!({"client": me.client, "from": "app", "action": "studCircularList", "admnum": me.admno, "from_date": lo, "to_date": hi, "length": "-1"});
    let (nr, cr) = join2(
        || me.api("notifications/user/get", json!({})),
        || me.post_opt(CIRCULAR, circ_p),
    );
    let nr = nr?;
    let cr = or_obj(cr.unwrap_or(Value::Null));
    if cx.json {
        return dump_to(w, json!({"notifications": nr, "circulars": cr}));
    }

    let notifs = api_rows(&nr);
    let circs: &[Value] = if cr.is_object() {
        items(first_truthy(&[&cr["data"], &cr["circulars"]]))
    } else {
        items(&cr)
    };
    if notifs.is_empty() && circs.is_empty() {
        say!(w, "no notifications or circulars");
        return Ok(());
    }
    if !notifs.is_empty() {
        say!(
            w,
            "{}",
            paint("1", &format!("Notifications ({})", notifs.len()))
        );
        for x in notifs.iter().filter(|x| x.is_object()) {
            let dt = head(&or_str(x, &["created_at", "date"]), 16);
            say!(
                w,
                "  {} {}",
                ljust(&dt, 17),
                pick(x, &["title", "subject", "message", "description"])
            );
        }
    }
    if !circs.is_empty() {
        if !notifs.is_empty() {
            say!(w);
        }
        say!(w, "{}", paint("1", &format!("Circulars ({})", circs.len())));
        let squash =
            |v: &Value| unescape(&pystr(v).split_whitespace().collect::<Vec<_>>().join(" "));
        let mut rows = vec![vec![
            "ID".to_string(),
            "Date".into(),
            "Title".into(),
            "From".into(),
        ]];
        for x in circs {
            if let Some(a) = x.as_array().filter(|a| a.len() >= 5) {
                let id_s = pystr(if a.len() > 8 && !a[8].is_null() {
                    &a[8]
                } else {
                    &a[0]
                });
                let sender = squash(&a[1]);
                let sender = if sender.is_empty() || sender == "()" {
                    "–".to_string()
                } else {
                    sender
                };
                rows.push(vec![id_s, head(&pystr(&a[4]), 16), squash(&a[3]), sender]);
            } else if x.is_object() {
                rows.push(vec![
                    pick(x, &["circular_id", "id"]),
                    head(&pick(x, &["circular_date", "date"]), 16),
                    unescape(&pick(x, &["title", "subject"])),
                    alt(unescape(&pick(x, &["sender", "from"])), "–".into()),
                ]);
            }
        }
        table(w, &rows, true);
        say!(
            w,
            "{}",
            paint("2", "\nRun `icems notifications <id>` to read a circular.")
        );
    }
    Ok(())
}

// --- student services ------------------------------------------------------------

pub fn feedback(cx: &Ctx, w: &mut dyn Write) -> Res<()> {
    let me = cx.me(false)?;
    me.need(&["admno", "br_id"])?;
    let year = blank(&me.year);
    let base =
        json!({"client": me.client, "from": "app", "branch_id": me.br_id, "admnum": me.admno});
    let ask = |path: &str, extra: Value| me.post_opt(path, merge(base.clone(), extra));
    let (ask_r, year_r) = (&ask, &year);

    let (cls, turns, forms, ce, surv) = std::thread::scope(|s| -> Res<_> {
        let h_cls = s.spawn(move || {
            ask_r(
                SURVEY_CLS,
                json!({"method": "getclasses", "academicYear": year_r}),
            )
        });
        let h_surv = s.spawn(move || ask_r(SURVEY_Q, json!({"method": "getQuestionListData"})));
        let cls = or_list(join(h_cls)?);
        let cid = if truthy(&me.class_id) {
            pystr(&me.class_id)
        } else {
            match cls.get(0) {
                Some(c) if c.is_object() => pystr(&c["id"]),
                _ => String::new(),
            }
        };
        let (cid_turns, cid_exit) = (cid.clone(), cid.clone());
        let h_turns = s.spawn(move || {
            ask_r(
                FEEDBACK_SAVE,
                json!({"action": "getTurnDetail", "classid": cid_turns, "year": year_r}),
            )
        });
        let h_ce = s.spawn(move || ask_r(FEEDBACK_EXIT, json!({"method": "default", "classid": cid_exit, "year": year_r, "feedback_turn": "", "feedback_level": "0"})));
        let turns = or_list(join(h_turns)?);
        let tps: Vec<Value> = items(&turns)
            .iter()
            .filter(|t| truthy(&t["tp"]))
            .map(|t| t["tp"].clone())
            .collect();
        let replies = par_map(3, &tps, |tp| {
            ask(
                FEEDBACK_SAVE,
                json!({"action": "index", "classid": cid, "year": year, "turn": tp}),
            )
        })
        .into_iter()
        .collect::<Res<Vec<Value>>>()?;
        let mut forms = serde_json::Map::new();
        for (tp, f) in tps.iter().zip(replies) {
            forms.insert(pystr(tp), f);
        }
        let ce = join(h_ce)?;
        let surv = join(h_surv)?;
        Ok((cls, turns, Value::Object(forms), ce, surv))
    })?;
    if cx.json {
        return dump_to(
            w,
            json!({"classes": cls, "turns": turns, "forms": forms, "course_exit": ce, "survey": surv}),
        );
    }

    for c in items(&cls).iter().filter(|c| c.is_object()) {
        say!(
            w,
            "{} ({})",
            paint("1", &gs(c, "classes")),
            gs(c, "sem_disp_name")
        );
    }
    if !truthy(&turns) {
        say!(w, "  Class feedback: none");
    }
    for t in items(&turns) {
        let tp = t.get("tp").map_or_else(String::new, pystr);
        let f = obj(forms.get(tp.as_str()));
        let state = if truthy(&f["feedback_submitted"]) {
            "submitted".to_string()
        } else if is_one(&f["status"]) {
            "open".into()
        } else {
            alt(blank(&f["message"]), "closed".into())
        };
        let name = t
            .get("turn_name")
            .map_or_else(|| format!("Turn {tp}"), pystr);
        say!(
            w,
            "  {name}: {state} · {} subjects · {} questions",
            plen(&f["Subjects"]),
            plen(&f["THQuestion"])
        );
        for s in items(&f["Subjects"]) {
            let fac = full_name(s, &[&["EmpFirstName", "EmpMiddleName", "EmpLastName"]]);
            say!(
                w,
                "    [{}] {} — {fac}",
                gs(s, "LectType"),
                gs(s, "SubName")
            );
        }
    }
    if ce.is_object() && truthy(&ce["msg"]) {
        say!(w, "  Course exit: {}", pystr(&ce["msg"]));
    }
    if surv.is_object() {
        let open = if truthy(&surv["studentFeedback"]) {
            "open"
        } else {
            "closed"
        };
        say!(
            w,
            "  Survey: {open} ({} questions)",
            plen(&surv["questions"])
        );
    }
    Ok(())
}

pub fn mentorship(cx: &Ctx, w: &mut dyn Write) -> Res<()> {
    let me = cx.me(false)?;
    me.need(&["admno", "br_id", "year"])?;
    let yrs_p = json!({"client": me.client, "from": "app", "action": "index", "admnum": me.admno, "br_id": me.br_id});
    let proc_p = json!({"class": blank(&me.class_id), "br_id": me.br_id, "admnum": me.admno, "client": me.client, "from": "app", "action": "get_proctors_details", "acad_yr": me.year, "student_id": me.admno});
    let (yrs, proc) = join2(|| me.post(MENTOR_YR, yrs_p), || me.post(MENTOR, proc_p));
    let (yrs, proc) = (yrs?, proc?);
    if cx.json {
        return dump_to(w, json!({"years": yrs, "proctor": proc}));
    }

    let (proctors, meetings) = (
        items(&proc["proctors_list"]),
        items(&proc["GetMeetingData"]),
    );
    if proctors.is_empty() {
        say!(w, "no proctor assigned");
    } else {
        say!(w, "{}", paint("1", "Mentor"));
        for p in proctors {
            let name = full_name(p, &[&["firstname", "middlename", "lastname"], &["name"]]);
            say!(
                w,
                "  {} {} {}",
                ljust(&name, 26),
                ljust(&gs(p, "phone"), 14),
                gs(p, "email")
            );
        }
    }
    say!(w, "\nMeetings recorded: {}", meetings.len());
    if !meetings.is_empty() {
        let mut rows = vec![vec![
            "Date".to_string(),
            "Agenda / Remarks".into(),
            "Status".into(),
        ]];
        for m in meetings.iter().filter(|m| m.is_object()) {
            rows.push(vec![
                head(&pick(m, &["meeting_date", "date"]), 10),
                pick_or(m, &["agenda", "remarks", "title", "reason"], "–"),
                pick_or(m, &["status"], "–"),
            ]);
        }
        table(w, &rows, true);
    }
    Ok(())
}

pub fn grievance(cx: &Ctx, w: &mut dyn Write) -> Res<()> {
    let me = cx.me(false)?;
    me.need(&["admno", "br_id"])?;
    let r = or_obj(me.post_opt(GRIEVANCE, json!({"client": me.client, "from": "app", "method": "grievancelist", "br_id": me.br_id, "admno": me.admno, "page": "1"}))?);
    if cx.json {
        return dump_to(w, r);
    }
    let raw = items(&r["grievancelist"]);
    if raw.is_empty() {
        say!(w, "no grievances");
        return Ok(());
    }
    let mut rows = vec![vec![
        "ID".to_string(),
        "Date".into(),
        "Status".into(),
        "Subject".into(),
    ]];
    for x in raw.iter().filter(|x| x.is_object()) {
        rows.push(vec![
            pick(x, &["id", "grievance_id"]),
            head(&pick(x, &["created_at", "date"]), 10),
            pick_or(x, &["status"], "–"),
            pick(x, &["subject", "title", "category"]),
        ]);
    }
    table(w, &rows, false);
    Ok(())
}

pub fn requests(cx: &Ctx, w: &mut dyn Write) -> Res<()> {
    let me = cx.me(false)?;
    me.need(&["admno", "br_id", "year"])?;
    let roles_p = json!({"admnum": me.admno, "branch_id": me.br_id, "client": me.client, "current_acad_yr": me.year, "from": "app", "action": "getrolewiseiddata"});
    let svcs_p = json!({"client": me.client, "from": "app", "branch_id": me.br_id, "action": "getService", "admnum": me.admno, "acadYr": me.year});
    let couns_p = json!({
        "client": me.client, "from": "app", "action": "getCounsellingRequestList", "admnum": me.admno, "current_acad_yr": me.year,
        "ut": "st", "length": "-1", "pageno": "1", "filterType": "", "FilterVal": "", "itemsPerPage": "5000"
    });
    let (roles, (svcs, couns)) = join2(
        || me.post(REQ, roles_p),
        || join2(|| me.post(REQ, svcs_p), || me.post(REQ, couns_p)),
    );
    let (roles, svcs, couns) = (roles?, svcs?, couns?);
    if cx.json {
        return dump_to(
            w,
            json!({"roles": roles, "services": svcs, "counselling": couns}),
        );
    }

    let mut enabled: Vec<&str> = vec![];
    for item in items(&roles["accessRole"])
        .iter()
        .filter_map(Value::as_object)
    {
        for (k, v) in item {
            if v.is_object() && pystr(&v["access"]) == "1" && !enabled.contains(&k.as_str()) {
                enabled.push(k);
            }
        }
    }
    say!(
        w,
        "{}: {}",
        paint("1", "Request types"),
        if enabled.is_empty() {
            "none".to_string()
        } else {
            enabled.join(", ")
        }
    );
    let svc_rows = data_rows(&svcs);
    say!(w, "{}: {}", paint("1", "Service requests"), svc_rows.len());
    for s in svc_rows.iter().filter(|s| s.is_object()) {
        say!(
            w,
            "  {}  {}  {}",
            pick_or(s, &["id", "req_id"], "–"),
            pick_or(s, &["status"], "–"),
            pick(s, &["service_name", "title", "subject"])
        );
    }
    let c_rows = items(&couns["data"]);
    say!(
        w,
        "{}: {}",
        paint("1", "Counselling requests"),
        c_rows.len()
    );
    for c in c_rows.iter().filter(|c| c.is_object()) {
        say!(
            w,
            "  {}  {}  {}  {}",
            pick_or(c, &["id", "req_id"], "–"),
            pick_or(c, &["date"], "–"),
            pick_or(c, &["status"], "–"),
            pick(c, &["reason", "remarks", "subject"])
        );
    }
    Ok(())
}

pub fn exams_online(cx: &Ctx, w: &mut dyn Write) -> Res<()> {
    let me = cx.me(false)?;
    me.need(&["br_id", "year"])?;
    let r = me.main_post(
        "loadExamList",
        json!({"from": "app", "class": blank(&me.class_id), "year": me.year, "br_id": me.br_id}),
    )?;
    if cx.json {
        return dump_to(w, r);
    }
    let list = first_truthy(&[&r["other_info"], &r["data"]]);
    if !truthy(list) {
        say!(w, "{}", alt(blank(&r["msg"]), "no online exams".into()));
        return Ok(());
    }
    let exams = items(list);
    let mut rows = vec![vec![
        "Exam".to_string(),
        "Subject".into(),
        "Date".into(),
        "Status".into(),
    ]];
    for ex in exams.iter().filter(|e| e.is_object()) {
        rows.push(vec![
            pick(ex, &["exam_name", "title"]),
            pick_or(ex, &["subject_name", "sub_name"], "–"),
            pick_or(ex, &["exam_date", "date"], "–"),
            pick_or(ex, &["status"], "–"),
        ]);
    }
    table(w, &rows, false);
    Ok(())
}

pub fn placement(cx: &Ctx, w: &mut dyn Write) -> Res<()> {
    let me = cx.me(false)?;
    me.need(&["admno"])?;
    let p = json!({"client_name": me.client, "from": "app", "action": "getJobList", "sector_id": "", "admnum": me.admno, "pageno": "1", "itemsPerPage": "100"});
    let r = or_obj(me.post_opt(PLACE, p)?);
    if cx.json {
        return dump_to(w, r);
    }
    let jobs = items(&r["jobData"]);
    if jobs.is_empty() {
        say!(w, "no placement jobs");
        return Ok(());
    }
    let mut rows = vec![vec![
        "Company".to_string(),
        "Role".into(),
        "CTC".into(),
        "Deadline".into(),
        "Status".into(),
    ]];
    for j in jobs.iter().filter(|j| j.is_object()) {
        rows.push(vec![
            pick(j, &["company_name"]),
            pick(j, &["job_title", "designation"]),
            pick_or(j, &["ctc", "package"], "–"),
            head(&pick_or(j, &["last_date", "apply_last_date"], "–"), 10),
            pick_or(j, &["status", "applied_status"], "open"),
        ]);
    }
    table(w, &rows, false);
    Ok(())
}

pub fn certificates(cx: &Ctx, w: &mut dyn Write) -> Res<()> {
    let me = cx.me(false)?;
    me.need(&["admno", "br_id", "year"])?;
    let det_p = json!({"client": me.client, "from": "app", "branch_id": me.br_id, "action": "get_student_details", "admnum": me.admno, "acadYr": me.year, "login_type": "st", "data_from": "admno"});
    let det = or_obj(me.post(CERT, det_p)?);
    let app_id = pick(&det, &["applicationno"]);
    let reg_no = alt(
        pick(&det, &["registration_no", "reg_no"]),
        blank(&me.rollno),
    );
    let existing = pick_or(&det, &["existingStudent"], "1");

    let avail_p = json!({
        "client": me.client, "from": "app", "branch_id": me.br_id, "action": "viewCertificates", "admnum": me.admno, "acadYr": me.year, "login_type": "st",
        "user_type": "st", "data_from": "admno", "application_id": app_id, "existingStudent": existing, "callFrom": "app"
    });
    let applied_p = json!({"client": me.client, "from": "app", "branch_id": me.br_id, "action": "viewAppliedCertificates", "admnum": me.admno, "acadYr": me.year, "application_id": app_id, "registration_no": reg_no});
    let (avail, applied) = join2(
        || me.post_opt(CERT, avail_p),
        || me.post_opt(CERT, applied_p),
    );
    let avail = or_obj(avail.unwrap_or(Value::Null));
    let applied = or_obj(applied.unwrap_or(Value::Null));
    if cx.json {
        return dump_to(
            w,
            json!({"details": det, "available": avail, "applied": applied}),
        );
    }

    let name = det.get("name").map_or_else(|| pystr(&me.admno), pystr);
    say!(
        w,
        "{}",
        paint(
            "1",
            format!(
                "{name} · {} {}",
                gs(&det, "classes"),
                gs(&det, "sem_disp_name")
            )
            .trim()
        )
    );
    kv(
        w,
        &[
            ("Application No", app_id),
            ("APAAR ID", alt(pick(&det, &["ApaarId"]), "unset".into())),
        ],
    );
    let (avail_rows, app_rows) = (data_rows(&avail), data_rows(&applied));
    if !avail_rows.is_empty() {
        say!(
            w,
            "\n{}",
            paint(
                "1",
                &format!("Available certificates ({})", avail_rows.len())
            )
        );
        for c in avail_rows.iter().filter(|c| c.is_object()) {
            say!(
                w,
                "  {}",
                pick(c, &["certificate_name", "cert_name", "title", "name"])
            );
        }
    }
    if !app_rows.is_empty() {
        say!(
            w,
            "\n{}",
            paint("1", &format!("Applied requests ({})", app_rows.len()))
        );
        for c in app_rows.iter().filter(|c| c.is_object()) {
            say!(
                w,
                "  {}  {}  {}",
                pick_or(c, &["ack_no", "id"], "–"),
                pick_or(c, &["status"], "–"),
                pick(c, &["certificate_name", "cert_name", "title"])
            );
        }
    }
    Ok(())
}

pub fn medical_leave(cx: &Ctx, w: &mut dyn Write) -> Res<()> {
    let me = cx.me(false)?;
    me.need(&["admno", "br_id"])?;
    let r = me.post(MED_LEAVE, json!({"client": me.client, "from": "app", "action": "index", "br_id": me.br_id, "admnum": me.admno}))?;
    if cx.json {
        return dump_to(w, r);
    }
    say!(
        w,
        "{}",
        if truthy(&r["message"]) {
            pystr(&r["message"])
        } else {
            format!("eligibility: {}", pystr(&r["eligibility"]))
        }
    );
    for lv in items(first_truthy(&[&r["leave_list"], &r["data"]]))
        .iter()
        .filter(|lv| lv.is_object())
    {
        say!(
            w,
            "  {}..{}  {}  {}",
            pick(lv, &["from_date", "from"]),
            pick(lv, &["to_date", "to"]),
            pick_or(lv, &["status"], "–"),
            pick(lv, &["reason", "remarks"])
        );
    }
    Ok(())
}

pub fn digilocker(cx: &Ctx, w: &mut dyn Write) -> Res<()> {
    let me = cx.me(false)?;
    me.need(&["admno", "br_id", "year"])?;
    let r = me.post(NAD, json!({"client": me.client, "from": "app", "branch_id": me.br_id, "method": "flagAbcid", "admnum": me.admno, "acadYr": me.year}))?;
    if cx.json {
        return dump_to(w, r);
    }
    if r.is_object() {
        let flag = if r.get("flag").is_some() {
            &r["flag"]
        } else {
            &r["status"]
        };
        let linked = is_one(flag) || matches!(flag.as_str(), Some("1" | "true" | "True"));
        let abc_id = pick(&r, &["abc_id", "abcid", "ApaarId"]);
        let msg = pick(&r, &["msg", "message"]);
        let mut line = format!(
            "ABC / DigiLocker: {}",
            if linked { "linked" } else { "not linked" }
        );
        if !abc_id.is_empty() {
            line.push_str(&format!(" ({abc_id})"));
        }
        if !msg.is_empty() {
            line.push_str(&format!(" — {msg}"));
        }
        say!(w, "{line}");
    } else {
        say!(
            w,
            "ABC / DigiLocker: {}",
            if truthy(&r) { "linked" } else { "not linked" }
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::testkit::*;
    use super::*;
    use crate::http::fake::{j, Fake};

    fn show(r: (Res<()>, String)) -> String {
        r.0.unwrap();
        r.1
    }

    #[test]
    fn notifications_list_and_circular_detail() {
        let kit = Kit::new();
        let net = Fake(|url: &str, p: &Value| {
            if url.ends_with("notifications/user/get") {
                return j(json!({"data": []}));
            }
            if url.ends_with(CIRCULAR) {
                assert_eq!(p["admnum"], "A1");
                return j(
                    json!({"data": [[1, "()", "Alex", "Winter &amp; Break", "2026-12-10", null, 0, "", "901", "1"]]}),
                );
            }
            if url.ends_with(CIRCULAR_DETAIL) {
                return j(
                    json!({"circularTitle": "Winter Break", "circularDate": "2026-12-10", "template": "<p>Campus closed Dec 25</p>", "documentUrl": "https://icloudems.com/c.pdf"}),
                );
            }
            panic!("unexpected {url} {p}")
        });
        let cx = kit.ctx(&net, false);
        let out = show(capture(|w| notifications(&cx, w, None)));
        assert!(
            out.contains("901")
                && out.contains("Winter & Break")
                && !out.contains("()")
                && out.contains("Run `icems notifications <id>`"),
            "{out}"
        );
        assert!(out.contains('–'), "blank sender shown as a dash: {out}");

        let out = show(capture(|w| notifications(&cx, w, Some("901"))));
        assert!(
            out.starts_with("Winter Break\n")
                && out.contains("Campus closed Dec 25")
                && out.contains("Attachment: https://icloudems.com/c.pdf"),
            "{out}"
        );
        assert!(out.contains("Date  2026-12-10"), "{out}");
    }

    #[test]
    fn notifications_empty_and_dict_circulars() {
        let kit = Kit::new();
        let empty = Fake(|url: &str, _: &Value| {
            if url.ends_with("notifications/user/get") {
                j(json!({"data": []}))
            } else {
                Ok(vec![])
            }
        });
        assert_eq!(
            show(capture(|w| notifications(&kit.ctx(&empty, false), w, None))),
            "no notifications or circulars\n"
        );

        let net = Fake(|url: &str, _: &Value| {
            if url.ends_with("notifications/user/get") {
                j(
                    json!({"data": {"result": [{"created_at": "2026-12-01 10:30:00", "title": "Hostel notice"}]}}),
                )
            } else {
                j(
                    json!({"circulars": [{"id": 7, "date": "2026-12-02", "title": "Exam &lt;rules&gt;", "sender": ""}]}),
                )
            }
        });
        let out = show(capture(|w| notifications(&kit.ctx(&net, false), w, None)));
        assert!(
            out.contains("Notifications (1)") && out.contains("2026-12-01 10:30  Hostel notice"),
            "{out}"
        );
        assert!(
            out.contains("Circulars (1)") && out.contains("Exam <rules>"),
            "{out}"
        );
    }

    #[test]
    fn mentorship_lists_proctor_and_meetings() {
        let kit = Kit::new();
        let net = Fake(|url: &str, p: &Value| {
            if url.ends_with(MENTOR_YR) {
                return j(json!({"year": [{"acadyear": "2026-2027"}]}));
            }
            if url.ends_with(MENTOR) {
                assert_eq!(p["class"], "cls-3");
                return j(
                    json!({"proctors_list": [{"firstname": "R.", "lastname": "Sharma", "phone": "9999", "email": "r@example.com"}], "GetMeetingData": [{"meeting_date": "2026-09-10", "agenda": "Intro", "status": "done"}]}),
                );
            }
            panic!("unexpected {url}")
        });
        let out = show(capture(|w| mentorship(&kit.ctx(&net, false), w)));
        assert!(
            out.contains("R. Sharma") && out.contains("Intro") && !out.contains("{'meeting_date'"),
            "{out}"
        );
        assert!(
            out.contains("Meetings recorded: 1") && out.contains("2026-09-10"),
            "{out}"
        );
    }

    #[test]
    fn certificates_survive_a_failing_applied_list() {
        let kit = Kit::new();
        let net = Fake(|url: &str, p: &Value| {
            if !url.ends_with(CERT) {
                panic!("unexpected {url}");
            }
            match p["action"].as_str() {
                Some("get_student_details") => {
                    j(json!({"name": "Alex", "applicationno": "APP1", "ApaarId": ""}))
                }
                Some("viewAppliedCertificates") => Err("SQL syntax error".into()),
                _ => j(json!({"data": [{"certificate_name": "Bonafide"}]})),
            }
        });
        let out = show(capture(|w| certificates(&kit.ctx(&net, false), w)));
        assert!(
            out.contains("Bonafide")
                && out.contains("Available certificates (1)")
                && !out.contains("Applied requests"),
            "{out}"
        );
        assert!(
            out.contains("Application No  APP1")
                && out.contains("APAAR ID")
                && out.contains("unset"),
            "{out}"
        );
    }

    #[test]
    fn calendar_merges_dedups_and_collapses_spans() {
        let kit = Kit::new();
        let net = Fake(|url: &str, _: &Value| {
            if url.ends_with("calendar/getholiday") {
                return j(
                    json!({"data": [{"date": "2026-12-24", "description": "Winter break"}, {"date": "2026-12-25", "description": "Winter break"}, {"date": "2026-12-26", "description": "Winter break"}]}),
                );
            }
            if url.ends_with("calendar/getevent") {
                return j(
                    json!({"data": {"result": [{"event_date": "2026-12-31", "event_name": "Fest"}]}}),
                );
            }
            assert!(url.ends_with(LMS), "{url}");
            j(json!({"calendarData": [
                {"date": "2026-12-24", "calDesc": "Winter break"},
                {"date": "2026-12-28", "calDesc": "Instructional Day"},
                {"date": "2027-01-04", "calDesc": "Classes resume"}
            ]}))
        });
        let out = show(capture(|w| calendar(&kit.ctx(&net, false), w)));
        assert!(
            out.contains("Holidays\n  2026-12-24..2026-12-26 Winter break\n"),
            "{out}"
        );
        assert!(out.contains("Events\n  2026-12-31"), "{out}");
        assert!(
            out.contains("Academic schedule\n  2027-01-04")
                && !out.contains("Instructional")
                && out.matches("Winter break").count() == 1,
            "{out}"
        );

        let none = Fake(|url: &str, _: &Value| {
            if url.ends_with(LMS) {
                Ok(vec![])
            } else {
                j(json!({"data": []}))
            }
        });
        assert_eq!(
            show(capture(|w| calendar(&kit.ctx(&none, false), w))),
            "no holidays or events 2026-07-01..2027-06-30\n"
        );
    }

    #[test]
    fn requests_lists_enabled_types_and_rows() {
        let kit = Kit::new();
        let net = Fake(|_: &str, p: &Value| match p["action"].as_str() {
            Some("getrolewiseiddata") => j(
                json!({"accessRole": [{"Bonafide": {"access": "1"}, "Noc": {"access": "0"}}, {"Bonafide": {"access": 1}, "Leave": {"access": 1}}]}),
            ),
            Some("getService") => {
                j(json!([{"id": 5, "status": "open", "service_name": "ID card"}]))
            }
            _ => j(
                json!({"data": [{"id": 9, "date": "2026-10-01", "status": "done", "reason": "Stress"}]}),
            ),
        });
        let out = show(capture(|w| requests(&kit.ctx(&net, false), w)));
        assert!(
            out.contains("Request types: Bonafide, Leave\n")
                && out.contains("Service requests: 1\n  5  open  ID card"),
            "{out}"
        );
        assert!(
            out.contains("Counselling requests: 1\n  9  2026-10-01  done  Stress"),
            "{out}"
        );
    }

    #[test]
    fn feedback_reports_turn_state_and_survey() {
        let kit = Kit::new();
        let net = Fake(|url: &str, p: &Value| {
            if url.ends_with(SURVEY_CLS) {
                return j(json!([{"id": "cls-3", "classes": "Btech", "sem_disp_name": "Sem III"}]));
            }
            if url.ends_with(SURVEY_Q) {
                return j(json!({"studentFeedback": 1, "questions": [1, 2]}));
            }
            if url.ends_with(FEEDBACK_EXIT) {
                return j(json!({"msg": "Not open"}));
            }
            match p["action"].as_str() {
                Some("getTurnDetail") => j(json!([{"tp": "T1", "turn_name": "Mid"}, {"tp": "T2"}])),
                Some("index") if p["turn"] == "T1" => j(
                    json!({"status": 1, "Subjects": [{"LectType": "PP", "SubName": "COA", "EmpFirstName": "Prof", "EmpLastName": "A"}], "THQuestion": [1, 2, 3]}),
                ),
                _ => j(json!({"message": "Window closed"})),
            }
        });
        let out = show(capture(|w| feedback(&kit.ctx(&net, false), w)));
        assert!(
            out.contains("Btech (Sem III)")
                && out.contains("  Mid: open · 1 subjects · 3 questions\n    [PP] COA — Prof A\n"),
            "{out}"
        );
        assert!(
            out.contains("  Turn T2: Window closed · 0 subjects")
                && out.contains("Course exit: Not open")
                && out.contains("Survey: open (2 questions)"),
            "{out}"
        );
    }

    #[test]
    fn small_lists_and_status_commands() {
        let kit = Kit::new();
        let net = Fake(|url: &str, p: &Value| {
            if url.ends_with(GRIEVANCE) {
                return j(
                    json!({"grievancelist": [{"id": 3, "created_at": "2026-08-01 10:00", "status": "open", "subject": "Wi-Fi"}]}),
                );
            }
            if url.ends_with(PLACE) {
                return j(
                    json!({"jobData": [{"company_name": "Acme", "job_title": "SDE", "ctc": "12 LPA", "last_date": "2026-12-30 00:00:00"}]}),
                );
            }
            if url.ends_with(MED_LEAVE) {
                return j(
                    json!({"eligibility": "yes", "leave_list": [{"from_date": "2026-09-01", "to_date": "2026-09-03", "reason": "Fever"}]}),
                );
            }
            if url.ends_with(NAD) {
                return j(json!({"flag": "1", "abc_id": "123456", "msg": "ok"}));
            }
            if url.ends_with("api/main.php") {
                return if p["action"] == "get_key" {
                    j(json!({"key": "k"}))
                } else {
                    j(json!({"other_info": [{"exam_name": "Quiz 1", "exam_date": "2026-12-20"}]}))
                };
            }
            panic!("unexpected {url}")
        });
        let cx = kit.ctx(&net, false);
        let out = show(capture(|w| grievance(&cx, w)));
        assert!(
            out.starts_with("ID  ")
                && out.contains("2026-08-01")
                && out.contains("Wi-Fi")
                && !out.contains("10:00"),
            "{out}"
        );
        let out = show(capture(|w| placement(&cx, w)));
        assert!(
            out.contains("Acme")
                && out.contains("12 LPA")
                && out.contains("2026-12-30")
                && out.contains("open"),
            "{out}"
        );
        assert_eq!(
            show(capture(|w| medical_leave(&cx, w))),
            "eligibility: yes\n  2026-09-01..2026-09-03  –  Fever\n"
        );
        assert_eq!(
            show(capture(|w| digilocker(&cx, w))),
            "ABC / DigiLocker: linked (123456) — ok\n"
        );
        let out = show(capture(|w| exams_online(&cx, w)));
        assert!(
            out.contains("Quiz 1") && out.contains("2026-12-20") && out.contains("Exam"),
            "{out}"
        );
    }

    #[test]
    fn empty_results_and_json_passthrough() {
        let kit = Kit::new();
        let empty = Fake(|_: &str, _: &Value| Ok(vec![]));
        let cx = kit.ctx(&empty, false);
        assert_eq!(show(capture(|w| grievance(&cx, w))), "no grievances\n");
        assert_eq!(show(capture(|w| placement(&cx, w))), "no placement jobs\n");

        let net = Fake(|_: &str, _: &Value| j(json!({"status": 0})));
        assert_eq!(
            show(capture(|w| digilocker(&kit.ctx(&net, false), w))),
            "ABC / DigiLocker: not linked\n"
        );
        let out = show(capture(|w| digilocker(&kit.ctx(&net, true), w)));
        assert_eq!(out, "{\n \"status\": 0\n}\n");
    }
}
