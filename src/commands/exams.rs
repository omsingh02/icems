//! Exam results, seating, admit cards, and exam forms.

use super::*;
use std::collections::{BTreeSet, HashMap};

/// When the portal's dropdowns return nothing, probe these core exams directly.
const FALLBACK_EXAMS: [(&str, &str); 5] = [
    ("134", "Mid Term Examination(MTE)"),
    ("133", "Internal Exam"),
    ("12", "Internal Assessments (IAs)"),
    ("132", "Practical"),
    ("63", "End Term Examination (ETE)"),
];

use crate::http::now;

type Ask<'a> = &'a (dyn Fn(&str, Value) -> Res<Value> + Sync);

// --- seating ---------------------------------------------------------------------

pub(crate) fn fetch_seating(me: &Me) -> Res<Vec<Value>> {
    let ask = |act: &str, extra: Value| -> Res<Value> {
        let p = json!({
            "action": act, "client": me.client, "from": "app", "br_id": me.br_id, "acad_year": me.year,
            "admnum": me.admno, "admNoDisplay": me.admno, "rollno": blank(&me.rollno)
        });
        let r = me.form_opt(SEAT, merge(p, extra))?;
        Ok(if truthy(&r) { r } else { json!({}) })
    };
    let real = |r: &Value, rows: &str, key: &str| -> Vec<String> {
        items(&r[rows])
            .iter()
            .filter(|x| truthy(&x[key]) && x[key].as_str() != Some("All"))
            .map(|x| pystr(&x[key]))
            .collect()
    };

    let sessions = real(
        &ask("getMyExamSession", json!({}))?,
        "examSessionArray",
        "sessionNameStore",
    );
    if sessions.is_empty() {
        return Ok(vec![]);
    }
    let exams_by_ses: Vec<(String, Vec<String>)> = par_map(8, &sessions, |ses| {
        ask("getMyExam", json!({"exam_session": ses}))
            .map(|r| (ses.clone(), real(&r, "myExamArray", "exam_name")))
    })
    .into_iter()
    .collect::<Res<_>>()?;
    let ses_exam: Vec<(String, String)> = exams_by_ses
        .into_iter()
        .flat_map(|(s, exs)| exs.into_iter().map(move |e| (s.clone(), e)))
        .collect();
    let dates_by_ex: Vec<(String, String, Vec<String>)> = par_map(8, &ses_exam, |(s, e)| {
        ask("getMyExamDate", json!({"exam_session": s, "exam_name": e})).map(|r| {
            (
                s.clone(),
                e.clone(),
                real(&r, "myExamDateArray", "exam_date"),
            )
        })
    })
    .into_iter()
    .collect::<Res<_>>()?;
    let triples: Vec<(String, String, String)> = dates_by_ex
        .into_iter()
        .flat_map(|(s, e, ds)| ds.into_iter().map(move |d| (s.clone(), e.clone(), d)))
        .collect();
    let chunks: Vec<Value> = par_map(8, &triples, |(s, e, d)| {
        ask(
            "stud_seating_plan",
            json!({"exam_session": s, "exam_name": e, "exam_date": d}),
        )
        .map(|r| r["arrange"].clone())
    })
    .into_iter()
    .collect::<Res<_>>()?;
    let mut out: Vec<Value> = chunks
        .iter()
        .flat_map(|c| items(c).iter().cloned())
        .collect();
    out.sort_by_cached_key(|x| (gs(x, "exam_date"), gs(x, "exam_time")));
    Ok(out)
}

