//! Pure formatting, math, and parsing helpers.

use chrono::{Datelike, Duration, NaiveDate};
use indexmap::{IndexMap, IndexSet};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};

const COMP_ORDER: [&str; 8] = [
    "IA",
    "IA 2",
    "Mid Term Examination",
    "LAB",
    "LAB Test",
    "Course Based Project",
    "Practical ETE",
    "ETE",
];

fn comp_short(c: &str) -> &str {
    match c {
        "Mid Term Examination" => "MTE",
        "Practical ETE" => "Practical",
        _ => c,
    }
}

static COLOR: AtomicBool = AtomicBool::new(false);

pub fn set_color(on: bool) {
    COLOR.store(on, Ordering::Relaxed);
}

pub fn paint(code: &str, s: &str) -> String {
    if COLOR.load(Ordering::Relaxed) {
        format!("\x1b[{code}m{s}\x1b[0m")
    } else {
        s.to_string()
    }
}

// --- JSON values as Python saw them -------------------------------------------

pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => !matches!(n.as_f64(), Some(f) if f == 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// str(v): None, True, False, bare strings, JSON for numbers and containers.
pub fn pystr(v: &Value) -> String {
    match v {
        Value::Null => "None".into(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

pub fn pyint(v: &Value) -> i64 {
    match v {
        Value::Number(n) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f as i64))
            .unwrap_or(0),
        Value::String(s) => s.trim().parse().unwrap_or(0),
        Value::Bool(b) => *b as i64,
        _ => 0,
    }
}

/// First key holding something other than None or "", stripped.
pub fn pick_opt(d: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .map(|k| &d[*k])
        .find(|v| !v.is_null() && v.as_str() != Some(""))
        .map(|v| pystr(v).trim().to_string())
}

pub fn pick(d: &Value, keys: &[&str]) -> String {
    pick_opt(d, keys).unwrap_or_default()
}

pub fn pick_or(d: &Value, keys: &[&str], default: &str) -> String {
    pick_opt(d, keys).unwrap_or_else(|| default.to_string())
}

/// `a or b or c`: first truthy value, stringified, unstripped.
pub fn or_str(d: &Value, keys: &[&str]) -> String {
    keys.iter()
        .map(|k| &d[*k])
        .find(|v| truthy(v))
        .map(pystr)
        .unwrap_or_default()
}

pub fn items(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], |a| a.as_slice())
}

/// dict.values() for objects, the elements for arrays.
pub fn values(v: &Value) -> Vec<&Value> {
    match v {
        Value::Object(m) => m.values().collect(),
        Value::Array(a) => a.iter().collect(),
        _ => vec![],
    }
}

pub fn full_name(d: &Value, groups: &[&[&str]]) -> String {
    for g in groups {
        let parts: Vec<String> = g
            .iter()
            .filter(|k| !d[**k].is_null() && d[**k].as_str() != Some(""))
            .map(|k| pystr(&d[*k]).trim().to_string())
            .collect();
        if !parts.is_empty() {
            return parts.join(" ");
        }
    }
    String::new()
}

/// First non-empty value of `keys` in nested objects and arrays.
pub fn find<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    if let Value::Object(m) = v {
        for k in keys {
            if let Some(x) = m.get(*k) {
                if !x.is_null() && x.as_str() != Some("") {
                    return Some(x);
                }
            }
        }
        return m.values().find_map(|x| find(x, keys));
    }
    v.as_array()?.iter().find_map(|x| find(x, keys))
}

pub fn dump(w: &mut dyn Write, v: &Value) {
    fn go(v: &Value, depth: usize, out: &mut String) {
        let pad = |n: usize| " ".repeat(n);
        match v {
            Value::Array(a) if !a.is_empty() => {
                out.push('[');
                for (i, x) in a.iter().enumerate() {
                    out.push_str(if i == 0 { "\n" } else { ",\n" });
                    out.push_str(&pad(depth + 1));
                    go(x, depth + 1, out);
                }
                out.push('\n');
                out.push_str(&pad(depth));
                out.push(']');
            }
            Value::Object(m) if !m.is_empty() => {
                out.push('{');
                for (i, (k, x)) in m.iter().enumerate() {
                    out.push_str(if i == 0 { "\n" } else { ",\n" });
                    out.push_str(&pad(depth + 1));
                    out.push_str(&Value::String(k.clone()).to_string());
                    out.push_str(": ");
                    go(x, depth + 1, out);
                }
                out.push('\n');
                out.push_str(&pad(depth));
                out.push('}');
            }
            _ => out.push_str(&v.to_string()),
        }
    }
    let mut s = String::new();
    go(v, 0, &mut s);
    say!(w, "{s}");
}

