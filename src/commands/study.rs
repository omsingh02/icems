//! Enrollment, LMS courses, and assignments.

use super::*;
use indexmap::IndexMap;
use std::collections::HashSet;

// --- small helpers -----------------------------------------------------------------

/// `me["year"] or ""`
fn or_empty(v: &Value) -> Value {
    if truthy(v) {
        v.clone()
    } else {
        json!("")
    }
}

/// `str(c.get("id") or c.get("class_id"))` for classes that have one.
fn class_id(c: &Value) -> Option<String> {
    let v = first_truthy(&[&c["id"], &c["class_id"]]);
    truthy(v).then(|| pystr(v))
}

/// The rows of a reply that is either a list or an object holding the list under one of `keys`.
fn rows_of(res: &Value, keys: &[&str]) -> Vec<Value> {
    match res {
        Value::Array(a) => a.clone(),
        Value::Object(_) => items(first_truthy(
            &keys.iter().map(|k| &res[*k]).collect::<Vec<_>>(),
        ))
        .to_vec(),
        _ => vec![],
    }
}

/// `"+".join(parts) or "–"` and friends.
fn joined_or_dash(parts: &[String], sep: &str) -> String {
    if parts.is_empty() {
        "–".into()
    } else {
        parts.join(sep)
    }
}

/// Whole numbers without ".0", as Python prints `int(x)` or `x`.
fn num_text(x: f64) -> String {
    if x.fract() == 0.0 {
        format!("{}", x as i64)
    } else {
        x.to_string()
    }
}

fn push_new(list: &mut Vec<String>, item: String) {
    if !item.is_empty() && !list.contains(&item) {
        list.push(item);
    }
}

// --- enrollment --------------------------------------------------------------------

struct Registered {
    code: String,
    name: String,
    types: Vec<String>,
    credits: f64,
    date: String,
}