pub fn seating(cx: &Ctx, w: &mut dyn Write) -> Res<()> {
    let me = cx.me(false)?;
    me.need(&["admno", "br_id", "year"])?;
    let out = fetch_seating(&me)?;
    if cx.json {
        return dump_to(w, Value::Array(out));
    }
    if out.is_empty() {
        say!(w, "no seating plan published");
        return Ok(());
    }
    let rooms: BTreeSet<(String, String)> = out
        .iter()
        .map(|x| (pystr(&x["room_no"]), pystr(&x["seat_no"])))
        .collect();
    let same = rooms.len() == 1;
    let mut names: Vec<String> = vec![];
    for x in &out {
        let n = pystr(&x["exam_name"]);
        if !names.contains(&n) {
            names.push(n);
        }
    }
    say!(w, "{} · {}", paint("1", "Exam seats"), names.join(", "));
    if same {
        say!(
            w,
            "Room {} · seat {} for all {} papers\n",
            pystr(&out[0]["room_no"]),
            pystr(&out[0]["seat_no"]),
            out.len()
        );
    }
    for x in &out {
        let (label, rel) = when(
            iso(&pystr(&x["exam_date"])).ok_or("unexpected exam date in seating plan")?,
            cx.today,
        );
        let seat = if same {
            String::new()
        } else {
            format!(
                "   room {} · seat {}",
                pystr(&x["room_no"]),
                pystr(&x["seat_no"])
            )
        };
        say!(
            w,
            "  {label}  {}–{}  {} ({}){seat}   {}",
            head(&pystr(&x["exam_time"]), 5),
            head(&pystr(&x["exam_to_time"]), 5),
            pystr(&x["subject_name"]),
            pystr(&x["sub_code"]),
            paint("2", &rel)
        );
    }
    Ok(())
}

// --- report cards ----------------------------------------------------------------

/// Semester numbers worth probing for a published report card.
fn sem_numbers(stud: &Value, me: &Me) -> Vec<String> {
    let mut nums: BTreeSet<i64> = BTreeSet::new();
    for p in items(&stud["prev_details"]) {
        let rank = roman_rank(&blank(&p["class"])).0;
        if rank < 99 {
            nums.insert(rank);
        }
    }
    let cur = roman_rank(&blank(&stud["class"])).0;
    let sem = blank(&me.sem);
    if cur < 99 {
        nums.insert(cur);
    } else if !sem.is_empty() && sem.bytes().all(|c| c.is_ascii_digit()) {
        nums.insert(sem.parse().unwrap_or(0));
    }
    match nums.last() {
        None => vec!["1".into(), "2".into()],
        Some(max) => (1..=*max).map(|i| i.to_string()).collect(),
    }
}

fn available_report_cards(me: &Me, stud: &Value) -> Vec<Value> {
    let probe = |sem: &String| -> Option<Value> {
        let p = json!({
            "from": "app", "method": "SubmitForm", "user_id": me.admno, "br_id": me.br_id, "client": me.client,
            "exam_session": "all", "source": "", "admnum": me.admno, "semesterNumeric[]": sem
        });
        let r = me.form_opt(REPORT_CARD, p).ok()?;
        (r.is_object() && truthy(&r["isResultPublish"]) && truthy(&r["tempDataArray"]))
            .then(|| merge(json!({"sem_num": sem}), r))
    };
    par_map(6, &sem_numbers(stud, me), probe)
        .into_iter()
        .flatten()
        .collect()
}

fn save_report_cards(
    me: &Me,
    w: &mut dyn Write,
    mut cards: Vec<Value>,
    filt: &str,
    out_path: &str,
) -> Res<()> {
    if !filt.is_empty() {
        cards.retain(|c| {
            let sem = pystr(&c["sem_num"]);
            match_query(
                filt,
                &[
                    &format!("sem{sem}"),
                    &format!("sem {sem}"),
                    &gs(c, "acad_year"),
                ],
            )
        });
    }
    if cards.is_empty() {
        let matching = if filt.is_empty() {
            String::new()
        } else {
            format!(" matching {}", repr_s(filt))
        };
        return Err(format!(
            "no downloadable official report card PDFs found{matching}"
        ));
    }
    if !out_path.is_empty() && cards.len() > 1 {
        cards = vec![cards.pop().unwrap_or(Value::Null)];
    }
    for c in &cards {
        let payload = json!({
            "from": "app", "action": "searchNow", "marksheet_type": or_str(c, &["marksheet_type"]), "this_type": "byStudLogin",
            "sub_exam_typeAA": or_str(c, &["sub_exam_typeAA"]), "class_id": or_str(c, &["class_id"]), "acad_year": or_str(c, &["acad_year"]),
            "admno": me.admno, "br_id": me.br_id, "client": me.client, "user_id": me.admno
        });
        let raw = me.raw(REPORT_CARD_PRINT, payload, true)?;
        let sem = pystr(&c["sem_num"]);
        let dest = if out_path.is_empty() {
            format!("report-card-sem{sem}.pdf")
        } else {
            out_path.to_string()
        };
        save_pdf(w, &dest, &raw, &format!("Sem {sem} report card"))?;
    }
    Ok(())
}