// --- python-shaped text formatting --------------------------------------------

/// repr(str)
pub fn repr_s(s: &str) -> String {
    let q = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut o = String::from(q);
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if c == q => {
                o.push('\\');
                o.push(c)
            }
            c => o.push(c),
        }
    }
    o.push(q);
    o
}

pub fn ljust(s: &str, w: usize) -> String {
    format!("{s}{}", " ".repeat(w.saturating_sub(s.chars().count())))
}

pub fn rjust(s: &str, w: usize) -> String {
    format!("{}{s}", " ".repeat(w.saturating_sub(s.chars().count())))
}

/// s[:n] counted in characters.
pub fn head(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// repr(float)
pub fn pyfloat(x: f64) -> String {
    if x.fract() == 0.0 && x.abs() < 1e16 {
        format!("{x:.1}")
    } else {
        format!("{x}")
    }
}

/// format(x, "g") for magnitudes below one million.
pub fn fmt_g(x: f64) -> String {
    if x.fract() == 0.0 && x.abs() < 1e15 {
        return format!("{}", x as i64);
    }
    let digits = if x.abs() >= 1.0 {
        x.abs().log10().floor() as i32 + 1
    } else {
        1
    };
    let dec = (6 - digits).max(0) as usize;
    format!("{x:.dec$}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}

pub fn round2(x: f64) -> f64 {
    format!("{x:.2}").parse().unwrap_or(x)
}

pub fn bar(pct: f64, width: usize) -> String {
    let n = (pct.clamp(0.0, 100.0) / 100.0 * width as f64).round_ties_even() as usize;
    "█".repeat(n) + &"░".repeat(width - n)
}

/// Align columns: first left-justified, remaining right-justified.
pub fn grid(rows: &[Vec<String>]) -> Vec<String> {
    let Some(ncol) = rows.iter().map(|r| r.len()).min() else {
        return vec![];
    };
    let w: Vec<usize> = (0..ncol)
        .map(|i| rows.iter().map(|r| r[i].chars().count()).max().unwrap_or(0))
        .collect();
    rows.iter()
        .map(|r| {
            (0..ncol)
                .map(|i| {
                    if i == 0 {
                        ljust(&r[i], w[i])
                    } else {
                        rjust(&r[i], w[i])
                    }
                })
                .collect::<Vec<_>>()
                .join("  ")
        })
        .collect()
}

fn commas(digits: &str) -> String {
    let mut o = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            o.push(',');
        }
        o.push(c);
    }
    o
}

/// INR amount without trailing ".00" noise.
pub fn money(v: &Value) -> String {
    if v.is_null() || v.as_str() == Some("") {
        return "₹0".into();
    }
    let raw = pystr(v);
    let Ok(n) = raw.replace(',', "").trim().parse::<f64>() else {
        return format!("₹{raw}");
    };
    let sign = if n < 0.0 { "-" } else { "" };
    if n.fract() == 0.0 {
        format!("₹{sign}{}", commas(&format!("{:.0}", n.abs())))
    } else {
        let s = format!("{:.2}", n.abs());
        let (i, f) = s.split_once('.').unwrap_or((&s, "00"));
        format!("₹{sign}{}.{f}", commas(i))
    }
}

// --- dates ----------------------------------------------------------------------

pub fn today() -> NaiveDate {
    chrono::Local::now().date_naive()
}

pub fn iso(s: &str) -> Option<NaiveDate> {
    if s.len() == 10 {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
    } else {
        None
    }
}

/// ('Tue 3 Nov', 'tomorrow')
pub fn when(d: NaiveDate, today: NaiveDate) -> (String, String) {
    let n = (d - today).num_days();
    let rel = match n {
        0 => "today".to_string(),
        1 => "tomorrow".to_string(),
        -1 => "yesterday".to_string(),
        n if n > 0 => format!("in {n} days"),
        n => format!("{} days ago", -n),
    };
    (
        format!("{} {} {}", d.format("%a"), d.day(), d.format("%b")),
        rel,
    )
}

/// '', 'today', 'yesterday', 'tomorrow', 'next', 'prev', or YYYY-MM-DD.
pub fn parse_day(spec: Option<&str>, today: NaiveDate) -> Option<NaiveDate> {
    let s = spec.unwrap_or("").trim().to_lowercase();
    match s.as_str() {
        "" | "today" => Some(today),
        "yesterday" => Some(today - Duration::days(1)),
        "tomorrow" => Some(today + Duration::days(1)),
        "next" => Some(today + Duration::days(7)),
        "prev" => Some(today - Duration::days(7)),
        _ => iso(&s),
    }
}

pub fn mins(t: &str) -> i64 {
    let c: Vec<char> = t.chars().collect();
    let n = |a: usize, b: usize| {
        c.get(a..b.min(c.len())).map_or(0, |s| {
            s.iter().collect::<String>().trim().parse().unwrap_or(0)
        })
    };
    n(0, 2) * 60 + n(3, 5)
}

/// Classes to attend in each part (>0) or miss in each part (<=0) to meet the target fraction.
pub fn gap(parts: &[(i64, i64)], target: f64) -> i64 {
    let active: Vec<_> = parts.iter().filter(|p| p.1 != 0).collect();
    if active.is_empty() {
        return 0;
    }
    let mean = |n: i64| {
        active
            .iter()
            .map(|&&(a, d)| (a + n.max(0)) as f64 / (d + n.abs()) as f64)
            .sum::<f64>()
            / active.len() as f64
    };
    let mut n = 0;
    if mean(0) < target {
        loop {
            n += 1;
            if mean(n) >= target {
                return n;
            }
        }
    }
    while mean(-(n + 1)) >= target {
        n += 1;
    }
    -n
}

/// Consecutive ISO dates sharing a label become 'YYYY-MM-DD..YYYY-MM-DD'.
pub fn collapse_spans(list: &[(String, String)]) -> Vec<(String, String)> {
    let Some(first) = list.first() else {
        return vec![];
    };
    let span = |a: &str, b: &str| {
        if a == b {
            a.to_string()
        } else {
            format!("{a}..{b}")
        }
    };
    let mut out = vec![];
    let (mut start, mut end, mut label) = (first.0.clone(), first.0.clone(), first.1.clone());
    for (d, l) in &list[1..] {
        let step = matches!((iso(d), iso(&end)), (Some(a), Some(b)) if (a - b).num_days() == 1);
        if *l == label && step {
            end = d.clone();
        } else {
            out.push((span(&start, &end), label));
            (start, end, label) = (d.clone(), d.clone(), l.clone());
        }
    }
    out.push((span(&start, &end), label));
    out
}

// --- timetable slots --------------------------------------------------------------

pub fn slot_from(e: &Value) -> String {
    or_str(e, &["fromTime", "fromtime"])
}

pub fn slot_to(e: &Value) -> String {
    or_str(e, &["toTime", "totime"])
}

pub fn slot_date(e: &Value) -> String {
    or_str(e, &["fromDate", "date"])
}

/// Course name; substituted slots omit it from subject_full.
pub fn slot_title(e: &Value) -> String {
    let kind = or_str(e, &["lectType", "LectType"]);
    let full = or_str(e, &["subject_full"]);
    let parsed = if full.contains(" - ") {
        let tail = full.splitn(2, " - ").last().unwrap_or("");
        tail.split(&format!(" ({kind})"))
            .next()
            .unwrap_or("")
            .trim()
            .to_string()
    } else {
        String::new()
    };
    if parsed.is_empty() {
        or_str(e, &["SubName", "sub_Fulltname", "sub_Code"])
    } else {
        parsed
    }
}

pub fn slot_teacher(e: &Value) -> String {
    let join = |ks: [&str; 3]| {
        ks.iter()
            .filter(|k| truthy(&e[**k]))
            .map(|k| pystr(&e[*k]))
            .collect::<Vec<_>>()
            .join(" ")
    };
    if truthy(&e["empFName"]) {
        return pystr(&e["empFName"]);
    }
    if truthy(&e["EmpFirstName_alt"]) {
        return format!(
            "{} (sub)",
            join(["EmpFirstName_alt", "EmpMiddleName_alt", "EmpLastName_alt"])
        );
    }
    join(["EmpFirstName", "EmpMiddleName", "EmpLastName"])
}

// --- semesters and queries ------------------------------------------------------

/// Uppercased N in "Sem N" / "Semester N" (digits or roman), as the first word-bounded match.
pub fn sem_token(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80;
    for i in 0..b.len().saturating_sub(2) {
        if !b[i..i + 3].eq_ignore_ascii_case(b"sem") || (i > 0 && word(b[i - 1])) {
            continue;
        }
        let mut j = i + 3;
        if b.len() >= j + 5 && b[j..j + 5].eq_ignore_ascii_case(b"ester") {
            j += 5;
        }
        let ws = b[j..]
            .iter()
            .take_while(|c| c.is_ascii_whitespace())
            .count();
        if ws == 0 {
            continue;
        }
        j += ws;
        let n = b[j..]
            .iter()
            .take_while(|c| matches!(c.to_ascii_lowercase(), b'i' | b'v' | b'x' | b'0'..=b'9'))
            .count();
        if n > 0 && b.get(j + n).map_or(true, |&c| !word(c)) {
            return Some(s[j..j + n].to_uppercase());
        }
    }
    None
}

/// (rank, text): semester number for sorting; 999 when there is none.
pub fn roman_rank(s: &str) -> (i64, String) {
    let Some(tok) = sem_token(s) else {
        return (999, s.to_string());
    };
    if tok.bytes().all(|c| c.is_ascii_digit()) {
        return (tok.parse().unwrap_or(999), s.to_string());
    }
    let (mut total, mut prev) = (0, 0);
    for ch in tok.chars().rev() {
        let v = match ch {
            'I' => 1,
            'V' => 5,
            _ => 10,
        };
        total += if v < prev { -v } else { v };
        prev = v;
    }
    (if total == 0 { 999 } else { total }, s.to_string())
}

fn sem_arg(q: &str) -> Option<&str> {
    let rest = q.strip_prefix("sem")?;
    let rest = rest.strip_prefix("ester").unwrap_or(rest);
    Some(rest.trim_start())
}

fn has_word(hay: &str, needle: &str) -> bool {
    hay.match_indices(needle).any(|(i, _)| {
        let ok =
            |c: Option<char>| c.map_or(true, |c| !(c.is_ascii_lowercase() || c.is_ascii_digit()));
        ok(hay[..i].chars().next_back()) && ok(hay[i + needle.len()..].chars().next())
    })
}

/// Case-insensitive substring, initials, or Sem N <-> Roman.
pub fn match_query(query: &str, texts: &[&str]) -> bool {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    const ROMAN: [&str; 8] = ["i", "ii", "iii", "iv", "v", "vi", "vii", "viii"];
    let mut variants: Vec<String> = vec![];
    if let Some(arg) = sem_arg(&q) {
        let pair = match arg {
            d if d.len() == 1 && matches!(d.as_bytes()[0], b'1'..=b'8') => Some((
                d.to_string(),
                ROMAN[(d.as_bytes()[0] - b'1') as usize].to_string(),
            )),
            r if !r.is_empty() && r.bytes().all(|c| matches!(c, b'i' | b'v' | b'x')) => ROMAN
                .iter()
                .position(|x| *x == r)
                .map(|i| ((i + 1).to_string(), r.to_string())),
            _ => None,
        };
        if let Some((n, r)) = pair {
            variants = vec![
                format!("sem {r}"),
                format!("sem{r}"),
                format!("sem {n}"),
                format!("sem{n}"),
            ];
        }
    }
    const STOP: [&str; 7] = ["and", "of", "the", "in", "for", "to", "a"];
    texts.iter().any(|t| {
        let low = t.to_lowercase();
        if !variants.is_empty() {
            return variants.iter().any(|v| has_word(&low, v));
        }
        if low.contains(&q) {
            return true;
        }
        let words: Vec<&str> = low
            .split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit()))
            .filter(|w| !w.is_empty())
            .collect();
        let ini: String = words.iter().filter_map(|w| w.chars().next()).collect();
        let major: String = words
            .iter()
            .filter(|w| !STOP.contains(w))
            .filter_map(|w| w.chars().next())
            .collect();
        q == ini
            || q == major
            || (q.chars().count() >= 2 && (ini.starts_with(&q) || major.starts_with(&q)))
    })
}