pub fn enrollment(cx: &Ctx, w: &mut dyn Write) -> Res<()> {
    let me = cx.me(false)?;
    me.need(&["admno", "br_id"])?;
    let stud = stud_data(&me, false)?;
    let cid = alt(pick(&stud, &["classid"]), blank(&me.class_id));
    let yr = alt(pick(&stud, &["acad_yr", "academic_year"]), blank(&me.year));
    let slip_p = json!({"admno": me.admno, "client": me.client, "from": "app", "branch_id": me.br_id, "is_future_class": "", "classid": cid, "acad_yr": yr, "method": "get_slip_data"});
    let crs_p = json!({"admnum": me.admno, "client": me.client, "from": "app", "branch_id": me.br_id, "classid": cid, "acad_yr": yr, "method": "my_course_data"});
    let (slip, my_crs) = join2(
        || me.post_opt(ENROLL, slip_p),
        || me.post_opt(ENROLL, crs_p),
    );
    let slip = obj(Some(&slip?));
    let my_crs = my_crs.map_or_else(|_| json!({}), |v| obj(Some(&v)));
    if cx.json {
        return dump_to(
            w,
            json!({"student_data": stud, "slip_data": slip, "my_course_data": my_crs}),
        );
    }

    let limit = blank(&stud["my_classcredit_limit"]);
    let or_admno = |k: &str, default: String| stud.get(k).map_or(default, pystr);
    let title = format!(
        "{} · {} · {}",
        or_admno("fullname", pystr(&me.admno)),
        or_admno("admissionno", pystr(&me.admno)),
        or_admno("class", cid.clone())
    );
    say!(w, "{}", paint("1", &title));
    let prev = items(&stud["prev_details"])
        .iter()
        .filter(|p| truthy(&p["class"]))
        .map(|p| format!("{} ({})", pick(p, &["class"]), pick(p, &["div"])))
        .collect::<Vec<_>>()
        .join(", ");
    if !prev.is_empty() {
        say!(w, "  Previous classes  {prev}");
    }

    let courses = first_truthy(&[&slip["courselist"], &my_crs["my_course"]]);
    let mut grouped: IndexMap<(String, String), Registered> = IndexMap::new();
    for c in items(courses).iter().filter(|c| c.is_object()) {
        let code = pick(c, &["sub_code", "subject_code", "SubCode"]);
        let name = pick(c, &["sub_name", "subject_name", "SubName", "subname"]);
        let g = grouped
            .entry((code.clone(), name.clone()))
            .or_insert_with(|| Registered {
                code,
                name,
                types: vec![],
                credits: 0.0,
                date: String::new(),
            });
        push_new(
            &mut g.types,
            pick(c, &["lec_type", "lect_type", "LectType", "course_type"]),
        );
        if let Ok(cr) = pick_or(c, &["sub_credit", "credits", "credit"], "0").parse::<f64>() {
            if cr > g.credits {
                g.credits = cr;
            }
        }
        let dt = head(&pick(c, &["FinalizedDate", "datetime"]), 10);
        if !dt.is_empty() && g.date.is_empty() {
            g.date = dt;
        }
    }

    let tail = if limit.is_empty() {
        String::new()
    } else {
        format!("   credit limit {limit}")
    };
    say!(
        w,
        "\n{}{tail}",
        paint("1", &format!("Registered courses ({})", grouped.len()))
    );
    if grouped.is_empty() {
        say!(w, "  none");
        return Ok(());
    }
    let mut rows = vec![vec![
        "Code".to_string(),
        "Subject".into(),
        "Type".into(),
        "Credits".into(),
        "Finalized".into(),
    ]];
    let mut total = 0.0;
    for g in grouped.values() {
        total += g.credits;
        let credits = if g.credits != 0.0 {
            num_text(g.credits)
        } else {
            "–".into()
        };
        rows.push(vec![
            g.code.clone(),
            g.name.clone(),
            joined_or_dash(&g.types, "+"),
            credits,
            if g.date.is_empty() {
                "–".into()
            } else {
                g.date.clone()
            },
        ]);
    }
    for ln in grid(&rows) {
        say!(w, "  {ln}");
    }
    if total != 0.0 {
        let of_limit = if limit.is_empty() {
            String::new()
        } else {
            format!(" / {limit}")
        };
        say!(w, "  Total credits: {}{of_limit}", num_text(total));
    }
    Ok(())
}

// --- lms & assignments -------------------------------------------------------------

/// One subject with its sittings (PP, PR, ...) folded together.
struct Course {
    code: String,
    name: String,
    types: Vec<String>,
    credits: f64,
    faculty: Vec<String>,
    emails: Vec<String>,
    sub_ids: Vec<String>,
    pairs: Vec<(String, String)>,
}

impl Course {
    fn label(&self) -> String {
        format!("{} {}", self.code, self.name).trim().to_string()
    }

    fn to_json(&self) -> Value {
        let strings = |v: &[String]| Value::Array(v.iter().map(|s| json!(s)).collect());
        json!({
            "code": self.code, "name": self.name, "types": strings(&self.types), "credits": self.credits,
            "faculty": strings(&self.faculty), "emails": strings(&self.emails), "sub_ids": strings(&self.sub_ids),
            "pairs": Value::Array(self.pairs.iter().map(|(e, s)| json!([e, s])).collect::<Vec<_>>())
        })
    }
}

fn courses_json(by_cid: &IndexMap<String, Vec<Course>>) -> Value {
    Value::Object(
        by_cid
            .iter()
            .map(|(cid, cs)| {
                (
                    cid.clone(),
                    Value::Array(cs.iter().map(Course::to_json).collect()),
                )
            })
            .collect(),
    )
}

fn rows_json(by_sid: &IndexMap<String, Vec<Value>>) -> Value {
    Value::Object(
        by_sid
            .iter()
            .map(|(sid, rows)| (sid.clone(), Value::Array(rows.clone())))
            .collect(),
    )
}