/// `save [filter] [path]` -> (filter, path)
fn parse_results_save(tokens: &[String]) -> (String, String) {
    match tokens {
        [] => (String::new(), String::new()),
        [tok]
            if tok.to_lowercase().ends_with(".pdf") || tok.contains(std::path::MAIN_SEPARATOR) =>
        {
            (String::new(), tok.clone())
        }
        [tok] => (tok.clone(), String::new()),
        [init @ .., last] => (init.join(" "), last.clone()),
    }
}

// --- results ---------------------------------------------------------------------

struct Years {
    years: Vec<String>,
    by_year: HashMap<String, Vec<Value>>,
    default_div: String,
}

fn result_year_candidates(me: &Me, stud: &Value, ask: Ask) -> Res<Years> {
    let prev = items(&stud["prev_details"]);
    let mut explicit: BTreeSet<String> = prev
        .iter()
        .filter(|p| truthy(&p["academic_year"]))
        .map(|p| pystr(&p["academic_year"]).trim().to_string())
        .collect();
    if truthy(&me.year) {
        explicit.insert(pystr(&me.year));
    }
    if explicit.is_empty() {
        let idx = ask("index", json!({}))?;
        explicit = items(&idx["all_academic_year"])
            .iter()
            .take(2)
            .filter(|x| truthy(&x["acadyear"]))
            .map(|x| pystr(&x["acadyear"]))
            .collect();
    }
    let years: Vec<String> = explicit.into_iter().rev().collect();
    let prof = obj(find(&me.profile, &["result"]));
    let default_div = alt(pick(&prof, &["division"]), pick(stud, &["div", "division"]));

    let mut by_year: HashMap<String, Vec<Value>> =
        years.iter().map(|y| (y.clone(), vec![])).collect();
    if truthy(&me.class_id) && by_year.contains_key(&pystr(&me.year)) {
        let sem_name = alt(
            pick(stud, &["class"]),
            if truthy(&me.sem) {
                format!("Sem {}", pystr(&me.sem))
            } else {
                String::new()
            },
        );
        let item = json!({"class_id": pystr(&me.class_id), "sem_disp_name": sem_label_from_class(&sem_name, &pystr(&me.class_id)), "div": default_div});
        by_year.entry(pystr(&me.year)).or_default().push(item);
    }
    for p in prev {
        let cid = blank(&p["classid"]);
        if cid.is_empty() {
            continue;
        }
        let item = json!({"class_id": cid, "sem_disp_name": sem_label_from_class(&pick(p, &["class"]), &cid), "div": alt(pick(p, &["div"]), default_div.clone())});
        let yr = blank(&p["academic_year"]).trim().to_string();
        let targets: Vec<String> = if by_year.contains_key(&yr) {
            vec![yr]
        } else {
            years.clone()
        };
        for ty in targets {
            let list = by_year.entry(ty).or_default();
            if !list.iter().any(|x| x["class_id"] == item["class_id"]) {
                list.push(item.clone());
            }
        }
    }
    Ok(Years {
        years,
        by_year,
        default_div,
    })
}

fn keep_fallback_session(name: &str, stud_class: &str) -> bool {
    let (low, cls_low) = (name.to_lowercase(), stud_class.to_lowercase());
    !["phd", "graduating", "international", "test"]
        .iter()
        .any(|bad| low.contains(bad) && !cls_low.contains(bad))
}