pub fn api_rows(r: &Value) -> Vec<Value> {
    let d = if r.is_object() { &r["data"] } else { r };
    let rows = if d.is_object() {
        if truthy(&d["result"]) {
            &d["result"]
        } else {
            &d["data"]
        }
    } else {
        d
    };
    items(rows).to_vec()
}

// --- results table --------------------------------------------------------------

/// "18.00/20" -> "18/20"; "DB/20" -> "DB"; "A-/B" -> "A–".
fn marks(s: &str) -> String {
    if !s.starts_with(|c: char| c.is_ascii_digit()) {
        return s.split('/').next().unwrap_or("").replace('-', "–");
    }
    let mut o = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('.') {
        let zeros = rest[i + 1..].bytes().take_while(|&c| c == b'0').count();
        let after = &rest[i + 1 + zeros..];
        o.push_str(&rest[..i]);
        if zeros > 0 && (after.is_empty() || after.starts_with('/')) {
            rest = after;
        } else {
            o.push('.');
            rest = &rest[i + 1..];
        }
    }
    o + rest
}

struct Subject {
    name: String,
    cells: IndexMap<String, Vec<(String, String)>>,
}

struct Semester {
    year: String,
    sessions: Vec<String>,
    subjects: IndexMap<String, Subject>,
}