fn dedup_lms_subjects(subjs: &[Value]) -> Vec<Course> {
    let mut grouped: IndexMap<(String, String), Course> = IndexMap::new();
    for s in subjs {
        let name = pick(s, &["SubName", "sub_Fulltname", "SubjectName", "ClassNBR"]);
        let code = pick(s, &["SubCode", "sub_shortname"]);
        let g = grouped
            .entry((code.clone(), name.clone()))
            .or_insert_with(|| Course {
                code,
                name,
                types: vec![],
                credits: 0.0,
                faculty: vec![],
                emails: vec![],
                sub_ids: vec![],
                pairs: vec![],
            });
        push_new(&mut g.types, pick(s, &["LectType", "lec_type"]));
        if let Ok(cr) = pick_or(s, &["sub_credit"], "0").parse::<f64>() {
            if cr > g.credits {
                g.credits = cr;
            }
        }
        push_new(
            &mut g.faculty,
            full_name(s, &[&["EmpFirstName", "EmpMiddleName", "EmpLastName"]]),
        );
        push_new(&mut g.emails, pick(s, &["EmpEmail"]));
        let sid = pick(s, &["SubId", "subid", "subjectId"]);
        let eid = pick(s, &["EmpId", "empid", "EmpCode"]);
        if !sid.is_empty() {
            let pair = (eid, sid.clone());
            if !g.pairs.contains(&pair) {
                g.pairs.push(pair);
            }
        }
        push_new(&mut g.sub_ids, sid);
    }
    grouped.into_values().collect()
}

type ClassCourses = (Vec<Value>, IndexMap<String, Vec<Course>>);

fn courses_by_class(raw: IndexMap<String, Value>) -> IndexMap<String, Vec<Course>> {
    raw.into_iter()
        .filter(|(_, r)| r.is_object())
        .map(|(cid, r)| (cid, dedup_lms_subjects(items(&r["Subjects"]))))
        .collect()
}

fn lms_classes_and_courses(me: &Me, use_cache: bool) -> Res<ClassCourses> {
    let yr = or_empty(&me.year);
    let ckey = format!("lms:{}:{}", pystr(&yr), pystr(&me.br_id));
    if use_cache {
        let hit = {
            let sess = me.sess();
            sess["plans"].get(&ckey).and_then(|c| {
                let fresh = crate::http::now() - c["at"].as_f64().unwrap_or(0.0) < PLAN_TTL;
                let cls_arr = c["classes"].as_array().filter(|a| !a.is_empty())?;
                let raw_obj = c["raw"].as_object().filter(|o| !o.is_empty())?;
                if !fresh {
                    return None;
                }
                let raw: IndexMap<String, Value> = raw_obj
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect();
                Some((cls_arr.clone(), courses_by_class(raw)))
            })
        };
        if let Some(cached) = hit {
            return Ok(cached);
        }
    }

    let cls = me.post(LMS, json!({"From": "App", "action": "getClasses", "client": me.client, "branch_id": me.br_id, "year": yr, "curyear": yr, "admno": me.admno}))?;
    let cls_list = items(&cls).to_vec();
    let cids: Vec<String> = cls_list.iter().filter_map(class_id).collect();
    let resps = par_map(6, &cids, |cid| me.post_opt(LMS, json!({"From": "App", "action": "getClassesLists", "client": me.client, "class": cid, "year": yr, "curyear": yr, "admnum": me.admno}))).into_iter().collect::<Res<Vec<_>>>()?;
    let mut raw: IndexMap<String, Value> = IndexMap::new();
    let mut raw_json = serde_json::Map::new();
    for (cid, r) in cids.into_iter().zip(resps) {
        raw_json.insert(cid.clone(), r.clone());
        raw.insert(cid, r);
    }
    if !cls_list.is_empty() && !raw_json.is_empty() {
        {
            let mut sess = me.sess();
            if !sess["plans"].is_object() {
                sess["plans"] = json!({});
            }
            sess["plans"][&ckey] =
                json!({"at": crate::http::now(), "classes": cls_list, "raw": raw_json});
        }
        me.sess_save()?;
    }
    Ok((cls_list, courses_by_class(raw)))
}