/// One level of the dropdown tree: every parent paired with each child `f` finds for it.
fn expand(
    parents: Vec<Value>,
    key: &str,
    f: impl Fn(&Value) -> Res<Vec<Value>> + Sync,
) -> Res<Vec<Value>> {
    let kids = par_map(24, &parents, f);
    let mut out = vec![];
    for (p, k) in parents.iter().zip(kids) {
        for kid in k? {
            let mut n = p.clone();
            n[key] = kid;
            out.push(n);
        }
    }
    Ok(out)
}

/// Every (session, class, division, exam) sitting the portal will answer for in one academic year.
fn discover_year_plans(
    y: &str,
    fallback_classes: &[Value],
    default_div: &str,
    stud_class: &str,
    extra_sessions: &[Value],
    ask: Ask,
) -> Res<Vec<Value>> {
    let have = items(&ask("allExamSession", json!({"acad_year": y}))?["getMyExamSession"]).to_vec();
    let known: Vec<&Value> = have
        .iter()
        .map(|x| &x["idsubexam"])
        .filter(|v| truthy(v))
        .collect();
    let mut sessions = have.clone();
    sessions.extend(
        extra_sessions
            .iter()
            .filter(|x| x["academicYear"].as_str() == Some(y) && !known.contains(&&x["idsubexam"]))
            .cloned(),
    );
    if sessions.is_empty() {
        return Ok(vec![]);
    }

    let mut todo = expand(vec![json!({})], "ses", |_| Ok(sessions.clone()))?;
    todo = expand(todo, "cls", |p| {
        Ok(items(
            &ask(
                "getClass",
                json!({"acad_year": y, "exam_session": p["ses"]["idsubexam"]}),
            )?["getMyClass"],
        )
        .to_vec())
    })?;
    if !todo.is_empty() {
        todo = expand(todo, "div", |p| {
            Ok(items(
                &ask("getDivision", json!({"class_id": p["cls"]["class_id"]}))?["getMyDevision"],
            )
            .to_vec())
        })?;
        todo = expand(todo, "exam", |p| {
            Ok(items(&ask("getMyExam", json!({"class_id": p["cls"]["class_id"], "acad_year": y, "division": p["div"]["division"]}))?["datalist"]).to_vec())
        })?;
    }
    if !todo.is_empty() {
        return Ok(todo);
    }

    // The dropdowns (getClass/getDivision/getMyExam) intermittently come back empty (seen on v3.2.8):
    // probe the enrolled classes with likely regular/debarred sessions and the core exam ids instead.
    let kept: Vec<&Value> = sessions
        .iter()
        .filter(|s| keep_fallback_session(&blank(&s["subexamname"]), stud_class))
        .collect();
    let cand: Vec<&Value> = if kept.is_empty() {
        sessions.iter().collect()
    } else {
        kept
    };
    let mut out = vec![];
    for ses in cand {
        for cls in fallback_classes {
            for (id, name) in FALLBACK_EXAMS {
                out.push(json!({
                    "ses": ses,
                    "cls": {"class_id": cls["class_id"], "sem_disp_name": cls["sem_disp_name"]},
                    "div": {"division": if truthy(&cls["div"]) { cls["div"].clone() } else { json!(default_div) }},
                    "exam": {"id": id, "exam_types": name}
                }));
            }
        }
    }
    Ok(out)
}