/// One aligned table per semester; re-sits fill in marks missing from the first sitting.
pub fn format_results_summary(found: &[Value], year: &str) -> String {
    let mut sems: BTreeMap<(String, String), Semester> = BTreeMap::new();
    for b in found {
        let sem_yr = or_str(b, &["year"]);
        let sem_yr = if sem_yr.is_empty() {
            year.to_string()
        } else {
            sem_yr
        };
        let (class, session) = (pystr(&b["class"]), pystr(&b["session"]));
        let sem = sems
            .entry((sem_yr.clone(), class))
            .or_insert_with(|| Semester {
                year: sem_yr,
                sessions: vec![],
                subjects: IndexMap::new(),
            });
        if !sem.sessions.contains(&session) {
            sem.sessions.push(session.clone());
        }
        for r in items(&b["rows"]) {
            let raw = pystr(&r["subject_name"]);
            let name = raw
                .strip_suffix(" - PP")
                .unwrap_or(&raw)
                .replace(" - PR", " (PR)");
            let subj = sem
                .subjects
                .entry(pystr(&r["subject_code"]))
                .or_insert_with(|| Subject {
                    name,
                    cells: IndexMap::new(),
                });
            for e in items(&r["exams"]) {
                for k in items(&e["components"]) {
                    let got = subj.cells.entry(pystr(&k["component"])).or_default();
                    let cell = (session.clone(), pystr(&k["marks_display"]));
                    if !got.contains(&cell) {
                        got.push(cell);
                    }
                }
            }
        }
    }

    let mut blocks = vec![];
    for ((_, cls), sem) in &sems {
        let mut comps: IndexSet<&String> = IndexSet::new();
        for s in sem.subjects.values() {
            comps.extend(s.cells.keys());
        }
        let mut comps: Vec<&String> = comps.into_iter().collect();
        comps.sort_by_key(|c| {
            COMP_ORDER
                .iter()
                .position(|x| *x == c.as_str())
                .unwrap_or(COMP_ORDER.len())
        });
        let mut rows = vec![std::iter::once("Subject".to_string())
            .chain(comps.iter().map(|c| comp_short(c).to_string()))
            .collect::<Vec<_>>()];
        let mut notes = vec![];
        for s in sem.subjects.values() {
            let mut row = vec![s.name.clone()];
            for c in &comps {
                let Some(got) = s.cells.get(*c).filter(|g| !g.is_empty()) else {
                    row.push("–".into());
                    continue;
                };
                let best = got
                    .iter()
                    .find(|g| g.1.starts_with(|c: char| c.is_ascii_digit()))
                    .unwrap_or(&got[0]);
                let star = best.0 != got[0].0 && best.1 != got[0].1;
                row.push(marks(&best.1) + if star { "*" } else { "" });
                if star {
                    notes.push(format!(
                        "* {} {}: {} in {} (first sitting: {})",
                        s.name,
                        comp_short(c),
                        marks(&best.1),
                        best.0,
                        marks(&got[0].1)
                    ));
                }
            }
            rows.push(row);
        }
        if rows[1..]
            .iter()
            .any(|r| r[1..].iter().any(|c| c == "******"))
        {
            notes.push("****** = result pending".into());
        }
        if rows[1..].iter().any(|r| r.iter().any(|c| c == "DB")) {
            notes.push("DB = debarred in that sitting".into());
        }
        let title = [cls.clone(), sem.year.clone(), sem.sessions.join(" + ")]
            .into_iter()
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let mut lines = grid(&rows);
        lines.extend(notes);
        blocks.push(format!("\n{}\n{}", paint("1", &title), lines.join("\n")));
    }
    blocks.join("\n").trim_start_matches('\n').to_string()
}