/// What `lms <subject>` fetches for each matched course.
enum Job<'a> {
    Material(&'a str, &'a str),
    Assignment(&'a str),
}

pub fn lms(cx: &Ctx, w: &mut dyn Write, subject: Option<&str>) -> Res<()> {
    let me = cx.me(false)?;
    me.need(&["admno", "br_id"])?;
    let filt = subject.unwrap_or("");
    let (cls_list, by_cid) = lms_classes_and_courses(&me, !cx.json || !filt.is_empty())?;
    if filt.is_empty() {
        if cx.json {
            return dump_to(
                w,
                json!({"classes": cls_list, "courses": courses_json(&by_cid)}),
            );
        }
        for c in &cls_list {
            let cid = class_id(c).unwrap_or_default();
            say!(
                w,
                "{}",
                paint("1", &c.get("class").map_or_else(|| cid.clone(), pystr))
            );
            let courses = by_cid.get(&cid).map_or(&[][..], Vec::as_slice);
            if courses.is_empty() {
                say!(w, "  no subjects");
                continue;
            }
            let mut rows = vec![vec![
                "Code / Subject".to_string(),
                "Type".into(),
                "Cr".into(),
                "Faculty".into(),
            ]];
            for g in courses {
                let cr = if g.credits != 0.0 {
                    fmt_g(g.credits)
                } else {
                    "–".into()
                };
                rows.push(vec![
                    g.label(),
                    joined_or_dash(&g.types, "+"),
                    cr,
                    joined_or_dash(&g.faculty, ", "),
                ]);
            }
            for ln in grid(&rows) {
                say!(w, "  {ln}");
            }
        }
        say!(
            w,
            "{}",
            paint(
                "2",
                "\nRun `icems lms <subject>` for syllabus, materials, and assignments."
            )
        );
        return Ok(());
    }

    let matched: Vec<(&Value, &Course)> = cls_list
        .iter()
        .flat_map(|c| {
            by_cid
                .get(&class_id(c).unwrap_or_default())
                .into_iter()
                .flatten()
                .map(move |g| (c, g))
        })
        .filter(|(_, g)| match_query(filt, &[&g.code, &g.name]))
        .collect();
    if matched.is_empty() {
        return Err(format!("no LMS course matching {}", repr_s(filt)));
    }

    let yr = or_empty(&me.year);
    let mut jobs: Vec<Job> = vec![];
    for (_, g) in &matched {
        jobs.extend(g.pairs.iter().map(|(eid, sid)| Job::Material(eid, sid)));
    }
    for (_, g) in &matched {
        jobs.extend(g.sub_ids.iter().map(|sid| Job::Assignment(sid)));
    }
    let replies = par_map(8, &jobs, |job| {
        match job {
        Job::Material(eid, sid) => me.post_opt(LMS, json!({"From": "App", "action": "studyMaterail", "client": me.client, "empid": eid, "subjectId": sid, "curyear": yr})),
        Job::Assignment(sid) => me.post_opt(LMS, json!({"client": me.client, "From": "App", "action": "lmsAssignments", "year": yr, "admno": me.admno, "subid": sid})),
    }
    });
    let mut materials_by_sid: IndexMap<String, Vec<Value>> = IndexMap::new();
    let mut assigns_by_sid: IndexMap<String, Vec<Value>> = IndexMap::new();
    for (job, reply) in jobs.iter().zip(replies) {
        let res = reply.unwrap_or(Value::Null);
        match job {
            Job::Material(_, sid) => materials_by_sid
                .entry(sid.to_string())
                .or_default()
                .extend(rows_of(&res, &["material", "data"])),
            Job::Assignment(sid) => assigns_by_sid
                .entry(sid.to_string())
                .or_default()
                .extend(rows_of(&res, &["data", "assignments"])),
        }
    }

    if cx.json {
        let pairs: Vec<Value> = matched
            .iter()
            .map(|(c, g)| json!([c, g.to_json()]))
            .collect();
        return dump_to(
            w,
            json!({"matched": pairs, "materials": rows_json(&materials_by_sid), "assignments": rows_json(&assigns_by_sid)}),
        );
    }

    for (_, g) in &matched {
        say!(w, "{}", paint("1", &g.label()));
        let types = g.types.join("+");
        let type_credits = if g.credits != 0.0 {
            format!(
                "{} · {} cr",
                if types.is_empty() { "–" } else { &types },
                fmt_g(g.credits)
            )
        } else {
            types.clone()
        };
        kv(
            w,
            &[
                ("Type / Credits", type_credits),
                ("Faculty", g.faculty.join(", ")),
                ("Email", g.emails.join(", ")),
            ],
        );
        let mut mats: Vec<&Value> = vec![];
        let mut seen: HashSet<String> = HashSet::new();
        for sid in &g.sub_ids {
            for m in materials_by_sid
                .get(sid)
                .into_iter()
                .flatten()
                .filter(|m| m.is_object())
            {
                if seen.insert(pydumps(
                    &json!([
                        m["topic"],
                        m["title"],
                        m["ref_book"],
                        m["material_url"],
                        m["file_name"]
                    ]),
                    true,
                )) {
                    mats.push(m);
                }
            }
        }
        if !mats.is_empty() {
            say!(
                w,
                "\n  {}",
                paint("1", &format!("Study materials ({})", mats.len()))
            );
            for m in &mats {
                let title = alt(
                    pick(m, &["topic", "title", "unit_name", "name", "description"]),
                    pick(m, &["ref_book"]),
                );
                let url = pick(
                    m,
                    &[
                        "material_url",
                        "file_url",
                        "url",
                        "link",
                        "file_path",
                        "document_url",
                    ],
                );
                let book = pick(m, &["ref_book", "book_name"]);
                let mut line = if !title.is_empty() {
                    title.clone()
                } else if !url.is_empty() {
                    url.clone()
                } else {
                    "item".to_string()
                };
                if !book.is_empty() && book != title {
                    line.push_str(&format!("  [{book}]"));
                }
                if !url.is_empty() {
                    line.push_str(&format!("  {url}"));
                }
                say!(w, "    {line}");
            }
        }
        let asns: Vec<&Value> = g
            .sub_ids
            .iter()
            .flat_map(|sid| assigns_by_sid.get(sid).into_iter().flatten())
            .filter(|x| x.is_object())
            .collect();
        if !asns.is_empty() {
            say!(
                w,
                "\n  {}",
                paint("1", &format!("Assignments ({})", asns.len()))
            );
            for x in &asns {
                let due = pick(x, &["due_date", "last_date", "submission_date"]);
                let due = if due.is_empty() {
                    String::new()
                } else {
                    format!("  due {due}")
                };
                say!(
                    w,
                    "    {}{due}",
                    pick_or(x, &["title", "assignment_name", "topic"], "Assignment")
                );
            }
        }
        if mats.is_empty() && asns.is_empty() {
            say!(w, "  No study materials or assignments uploaded.");
        }
    }
    Ok(())
}