pub fn results(cx: &Ctx, w: &mut dyn Write, target: &[String]) -> Res<()> {
    let me = cx.me(false)?;
    me.need(&["admno", "br_id"])?;
    if target.first().is_some_and(|t| t.to_lowercase() == "save") {
        let (filt, out_path) = parse_results_save(&target[1..]);
        let stud = stud_data(&me, true)?;
        let cards = available_report_cards(&me, &stud);
        return save_report_cards(&me, w, cards, &filt, &out_path);
    }

    let ask = |act: &str, extra: Value| -> Res<Value> {
        let p = json!({"action": act, "admnum": me.admno, "from": "app", "client": me.client, "branch_id": me.br_id, "br_id": ""});
        me.form(RES, merge(p, extra))
    };
    let form_p = json!({
        "admnum": me.admno, "branch_id": me.br_id, "client": me.client, "current_acad_yr": blank(&me.year),
        "flag": "1", "from": "app", "selectedclassid": blank(&me.class_id)
    });

    let (stud, form) = join2(|| stud_data(&me, true), || me.form_opt(FORM, form_p));
    let stud = stud?;
    let extra_sessions: Vec<Value> = form
        .ok()
        .map(|f| items(&f["subex"]).to_vec())
        .unwrap_or_default();

    // Report-card probes run alongside the (slower) results discovery.
    let discover = || -> Res<(Vec<Value>, Option<Value>)> {
        let Years {
            years,
            by_year,
            default_div,
        } = result_year_candidates(&me, &stud, &ask)?;
        let mut plans = me
            .sess()
            .get("plans")
            .cloned()
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({}));
        let stud_class = pick(&stud, &["class"]);
        let mut found: Vec<Value> = vec![];
        let mut seen_items: BTreeSet<String> = BTreeSet::new();
        let mut dirty = false;

        for y in &years {
            let ckey = format!("v2:{y}");
            let cached = plans.get(&ckey).cloned();
            let fresh = cached.as_ref().is_some_and(|c| {
                truthy(&c["todo"]) && now() - c["at"].as_f64().unwrap_or(0.0) < PLAN_TTL
            });
            let mut todo: Vec<Value> = match (&cached, fresh) {
                (Some(c), true) => items(&c["todo"]).to_vec(),
                _ => discover_year_plans(
                    y,
                    by_year.get(y).map_or(&[][..], |v| v.as_slice()),
                    &default_div,
                    &stud_class,
                    &extra_sessions,
                    &ask,
                )?,
            };
            if todo.is_empty() {
                todo = cached
                    .as_ref()
                    .map(|c| items(&c["todo"]).to_vec())
                    .unwrap_or_default();
            }
            if todo.is_empty() {
                continue;
            }

            let rows: Vec<Value> = par_map(24, &todo, |p| {
                ask("searchNow", json!({"class_id": p["cls"]["class_id"], "acad_year": y, "div_id": p["div"]["division"], "exam_session": p["ses"]["idsubexam"], "exam_id": p["exam"]["id"], "result_with_scheme": "0"}))
            })
            .into_iter()
            .collect::<Res<_>>()?;
            let mut hits: BTreeSet<(String, String, String)> = BTreeSet::new();
            for (p, r) in todo.iter().zip(&rows) {
                if !r.is_array() || !truthy(r) {
                    continue;
                }
                hits.insert((
                    pystr(&p["ses"]["idsubexam"]),
                    pystr(&p["cls"]["class_id"]),
                    pystr(&p["div"]["division"]),
                ));
                let item_key = pydumps(
                    &json!([y, p["cls"]["sem_disp_name"], p["exam"]["exam_types"], r]),
                    true,
                );
                if seen_items.insert(item_key) {
                    found.push(json!({"year": y, "session": p["ses"]["subexamname"], "class": p["cls"]["sem_disp_name"], "exam": p["exam"]["exam_types"], "rows": r}));
                }
            }
            // Remember which (session, class, division) sittings work, with every core exam, so new components still show up at once.
            if !hits.is_empty() && !fresh {
                let pruned: Vec<Value> = todo
                    .iter()
                    .filter(|p| {
                        hits.contains(&(
                            pystr(&p["ses"]["idsubexam"]),
                            pystr(&p["cls"]["class_id"]),
                            pystr(&p["div"]["division"]),
                        ))
                    })
                    .cloned()
                    .collect();
                plans[&ckey] = json!({"at": now(), "todo": pruned});
                dirty = true;
            }
        }
        Ok((found, dirty.then_some(plans)))
    };
    let (found, cards) = join2(discover, || available_report_cards(&me, &stud));
    let (mut found, new_plans) = found?;
    if let Some(plans) = new_plans {
        me.sess()["plans"] = plans;
        me.sess_save()?;
    }

    let filt = target.join(" ").trim().to_string();
    if !filt.is_empty() {
        found.retain(|b| {
            match_query(
                &filt,
                &[
                    &pystr(&b["year"]),
                    &pystr(&b["class"]),
                    &pystr(&b["session"]),
                    &pystr(&b["exam"]),
                ],
            ) || items(&b["rows"])
                .iter()
                .any(|r| match_query(&filt, &[&gs(r, "subject_code"), &gs(r, "subject_name")]))
        });
    }

    if cx.json {
        let report_cards: Vec<Value> = cards
            .iter()
            .map(|c| json!({"sem": c["sem_num"], "acad_year": c["acad_year"]}))
            .collect();
        return dump_to(w, json!({"results": found, "report_cards": report_cards}));
    }
    if found.is_empty() {
        let matching = if filt.is_empty() {
            String::new()
        } else {
            format!(" matching {}", repr_s(&filt))
        };
        say!(w, "no results found{matching}");
    } else {
        found.sort_by_cached_key(|b| {
            (
                pystr(&b["year"]),
                roman_rank(&pystr(&b["class"])),
                pystr(&b["session"]),
            )
        });
        say!(w, "{}", format_results_summary(&found, ""));
    }
    if !cards.is_empty() {
        let sems = cards
            .iter()
            .map(|c| format!("Sem {}", pystr(&c["sem_num"])))
            .collect::<Vec<_>>()
            .join(", ");
        say!(
            w,
            "\n{}",
            paint(
                "2",
                &format!("Official report card PDFs available: {sems}  (run `icems results save`)")
            )
        );
    }
    Ok(())
}