// --- HTML to text ---------------------------------------------------------------

/// Named entities beyond the Latin-1 block are limited to the handful portal pages use.
pub fn unescape(s: &str) -> String {
    const LATIN1: &str = "nbsp iexcl cent pound curren yen brvbar sect uml copy ordf laquo not shy reg macr deg plusmn sup2 sup3 acute micro para middot cedil sup1 ordm raquo frac14 frac12 frac34 iquest Agrave Aacute Acirc Atilde Auml Aring AElig Ccedil Egrave Eacute Ecirc Euml Igrave Iacute Icirc Iuml ETH Ntilde Ograve Oacute Ocirc Otilde Ouml times Oslash Ugrave Uacute Ucirc Uuml Yacute THORN szlig agrave aacute acirc atilde auml aring aelig ccedil egrave eacute ecirc euml igrave iacute icirc iuml eth ntilde ograve oacute ocirc otilde ouml divide oslash ugrave uacute ucirc uuml yacute thorn yuml";
    fn entity(name: &str, latin1: &str) -> Option<char> {
        if let Some(n) = name.strip_prefix('#') {
            let cp = match n.strip_prefix(['x', 'X']) {
                Some(h) => u32::from_str_radix(h, 16).ok()?,
                None => n.parse().ok()?,
            };
            return Some(
                char::from_u32(cp)
                    .filter(|&c| c != '\0')
                    .unwrap_or('\u{FFFD}'),
            );
        }
        Some(match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            "ndash" => '–',
            "mdash" => '—',
            "lsquo" => '‘',
            "rsquo" => '’',
            "ldquo" => '“',
            "rdquo" => '”',
            "bull" => '•',
            "hellip" => '…',
            "trade" => '™',
            "euro" => '€',
            _ => char::from_u32(160 + latin1.split(' ').position(|n| n == name)? as u32)?,
        })
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    let legacy = |s: &str| -> Option<(char, usize)> {
        let lim = s
            .bytes()
            .take(6)
            .take_while(u8::is_ascii_alphanumeric)
            .count();
        (1..=lim).rev().find_map(|n| {
            let name = &s[..n];
            let ok = matches!(name, "amp" | "lt" | "gt" | "quot")
                || LATIN1.split(' ').any(|x| x == name);
            ok.then(|| entity(name, LATIN1).map(|c| (c, n))).flatten()
        })
    };
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 1..];
        let matched = tail
            .find(';')
            .filter(|&j| j <= 32)
            .and_then(|j| entity(&tail[..j], LATIN1).map(|c| (c, j + 1)))
            .or_else(|| legacy(tail));
        match matched {
            Some((c, used)) => {
                out.push(c);
                rest = &tail[used..];
            }
            None => {
                out.push('&');
                rest = tail;
            }
        }
    }
    out + rest
}