pub fn assignments(cx: &Ctx, w: &mut dyn Write) -> Res<()> {
    let me = cx.me(false)?;
    me.need(&["admno", "br_id", "year"])?;
    let sub_p = json!({"FROM": "App", "action": "get_submitdata", "branch_id": me.br_id, "client": me.client, "adnonum": me.admno, "academicyear": me.year});
    let (sub, lms) = join2(
        || me.form_opt(ASSIGN, sub_p),
        || lms_classes_and_courses(&me, true),
    );
    let sub_data = sub.unwrap_or_else(|_| json!([]));
    let (_, by_cid) = lms?;
    let unique: Vec<(&str, &str, &str)> = by_cid
        .values()
        .flatten()
        .flat_map(|g| {
            g.sub_ids
                .iter()
                .map(move |sid| (g.code.as_str(), g.name.as_str(), sid.as_str()))
        })
        .collect();
    let results = par_map(8, &unique, |(_, _, sid)| me.post_opt(LMS, json!({"client": me.client, "From": "App", "action": "lmsAssignments", "year": me.year, "admno": me.admno, "subid": sid}))).into_iter().collect::<Res<Vec<_>>>()?;
    if cx.json {
        let lms_assignments: Vec<Value> = unique
            .iter()
            .zip(&results)
            .filter(|(_, r)| truthy(r))
            .map(|((code, name, _), r)| json!({"code": code, "name": name, "items": r}))
            .collect();
        return dump_to(
            w,
            json!({"submitted": sub_data, "lms_assignments": lms_assignments}),
        );
    }

    let mut shown = 0;
    for ((code, name, _), r) in unique.iter().zip(&results) {
        for x in rows_of(r, &["data", "assignments"])
            .iter()
            .filter(|x| x.is_object())
        {
            shown += 1;
            let due = pick_or(x, &["due_date", "last_date", "submission_date"], "–");
            let st = pick_or(x, &["status", "submit_status"], "pending");
            say!(
                w,
                "  {} {} {} {}",
                ljust(code, 10),
                ljust(&due, 12),
                ljust(&st, 10),
                pick_or(x, &["title", "assignment_name", "topic"], name)
            );
        }
    }
    for x in rows_of(&sub_data, &["data", "result"])
        .iter()
        .filter(|x| x.is_object())
    {
        shown += 1;
        let code = pick_or(x, &["sub_code", "subject_code"], "–");
        let date = pick_or(x, &["submit_date", "last_date"], "–");
        say!(
            w,
            "  {} {} submitted  {}",
            ljust(&code, 10),
            ljust(&date, 12),
            pick(x, &["title", "assignment_name", "subject_name"])
        );
    }
    if shown == 0 {
        say!(w, "no assignments posted for {}", pystr(&me.year));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::testkit::*;
    use super::*;
    use crate::http::fake::{j, Fake};

    fn enroll_net() -> impl Net {
        Fake(|_url: &str, p: &Value| match p["method"].as_str() {
            Some("student_data") => j(
                json!({"fullname": "Alex Student", "admissionno": "A1", "class": "Sem III", "classid": "cls-3", "my_classcredit_limit": "25", "prev_details": [{"class": "Sem II", "div": "A"}, {"class": "", "div": "B"}]}),
            ),
            Some("get_slip_data") => {
                assert_eq!(p["admno"], "A1");
                j(json!({"courselist": [
                    {"sub_code": "CS201", "sub_name": "COA", "lec_type": "PP", "sub_credit": "4.00", "FinalizedDate": "2026-07-28"},
                    {"sub_code": "CS201", "sub_name": "COA", "lec_type": "PR", "sub_credit": "0.00", "FinalizedDate": "2026-07-28"}
                ]}))
            }
            Some("my_course_data") => j(json!({})),
            _ => Err(format!("unexpected {p}")),
        })
    }

    #[test]
    fn enrollment_groups_sittings_and_totals_credits() {
        let kit = Kit::new();
        let net = enroll_net();
        let (r, out) = capture(|w| enrollment(&kit.ctx(&net, false), w));
        r.unwrap();
        assert!(
            out.contains("CS201")
                && out.contains("COA")
                && out.contains("PP+PR")
                && out.contains("Total credits: 4 / 25"),
            "{out}"
        );
        assert!(
            out.starts_with("Alex Student · A1 · Sem III\n  Previous classes  Sem II (A)\n"),
            "{out}"
        );
        assert!(
            out.contains("Registered courses (1)   credit limit 25") && out.contains("2026-07-28"),
            "{out}"
        );
    }

    #[test]
    fn enrollment_falls_back_to_my_course_data_and_json() {
        let kit = Kit::new();
        let net = Fake(|_u: &str, p: &Value| match p["method"].as_str() {
            Some("student_data") => j(json!({"classid": "cls-3"})),
            Some("get_slip_data") => Err("down".into()),
            _ => j(
                json!({"my_course": [{"subject_code": "MA101", "subject_name": "Maths", "course_type": "PP", "credits": "3.5"}]}),
            ),
        });
        // a failed slip is an error; the course list is only a fallback for an empty slip
        let (r, _) = capture(|w| enrollment(&kit.ctx(&net, false), w));
        assert!(r.unwrap_err().contains("down"));

        let net = Fake(|_u: &str, p: &Value| match p["method"].as_str() {
            Some("student_data") => j(json!({"classid": "cls-3"})),
            Some("get_slip_data") => Ok(vec![]),
            _ => j(
                json!({"my_course": [{"subject_code": "MA101", "subject_name": "Maths", "course_type": "PP", "credits": "3.5"}]}),
            ),
        });
        let (r, out) = capture(|w| enrollment(&kit.ctx(&net, false), w));
        r.unwrap();
        assert!(
            out.contains("MA101")
                && out.contains("3.5")
                && out.contains("Total credits: 3.5\n")
                && !out.contains("credit limit"),
            "{out}"
        );
        let (r, out) = capture(|w| enrollment(&kit.ctx(&net, true), w));
        r.unwrap();
        assert!(
            out.contains("\"student_data\"")
                && out.contains("\"slip_data\": {}")
                && out.contains("\"my_course_data\""),
            "{out}"
        );
    }

    fn lms_net() -> impl Net {
        Fake(|_url: &str, p: &Value| match p["action"].as_str() {
            Some("getClasses") => j(json!([{"id": "cls-3", "class": "Sem III"}])),
            Some("getClassesLists") => j(json!({"Subjects": [
                {"SubCode": "CS201", "SubName": "Computer Organization and Architecture", "LectType": "PP", "sub_credit": "4.00", "SubId": "7", "EmpId": "E1", "EmpFirstName": "Prof", "EmpLastName": "A", "EmpEmail": "a@example.com"},
                {"SubCode": "CS201", "SubName": "Computer Organization and Architecture", "LectType": "PR", "sub_credit": "0.00", "SubId": "7", "EmpId": "E2", "EmpFirstName": "Prof", "EmpLastName": "B", "EmpEmail": "b@example.com"}
            ]})),
            Some("studyMaterail") => {
                j(json!([{"topic": "Unit 1", "material_url": "https://drive.google.com/u1"}]))
            }
            Some("lmsAssignments") => {
                j(json!([{"title": "Cache Design", "due_date": "2026-11-10"}]))
            }
            _ => Err(format!("unexpected {p}")),
        })
    }

    #[test]
    fn lms_merges_sittings_into_one_course() {
        let kit = Kit::new();
        let net = lms_net();
        let (r, out) = capture(|w| lms(&kit.ctx(&net, false), w, None));
        r.unwrap();
        assert_eq!(out.matches("CS201").count(), 1, "{out}");
        assert!(
            out.contains("PP+PR") && out.contains("Prof A, Prof B"),
            "{out}"
        );
        assert!(
            out.starts_with("Sem III\n")
                && out.ends_with(
                    "\nRun `icems lms <subject>` for syllabus, materials, and assignments.\n"
                ),
            "{out}"
        );
    }

    #[test]
    fn lms_subject_lists_materials_and_assignments() {
        let kit = Kit::new();
        let net = lms_net();
        let (r, out) = capture(|w| lms(&kit.ctx(&net, false), w, Some("COA")));
        r.unwrap();
        assert!(
            out.contains("Unit 1") && out.contains("https://drive.google.com/u1"),
            "{out}"
        );
        assert!(
            out.contains("Cache Design") && out.contains("due 2026-11-10"),
            "{out}"
        );
        assert!(
            out.contains("Study materials (1)") && out.contains("Assignments (1)"),
            "the two faculty rows share one material: {out}"
        );
        assert!(
            out.contains("PP+PR · 4 cr") && out.contains("a@example.com, b@example.com"),
            "{out}"
        );
    }

    #[test]
    fn lms_unmatched_subject_is_an_error_and_json_keeps_shape() {
        let kit = Kit::new();
        let net = lms_net();
        let (r, _) = capture(|w| lms(&kit.ctx(&net, false), w, Some("zzz")));
        assert_eq!(r.unwrap_err(), "no LMS course matching 'zzz'");
        let (r, out) = capture(|w| lms(&kit.ctx(&net, true), w, None));
        r.unwrap();
        assert!(
            out.contains("\"credits\": 4.0")
                && out.contains("\"pairs\": [")
                && out.contains("\"cls-3\""),
            "{out}"
        );
    }

    #[test]
    fn assignments_lists_lms_and_submitted() {
        let kit = Kit::new();
        let net = Fake(|_u: &str, p: &Value| match p["action"].as_str() {
            Some("get_submitdata") => j(
                json!({"data": [{"sub_code": "CS201", "submit_date": "2026-11-01", "title": "Report"}]}),
            ),
            Some("getClasses") | Some("getClassesLists") | Some("lmsAssignments") => {
                lms_net_reply(p)
            }
            _ => Err(format!("unexpected {p}")),
        });
        let (r, out) = capture(|w| assignments(&kit.ctx(&net, false), w));
        r.unwrap();
        assert!(
            out.contains("  CS201      2026-11-10   pending    Cache Design\n"),
            "{out}"
        );
        assert!(
            out.contains("  CS201      2026-11-01   submitted  Report\n"),
            "{out}"
        );

        let kit = Kit::new();
        let net = Fake(|_u: &str, p: &Value| match p["action"].as_str() {
            Some("get_submitdata") => Err("HTTP 500".into()),
            Some("getClasses") => j(json!([])),
            _ => Err(format!("unexpected {p}")),
        });
        let (r, out) = capture(|w| assignments(&kit.ctx(&net, false), w));
        r.unwrap();
        assert_eq!(out, "no assignments posted for 2026-2027\n");
    }

    #[test]
    fn lms_and_assignments_reuse_cached_course_catalog() {
        let kit = Kit::new();
        let net = lms_net();
        let (r, _) = capture(|w| lms(&kit.ctx(&net, false), w, None));
        r.unwrap();
        // Second run must serve from session.json cache without touching getClasses/getClassesLists.
        let cached_only = Fake(|_u: &str, p: &Value| match p["action"].as_str() {
            Some("get_submitdata") => j(json!([])),
            Some("lmsAssignments") => {
                j(json!([{"title": "Cached Task", "due_date": "2026-11-12"}]))
            }
            other => Err(format!("unexpected uncached call: {other:?}")),
        });
        let (r, out) = capture(|w| lms(&kit.ctx(&cached_only, false), w, None));
        r.unwrap();
        assert!(out.contains("CS201"), "{out}");
        let (r, out) = capture(|w| assignments(&kit.ctx(&cached_only, false), w));
        r.unwrap();
        assert!(out.contains("Cached Task"), "{out}");
    }

    fn lms_net_reply(p: &Value) -> Res<Vec<u8>> {
        lms_net().bytes(&crate::http::Req {
            url: "https://x.icloudems.com/",
            payload: p,
            auth: "",
            referer: "",
            form: false,
            timeout: 1,
            retries: 0,
        })
    }
}