// --- admit cards -----------------------------------------------------------------

fn probe_admit_cards(
    me: &Me,
    ask: Ask,
    sessions: &[String],
    cid: &str,
    exams: &[Value],
) -> Res<Vec<Value>> {
    if sessions.is_empty() || cid.is_empty() || exams.is_empty() {
        return Ok(vec![]);
    }
    let pairs: Vec<(&String, &Value)> = sessions
        .iter()
        .flat_map(|s| exams.iter().map(move |e| (s, e)))
        .collect();
    let probed: Vec<Option<Value>> = par_map(8, &pairs, |(ses, ex)| -> Res<Option<Value>> {
        let sub = ask(
            "SubmitForm",
            json!({
                "student_class": if truthy(&me.class_id) { me.class_id.clone() } else { json!(cid) },
                "current_acad_yr": blank(&me.year), "admitCardForExamType": ses, "semesterNumeric": cid,
                "exam_component[]": ex.get("id").cloned().unwrap_or_else(|| json!("")),
                "admitCardCourseDisplay": "1", "submit": "Submit"
            }),
        )?;
        Ok(items(&sub["finalClassListArray"]).first().map(|row| json!({"session": ses, "exam": ex, "row": row})))
    })
    .into_iter()
    .collect::<Res<_>>()?;
    Ok(probed.into_iter().flatten().collect())
}

