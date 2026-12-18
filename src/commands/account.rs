//! Sign-in, identity, and the one-screen performance summary.

use super::schedule::{fetch_timetable, group_attendance};
use super::*;
use chrono::Datelike;

pub fn login(
    cx: &Ctx,
    w: &mut dyn Write,
    contact: &str,
    otp: Option<&str>,
    ask: Option<&dyn Fn() -> Option<String>>,
) -> Res<()> {
    let contact = contact.trim();
    let mut otp = otp.unwrap_or("").trim().to_string();
    if otp.is_empty() {
        let msg = crate::http::login(cx.net, &cx.cfg, &cx.account, contact, None)?;
        let Some(ask) = ask else {
            say!(w, "{msg}");
            return Ok(());
        };
        say!(w, "OTP sent to {contact}.");
        let _ = w.flush();
        otp = ask().ok_or("missing OTP")?.trim().to_string();
        if otp.is_empty() {
            return Err("missing OTP".into());
        }
    }
    let res = crate::http::login(cx.net, &cx.cfg, &cx.account, contact, Some(&otp))?;
    if let Ok(me) = cx.me(true) {
        let prof = obj(find(&me.profile, &["result"]));
        let name = full_name(
            &prof,
            &[
                &["firstname", "middlename", "lastname"],
                &["name"],
                &["student_name"],
            ],
        );
        if !name.is_empty() && truthy(&me.admno) {
            say!(w, "logged in as {name} ({})", pystr(&me.admno));
            return Ok(());
        }
    }
    say!(w, "{res}");
    Ok(())
}

pub fn logout(cx: &Ctx, w: &mut dyn Write) -> Res<()> {
    let suffix = if cx.account != "default" {
        format!(" ({})", cx.account)
    } else {
        String::new()
    };
    let done = crate::http::clear_session(&cx.cfg, &cx.account)?;
    say!(
        w,
        "{}{suffix}",
        if done { "logged out" } else { "not logged in" }
    );
    Ok(())
}

pub fn profile(cx: &Ctx, w: &mut dyn Write) -> Res<()> {
    let me = cx.me(true)?;
    me.need(&["admno", "br_id"])?;
    let slip_p = json!({"admnum": me.admno, "branch_id": me.br_id, "client": me.client, "from": "app", "action": "getStudentSlip", "method": "getStudentSlip"});
    let (stud, slip) = join2(
        || stud_data(&me, true),
        || me.text(PROFILE_SLIP, slip_p, false),
    );
    let (stud, slip_html) = (stud?, slip?);
    if cx.json {
        return dump_to(
            w,
            json!({"personaldetails": me.profile, "student_data": stud, "slip_html": slip_html}),
        );
    }

    let r = obj(find(&me.profile, &["result"]));
    let name = alt(
        full_name(
            &r,
            &[
                &["firstname", "middlename", "lastname"],
                &["name"],
                &["student_name"],
            ],
        ),
        pick(&stud, &["fullname"]),
    );
    let div = alt(pick(&r, &["division"]), pick(&stud, &["div", "division"]));
    let cls = alt(
        alt(pick(&stud, &["class"]), pick(&r, &["class_name"])),
        blank(&me.class_id),
    );
    let class_div = [cls, div]
        .into_iter()
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let exp = me.claims["exp"]
        .as_f64()
        .and_then(|s| chrono::DateTime::from_timestamp(s as i64, 0))
        .map_or_else(String::new, |d| d.format("%Y-%m-%d %H:%M UTC").to_string());
    say!(w, "{}", paint("1", &alt(name, pystr(&me.admno))));
    kv(
        w,
        &[
            ("Admission No", pystr(&me.admno)),
            ("Roll No", blank(&me.rollno)),
            (
                "Program",
                alt(
                    pick(&r, &["program_name", "prog_name", "course_name"]),
                    pick(&stud, &["program", "program_name"]),
                ),
            ),
            ("Class", class_div),
            ("Academic Year", blank(&me.year)),
            ("Father", pick(&r, &["fathername", "father_name"])),
            ("Mother", pick(&r, &["mothername", "mother_name"])),
            ("DOB", pick(&r, &["dob"])),
            ("Email", me.email.clone()),
            (
                "Mobile",
                pick(&r, &["mobile", "phone", "mobileno", "contact_no"]),
            ),
            (
                "Session",
                format!(
                    "{} · branch {} · expires {exp}",
                    me.client,
                    pystr(&me.br_id)
                ),
            ),
        ],
    );
    let lines = html_text(&slip_html);
    if !lines.is_empty() {
        say!(w, "\n{}", paint("1", "Registration slip"));
        for ln in lines {
            say!(w, "  {ln}");
        }
    }
    Ok(())
}