/// Index of the next '<' that opens a tag, comment, or declaration.
fn next_markup(s: &str) -> usize {
    let b = s.as_bytes();
    (0..b.len())
        .find(|&i| {
            b[i] == b'<'
                && b.get(i + 1)
                    .is_some_and(|&c| c.is_ascii_alphabetic() || matches!(c, b'/' | b'!' | b'?'))
        })
        .unwrap_or(b.len())
}

/// Non-empty readable lines of an HTML document.
pub fn html_text(raw: &str) -> Vec<String> {
    let mut out = String::new();
    let mut skip = false;
    let mut rest = raw;
    while !rest.is_empty() {
        if next_markup(rest) != 0 {
            let c0 = rest.chars().next().map_or(1, char::len_utf8);
            let n = next_markup(&rest[c0..]) + c0;
            if !skip {
                let t = unescape(&rest[..n])
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                if !t.is_empty() {
                    out.push_str(&t);
                    out.push(' ');
                }
            }
            rest = &rest[n..];
            continue;
        }
        if let Some(r) = rest.strip_prefix("<!--") {
            rest = r.find("-->").map_or("", |j| &r[j + 3..]);
            continue;
        }
        if rest.starts_with("<!") || rest.starts_with("<?") {
            rest = rest.find('>').map_or("", |j| &rest[j + 1..]);
            continue;
        }
        let mut quote = None;
        let mut end = rest.len();
        for (i, c) in rest.char_indices().skip(1) {
            match (quote, c) {
                (None, '>') => {
                    end = i;
                    break;
                }
                (None, '"' | '\'') => quote = Some(c),
                (Some(q), c) if c == q => quote = None,
                _ => {}
            }
        }
        let inner = &rest[1..end];
        rest = rest.get(end + 1..).unwrap_or("");
        let closing = inner.starts_with('/');
        let name = inner
            .trim_start_matches('/')
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or("")
            .to_lowercase();
        let is_raw = name == "style" || name == "script";
        if !closing {
            if is_raw {
                skip = true;
                let close = format!("</{name}");
                rest = rest
                    .to_ascii_lowercase()
                    .find(&close)
                    .map_or("", |j| &rest[j..]);
                continue;
            }
        } else if is_raw {
            skip = false;
            continue;
        }
        let self_closing = !closing && inner.ends_with('/');
        if (closing || self_closing)
            && matches!(
                name.as_str(),
                "div" | "tr" | "p" | "li" | "br" | "h1" | "h2" | "h3" | "h4"
            )
        {
            out.push('\n');
        }
    }
    out.split('\n')
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn s(a: &[&str]) -> Vec<String> {
        a.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn gap_below_and_above_target() {
        // 25/40 needs x with (25+x)/(40+x) >= 0.75, so x = 20
        assert_eq!(gap(&[(25, 40)], 0.75), 20);
        // 36/(40+x) >= 0.75 allows x = 8 misses
        assert_eq!(gap(&[(36, 40)], 0.75), -8);
        assert_eq!(gap(&[(33, 39), (24, 28)], 0.75), -4);
        assert_eq!(gap(&[], 0.75), 0);
    }

    #[test]
    fn when_relative_labels() {
        let r = d(2026, 12, 10);
        assert_eq!(when(r, r), ("Thu 10 Dec".into(), "today".into()));
        assert_eq!(
            when(d(2026, 12, 11), r),
            ("Fri 11 Dec".into(), "tomorrow".into())
        );
        assert_eq!(
            when(d(2026, 12, 8), r),
            ("Tue 8 Dec".into(), "2 days ago".into())
        );
    }

    #[test]
    fn grid_alignment() {
        let rows = vec![
            s(&["Subject", "MTE"]),
            s(&["Java", "18/20"]),
            s(&["DSA", "20/20"]),
        ];
        assert_eq!(
            grid(&rows),
            ["Subject    MTE", "Java     18/20", "DSA      20/20"]
        );
    }

    #[test]
    fn bar_rounds_half_to_even() {
        assert_eq!(bar(25.0, 10), "██░░░░░░░░");
        assert_eq!(bar(75.0, 10), "████████░░");
        assert_eq!(bar(150.0, 4), "████");
    }

    #[test]
    fn html_text_strips_style_and_tags() {
        let raw = "<style>.a{color:red}</style><div><h3>SLIP</h3><p>Name: Om</p></div>";
        assert_eq!(html_text(raw), ["SLIP", "Name: Om"]);
        assert_eq!(html_text("<p title=\"a>b\">x &amp; y &#8377;5 &eacute;</p><!-- c --><script>if(a<b){}</script>z"), ["x & y ₹5 é", "z"]);
    }

    #[test]
    fn substituted_timetable_slot_fallbacks() {
        let sub = json!({
            "AltChangeId": "323925", "date": "2026-12-08", "fromtime": "09:20", "totime": "10:10", "lectType": "PP",
            "SubName": "Java Programming", "EmpFirstName_alt": "Dr. A.", "EmpMiddleName_alt": "K.", "EmpLastName_alt": "Verma",
            "subject_full": "Btech_CSE II 2025-2026 Sem III -  (PP) CS203 Section-A (Room-101)"
        });
        assert_eq!(slot_date(&sub), "2026-12-08");
        assert_eq!(slot_from(&sub), "09:20");
        assert_eq!(slot_to(&sub), "10:10");
        assert_eq!(slot_title(&sub), "Java Programming");
        assert_eq!(slot_teacher(&sub), "Dr. A. K. Verma (sub)");

        let normal = json!({"fromDate": "2026-12-08", "fromTime": "08:30", "toTime": "09:20", "lectType": "PP", "empFName": "Verma Dr. A. K.", "subject_full": "Btech_CSE II 2025-2026 Sem III - COA (PP) CS201"});
        assert_eq!(slot_title(&normal), "COA");
        assert_eq!(slot_teacher(&normal), "Verma Dr. A. K.");
    }

    fn row(code: &str, name: &str, comp: &str, marks: &str) -> Value {
        json!({"subject_code": code, "subject_name": name, "exams": [{"components": [{"component": comp, "marks_display": marks}]}]})
    }

    #[test]
    fn results_summary_resit_and_db() {
        let found = vec![
            json!({"session": "Fall 2026", "class": "Sem III", "exam": "MTE", "rows": [row("CS101", "Java - PP", "Mid Term Examination", "DB")]}),
            json!({"session": "Re-Exam", "class": "Sem III", "exam": "MTE", "rows": [row("CS101", "Java - PP", "Mid Term Examination", "18.00/20")]}),
        ];
        let out = format_results_summary(&found, "2026-2027");
        assert!(out.contains("18/20*"), "{out}");
        assert!(out.contains("first sitting: DB"), "{out}");
    }

    #[test]
    fn results_summary_multi_year_and_pending_note() {
        let found = vec![
            json!({"year": "2025-2026", "session": "Winter 2025-26", "class": "Sem II", "exam": "MTE", "rows": [row("CS102", "DSA - PP", "Mid Term Examination", "19.00/20")]}),
            json!({"year": "2026-2027", "session": "Fall 2026-27", "class": "Sem III", "exam": "MTE", "rows": [row("CS201", "COA - PP", "Mid Term Examination", "******")]}),
        ];
        let out = format_results_summary(&found, "");
        assert!(out.contains("Sem II · 2025-2026 · Winter 2025-26"), "{out}");
        assert!(out.contains("Sem III · 2026-2027 · Fall 2026-27"), "{out}");
        assert!(out.contains("****** = result pending"), "{out}");
    }

    #[test]
    fn marks_display() {
        assert_eq!(marks("18.00/20"), "18/20");
        assert_eq!(marks("7.50/10"), "7.50/10");
        assert_eq!(marks("20.0"), "20");
        assert_eq!(marks("A-/B"), "A–");
    }

    #[test]
    fn api_rows_variants() {
        assert_eq!(
            api_rows(&json!({"data": {"result": [{"a": 1}]}})),
            [json!({"a": 1})]
        );
        assert_eq!(api_rows(&json!({"data": [{"b": 2}]})), [json!({"b": 2})]);
        assert_eq!(api_rows(&json!([{"c": 3}])), [json!({"c": 3})]);
        assert!(api_rows(&json!({})).is_empty());
    }

    #[test]
    fn parse_day_match_query_money_and_collapse() {
        let r = d(2026, 12, 18);
        assert_eq!(parse_day(None, r), Some(r));
        assert_eq!(parse_day(Some("yesterday"), r), Some(d(2026, 12, 17)));
        assert_eq!(parse_day(Some("tomorrow"), r), Some(d(2026, 12, 19)));
        assert_eq!(parse_day(Some("next"), r), Some(d(2026, 12, 25)));
        assert_eq!(parse_day(Some("prev"), r), Some(d(2026, 12, 11)));
        assert_eq!(parse_day(Some("2026-10-16"), r), Some(d(2026, 10, 16)));
        assert_eq!(parse_day(Some("2026-13-01"), r), None);

        assert!(match_query(
            "coa",
            &["Computer Organization and Architecture"]
        ));
        assert!(match_query("CS201", &["CS201", "COA"]));
        assert!(match_query("sem1", &["Sem I"]));
        assert!(match_query("sem2", &["Sem 2"]));
        assert!(match_query("semester iii", &["Sem 3"]));
        assert!(!match_query("sem1", &["Sem II"]));
        assert!(!match_query("sem1", &["Sem III"]));
        assert!(!match_query("os", &["Database Management Systems"]));

        assert_eq!(money(&json!(10000)), "₹10,000");
        assert_eq!(money(&json!("250.50")), "₹250.50");
        assert_eq!(money(&json!("1,234,567.5")), "₹1,234,567.50");
        assert_eq!(money(&json!(0)), "₹0");
        assert_eq!(money(&Value::Null), "₹0");
        assert_eq!(money(&json!("n/a")), "₹n/a");

        let spans = collapse_spans(&[
            ("2026-07-01".into(), "ETE".into()),
            ("2026-07-02".into(), "ETE".into()),
            ("2026-07-05".into(), "Holiday".into()),
        ]);
        assert_eq!(
            spans,
            [
                ("2026-07-01..2026-07-02".to_string(), "ETE".to_string()),
                ("2026-07-05".to_string(), "Holiday".to_string())
            ]
        );
    }

    #[test]
    fn semester_tokens_and_ranks() {
        assert_eq!(sem_token("Btech Sem III"), Some("III".into()));
        assert_eq!(sem_token("Btech Semester 4 (A)"), Some("4".into()));
        assert_eq!(sem_token("Seminar"), None);
        assert_eq!(sem_token("Sem IIIa"), None);
        assert_eq!(roman_rank("Sem IV").0, 4);
        assert_eq!(roman_rank("Sem IX").0, 9);
        assert_eq!(roman_rank("Sem 7").0, 7);
        assert_eq!(roman_rank("Final").0, 999);
    }

    #[test]
    fn number_formats_follow_python() {
        assert_eq!(fmt_g(75.0), "75");
        assert_eq!(fmt_g(75.5), "75.5");
        assert_eq!(fmt_g(99.9), "99.9");
        assert_eq!(pyfloat(75.0), "75.0");
        assert_eq!(pyfloat(66.67), "66.67");
        assert_eq!(round2(66.666), 66.67);
        assert_eq!(round2(0.125), 0.12);
    }

    #[test]
    fn unescape_legacy_entities_without_semicolons() {
        assert_eq!(
            unescape("H O S T E L &nbsp R E C E I P T"),
            "H O S T E L \u{00a0} R E C E I P T"
        );
        assert_eq!(
            unescape("a &amp b &lt&gt &copy2026 &apos x"),
            "a & b <> ©2026 &apos x"
        );
        assert_eq!(
            html_text("<p>H O S T E L &nbsp R E C E I P T</p>"),
            vec!["H O S T E L R E C E I P T"]
        );
    }

    #[test]
    fn dump_matches_python_indent_one() {
        let mut out = vec![];
        dump(&mut out, &json!({"a": [1, 2.0], "b": {}, "c": "é\n"}));
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "{\n \"a\": [\n  1,\n  2.0\n ],\n \"b\": {},\n \"c\": \"é\\n\"\n}\n"
        );
    }
}