pub fn admit_card(cx: &Ctx, w: &mut dyn Write, target: &[String]) -> Res<()> {
    let me = cx.me(false)?;
    me.need(&["admno", "br_id"])?;
    let ask = |m: &str, extra: Value| -> Res<Value> {
        let p = json!({"from": "app", "method": m, "admnum": me.admno, "user_id": me.admno, "br_id": me.br_id, "client": me.client});
        me.form_opt(ADMIT, merge(p, extra))
    };
    let sems = ask("showSemester", json!({}))?;
    let all_sessions: Vec<String> = items(&sems["sessionNameStore"])
        .iter()
        .filter(|x| truthy(&x["sessionNameStore"]))
        .map(|x| pystr(&x["sessionNameStore"]))
        .collect();
    let yr = blank(&me.year);
    let mut rel_sessions: Vec<String> = all_sessions
        .iter()
        .filter(|s| !yr.is_empty() && s.contains(&yr))
        .cloned()
        .collect();
    if rel_sessions.is_empty() {
        rel_sessions = all_sessions.iter().take(2).cloned().collect();
    }
    let ses_name = rel_sessions.first().cloned().unwrap_or_default();
    let cls = if ses_name.is_empty() {
        Value::Null
    } else {
        ask("showClasses", json!({"exam_session": ses_name}))?
    };
    let classes = items(&cls["selectedClassNameArray"]).to_vec();
    let my_cid = pystr(&me.class_id);
    let cid = if classes.iter().any(|c| pystr(&c["class_id"]) == my_cid) {
        my_cid
    } else if let Some(c) = classes.first() {
        pystr(&c["class_id"])
    } else {
        blank(&me.class_id)
    };
    let ses = if !ses_name.is_empty() && !cid.is_empty() {
        ask(
            "showSession",
            json!({"examsession": ses_name, "semesterNumeric": cid}),
        )?
    } else {
        Value::Null
    };
    let exams = items(&ses["examNameArray"]).to_vec();

    if target.first().is_some_and(|t| t.to_lowercase() == "save") {
        let (want, out_path) = parse_results_save(&target[1..]);
        let want_l = if want.is_empty() {
            "ETE".to_string()
        } else {
            want.clone()
        }
        .to_lowercase();
        let mut picked: Vec<Value> = exams
            .iter()
            .filter(|x| {
                or_str(x, &["componentName", "id"])
                    .to_lowercase()
                    .contains(&want_l)
            })
            .cloned()
            .collect();
        if picked.is_empty() && want.is_empty() {
            picked = exams.iter().take(1).cloned().collect();
        }
        if picked.is_empty() {
            return Err(format!(
                "no exam component matching {} in {ses_name}",
                repr_s(&want)
            ));
        }
        let sessions = if rel_sessions.is_empty() && !ses_name.is_empty() {
            vec![ses_name.clone()]
        } else {
            rel_sessions.clone()
        };
        let published = probe_admit_cards(&me, &ask, &sessions, &cid, &picked)?;
        let Some(first) = published.first() else {
            return Err(format!(
                "no admit card published for {ses_name} ({})",
                if want.is_empty() {
                    gs(&picked[0], "componentName")
                } else {
                    want
                }
            ));
        };
        let row = &first["row"];
        let ex_name = alt(
            or_str(&first["exam"], &["componentName"]),
            if want.is_empty() {
                "admit-card".into()
            } else {
                want.clone()
            },
        )
        .trim()
        .to_string();
        let sub_ex = match &row["subexamtype_admitcard"] {
            Value::Array(a) if a.len() == 1 => a[0].clone(),
            v @ Value::Array(_) => json!(pydumps(v, false)),
            v => v.clone(),
        };
        let payload = json!({
            "from": "app", "action": "printMe", "printFrom": "studentLogin", "myAction": "printMyAdmitCard",
            "att_min_per": or_str(row, &["att_min_per"]), "date_opt": or_str(row, &["date_opt"]),
            "date_from": or_str(row, &["att_from_date"]), "date_to": or_str(row, &["att_to_date"]),
            "sem_type": or_str(row, &["sem_type"]), "this_ass_type": or_str(row, &["this_ass_type"]),
            "acad_year": or_str(row, &["acad_year"]), "admitCardForExamType": or_str(row, &["admitCardForExamType"]),
            "admitCardForExamType_sessionNameStore": or_str(row, &["admitCardForExamType_sessionNameStore"]),
            "print_type": or_str(row, &["print_type"]), "marksheet_type": or_str(row, &["marksheet_type"]),
            "admno": me.admno, "br_id": me.br_id, "class_id": or_str(row, &["class_id"]), "client": me.client,
            "admitCardCourseDisplay": alt(or_str(row, &["admitCardCourseDisplay"]), "1".into()),
            "subexamtype_admitcard": blank(&sub_ex), "exam_type": or_str(row, &["exam_type"]), "report_status": or_str(row, &["report_status"])
        });
        let raw = me.raw(ADMIT_PRINT, payload, true)?;
        let mut slug = String::new();
        for c in ex_name.to_lowercase().chars() {
            if c.is_ascii_lowercase() || c.is_ascii_digit() {
                slug.push(c);
            } else if !slug.ends_with('-') {
                slug.push('-');
            }
        }
        let slug = slug.trim_matches('-');
        let dest = if out_path.is_empty() {
            format!(
                "admit-card-{}.pdf",
                if slug.is_empty() { "exam" } else { slug }
            )
        } else {
            out_path
        };
        return save_pdf(w, &dest, &raw, "admit card");
    }

    let published = probe_admit_cards(&me, &ask, &rel_sessions, &cid, &exams)?;
    if cx.json {
        return dump_to(
            w,
            json!({"sessions": rel_sessions, "classes": classes, "components": exams, "published": published}),
        );
    }

    say!(
        w,
        "{}: {}",
        paint("1", "Active session"),
        if rel_sessions.is_empty() {
            "none".to_string()
        } else {
            rel_sessions.join(", ")
        }
    );
    let cls_desc = classes
        .iter()
        .map(|c| c.get("sem_disp_name").map_or_else(|| cid.clone(), pystr))
        .collect::<Vec<_>>()
        .join(", ");
    say!(
        w,
        "  Class       {}",
        if cls_desc.is_empty() {
            "none"
        } else {
            &cls_desc
        }
    );
    if !published.is_empty() {
        say!(w, "\n{}", paint("1", "Published admit cards"));
        for p in &published {
            let label = or_str(&p["exam"], &["componentName", "id"]);
            say!(
                w,
                "  {}  {}  ({})",
                paint("32", "ready"),
                label.trim(),
                pystr(&p["session"])
            );
        }
        say!(
            w,
            "{}",
            paint("2", "\nRun `icems admit-card save` to download PDF.")
        );
    } else {
        let comps = exams
            .iter()
            .filter(|x| truthy(&x["componentName"]))
            .map(|x| pystr(&x["componentName"]).trim().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        say!(
            w,
            "  Components  {}",
            if comps.is_empty() { "none" } else { &comps }
        );
        say!(w, "{}", paint("2", "  No admit card currently published."));
    }
    Ok(())
}

pub fn exam_form(cx: &Ctx, w: &mut dyn Write) -> Res<()> {
    let me = cx.me(false)?;
    me.need(&["admno", "br_id", "year"])?;
    let r = me.post(FORM, json!({"admnum": me.admno, "branch_id": me.br_id, "client": me.client, "current_acad_yr": me.year, "flag": "1", "from": "app", "selectedclassid": blank(&me.class_id)}))?;
    if cx.json {
        return dump_to(w, r);
    }

    let today_s = cx.today.format("%Y-%m-%d").to_string();
    let unset = |v: &str| ["", "0000-00-00", "1970-01-01"].contains(&v);
    let subex: Vec<&Value> = items(&r["subex"])
        .iter()
        .filter(|x| !unset(&blank(&x["startDate"])) && !unset(&blank(&x["endDate"])))
        .collect();
    let mut current: Vec<&Value> = subex
        .iter()
        .copied()
        .filter(|x| {
            x["academicYear"] == me.year
                || (pystr(&x["startDate"]) <= today_s && today_s <= pystr(&x["endDate"]))
        })
        .collect();
    if current.is_empty() {
        current = subex.iter().take(8).copied().collect();
    }

    if current.is_empty() {
        say!(w, "no current exam forms");
    } else {
        let mut rows = vec![vec![
            "Session".to_string(),
            "Year".into(),
            "Window".into(),
            "Status".into(),
        ]];
        for x in current {
            let (sd, ed) = (gs(x, "startDate"), gs(x, "endDate"));
            let st = if sd <= today_s && today_s <= ed {
                paint("32", "OPEN")
            } else if sd > today_s {
                "upcoming".to_string()
            } else {
                "closed".to_string()
            };
            rows.push(vec![
                gs(x, "subexamname"),
                gs(x, "academicYear"),
                format!("{sd}..{ed}"),
                st,
            ]);
        }
        say!(w, "{}", grid(&rows).join("\n"));
    }
    for x in items(&r["mainex"]) {
        if truthy(&x["mainexamname"]) {
            say!(w, "Main exam: {}", pystr(&x["mainexamname"]));
        }
    }
    Ok(())
}