pub fn performance(cx: &Ctx, w: &mut dyn Write) -> Res<()> {
    let me = cx.me(false)?;
    me.need(&["admno", "br_id", "year", "class_id"])?;
    let today = cx.today;
    let mon = today - chrono::Duration::days(today.weekday().num_days_from_monday() as i64);
    let att_p = json!({"from": "app", "admno": me.admno, "client": me.client, "branch_id": me.br_id, "year": me.year, "method": "GetCourseWiseReport", "curyear": me.year, "classid": me.class_id});
    let (att, fees, tt, seating) = std::thread::scope(|s| {
        let a = s.spawn(|| me.post(ATT, att_p));
        let f = s.spawn(|| super::money::fetch_all_fees_and_receipts(&me));
        let t = s.spawn(|| fetch_timetable(&me, mon));
        let c = s.spawn(|| super::exams::fetch_seating(&me));
        fn join<T>(r: std::thread::ScopedJoinHandle<'_, T>) -> T {
            r.join().unwrap_or_else(|e| std::panic::resume_unwind(e))
        }
        (join(a), join(f), join(t), join(c))
    });
    let att = att?;
    let (fee, receipts, _, _) = fees?;
    let tt = tt?;
    let seating = seating.unwrap_or_default();
    if cx.json {
        return dump_to(
            w,
            json!({"attendance": att, "fees": fee, "receipts": receipts, "timetable": tt, "seating": seating}),
        );
    }

    let target_pct = target()?;
    let end = &att["endrow"];
    let (pre, tot) = (pyint(&end["AttdPre"]), pyint(&end["AttdAll"]));
    let pct = match end.get("AttdPerc") {
        Some(v) => pystr(v),
        None if tot != 0 => pyfloat(round2(pre as f64 / tot as f64 * 100.0)),
        None => "0".into(),
    };
    let low = group_attendance(&att)
        .into_iter()
        .filter(|x| x.avg < target_pct)
        .count();
    let tail = if low > 0 {
        paint("31", &format!("{low} below {}%", fmt_g(target_pct)))
    } else {
        paint("32", "all on track")
    };
    say!(
        w,
        "{}: {pre}/{tot} = {pct}%  ({tail})",
        paint("1", "Attendance")
    );

    let out_amt = num(&fee["tblDta"]["total_out_amt"]);
    let paid: f64 = receipts
        .iter()
        .map(|rc| num(first_truthy(&[&rc["amount"], &rc["paid_amt"]])))
        .sum();
    say!(
        w,
        "{}: {} pending · {} paid ({} receipts)",
        paint("1", "Fees"),
        money(&Value::from(out_amt)),
        money(&Value::from(paid)),
        receipts.len()
    );

    let mut slots: Vec<Value> =
        items(&tt["emp_timetable"][DAYS[today.weekday().num_days_from_monday() as usize]]).to_vec();
    slots.sort_by_cached_key(slot_from);
    let today_iso = today.format("%Y-%m-%d").to_string();
    let upcoming: Vec<&Value> = seating
        .iter()
        .filter(|x| head(&gs(x, "exam_date"), 10) >= today_iso)
        .collect();
    if let (Some(first), Some(last)) = (slots.first(), slots.last()) {
        say!(
            w,
            "\n{}: {} periods ({}–{})",
            paint("1", "Today"),
            slots.len(),
            slot_from(first),
            slot_to(last)
        );
    } else if let Some(nx) = upcoming.first() {
        let (label, rel) = when(
            iso(&pystr(&nx["exam_date"])).ok_or("unexpected exam date in seating plan")?,
            today,
        );
        say!(
            w,
            "\n{}: {label} ({rel}) · {} · {} · room {} seat {}",
            paint("1", "Next exam"),
            head(&pystr(&nx["exam_time"]), 5),
            pystr(&nx["subject_name"]),
            pystr(&nx["room_no"]),
            pystr(&nx["seat_no"])
        );
    } else {
        say!(w, "\n{}: no regular classes", paint("1", "Today"));
    }

    say!(w, "\n{}", paint("1", "Results"));
    super::exams::results(cx, w, &[])
}
