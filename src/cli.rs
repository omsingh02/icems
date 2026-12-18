//! Command-line parsing and dispatch. Mirrors the argparse surface of the Python CLI.

use crate::commands::{self, Ctx};
use crate::http::{Res, PROTOCOL};
use crate::render::repr_s;
use std::io::Write;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const HELP: &str = include_str!("help.txt");

#[derive(Clone, Copy, PartialEq)]
enum Arity {
    One,
    Opt,
    Many,
}

struct Arg {
    metavar: &'static str,
    help: &'static str,
    arity: Arity,
}

struct Spec {
    name: &'static str,
    desc: &'static str,
    args: &'static [Arg],
    json: bool,
}

const fn arg(metavar: &'static str, help: &'static str, arity: Arity) -> Arg {
    Arg {
        metavar,
        help,
        arity,
    }
}

const fn spec(name: &'static str, desc: &'static str, args: &'static [Arg]) -> Spec {
    Spec {
        name,
        desc,
        args,
        json: true,
    }
}

static SPECS: &[Spec] = &[
    Spec {
        name: "login",
        desc: "Sign in with OTP",
        args: &[
            arg("contact", "registered email or phone", Arity::One),
            arg("otp", "OTP code (prompts if omitted)", Arity::Opt),
        ],
        json: false,
    },
    Spec {
        name: "logout",
        desc: "Remove saved local session",
        args: &[],
        json: false,
    },
    spec(
        "profile",
        "Personal details, registration slip, and session",
        &[],
    ),
    spec(
        "performance",
        "Attendance, dues, next classes/exams, and results",
        &[],
    ),
    spec(
        "attendance",
        "Attendance summary or daily log",
        &[arg(
            "DATE",
            "optional day (today, yesterday, YYYY-MM-DD)",
            Arity::Opt,
        )],
    ),
    spec(
        "timetable",
        "Weekly class timetable",
        &[arg(
            "DATE",
            "optional week anchor (today, tomorrow, next, prev, YYYY-MM-DD)",
            Arity::Opt,
        )],
    ),
    spec(
        "results",
        "Exam marks and downloadable report card PDFs",
        &[arg(
            "ARG",
            "filter query or 'save [sem] [path]'",
            Arity::Many,
        )],
    ),
    spec("seating", "Exam seating plan", &[]),
    spec(
        "admit-card",
        "Admit card publish status and PDF download",
        &[arg(
            "ARG",
            "'save [exam] [path]' to download PDF",
            Arity::Many,
        )],
    ),
    spec("exam-form", "Exam form windows and status", &[]),
    spec(
        "enrollment",
        "Class progression and registered courses",
        &[],
    ),
    spec(
        "lms",
        "Courses, materials, and assignments",
        &[arg(
            "SUBJECT",
            "filter by code, name, or acronym",
            Arity::Opt,
        )],
    ),
    spec("assignments", "Course and submitted assignments", &[]),
    spec(
        "fees",
        "Fee dues, undertaking, receipts, and NEFT",
        &[arg("RECEIPT", "receipt ID/number to inspect", Arity::Many)],
    ),
    spec("calendar", "Holidays, events, and academic calendar", &[]),
    spec(
        "notifications",
        "Portal notifications and circulars",
        &[arg("ID", "circular ID to read full body", Arity::Opt)],
    ),
    spec("feedback", "Feedback cycles, subjects, and surveys", &[]),
    spec("mentorship", "Assigned mentor and meeting log", &[]),
    spec("grievance", "Grievance tickets", &[]),
    spec("requests", "Service and counselling requests", &[]),
    spec(
        "medical-leave",
        "Medical leave eligibility and records",
        &[],
    ),
    spec("exams", "Online exams", &[]),
    spec("placement", "Placement drives", &[]),
    spec("certificates", "Certificates and requests", &[]),
    spec("digilocker", "ABC / DigiLocker link status", &[]),
];

pub struct Parsed {
    spec: &'static Spec,
    pub json: bool,
    pos: Vec<String>,
}

pub enum Outcome {
    /// Run a command.
    Run(Parsed),
    /// Text for stdout, exit 0.
    Print(String),
    /// Text for stderr, exit 2.
    Usage(String),
}

fn top_help() -> String {
    format!(
        "usage: icems <command> [args]\n\n{}",
        HELP.replace("{proto}", PROTOCOL)
    )
}

fn usage_line(s: &Spec) -> String {
    let mut u = format!("usage: icems {} [-h]", s.name);
    if s.json {
        u.push_str(" [--json]");
    }
    for a in s.args {
        match a.arity {
            Arity::One => u.push_str(&format!(" {}", a.metavar)),
            Arity::Opt => u.push_str(&format!(" [{}]", a.metavar)),
            Arity::Many => u.push_str(&format!(" [{} ...]", a.metavar)),
        }
    }
    u
}

fn sub_help(s: &Spec) -> String {
    let mut rows: Vec<(String, &str)> = vec![];
    let mut out = format!("{}\n\n{}\n", usage_line(s), s.desc);
    if !s.args.is_empty() {
        out.push_str("\npositional arguments:\n");
        rows.extend(s.args.iter().map(|a| (a.metavar.to_string(), a.help)));
    }
    let opts: Vec<(String, &str)> =
        std::iter::once(("-h, --help".to_string(), "show this help message and exit"))
            .chain(
                s.json
                    .then(|| ("--json".to_string(), "print raw JSON response")),
            )
            .collect();
    let width = rows
        .iter()
        .chain(opts.iter())
        .map(|r| r.0.len())
        .max()
        .unwrap_or(0)
        .min(22)
        + 2;
    for (label, help) in &rows {
        out.push_str(&format!("  {label:<width$}{help}\n", width = width));
    }
    out.push_str("\noptions:\n");
    for (label, help) in &opts {
        out.push_str(&format!("  {label:<width$}{help}\n", width = width));
    }
    out
}

fn is_number(s: &str) -> bool {
    s.parse::<f64>().is_ok()
}

pub fn parse(args: &[String]) -> Outcome {
    let Some(first) = args.first() else {
        return Outcome::Print(top_help());
    };
    match first.as_str() {
        "-h" | "--help" => return Outcome::Print(top_help()),
        "-V" | "--version" => {
            return Outcome::Print(format!("icems {VERSION} (protocol {PROTOCOL})\n"))
        }
        _ => {}
    }
    let top_usage = "usage: icems <command> [args]\n";
    let Some(spec) = SPECS.iter().find(|s| s.name == first) else {
        let names: Vec<String> = SPECS.iter().map(|s| repr_s(s.name)).collect();
        let msg = if first.starts_with('-') && first.len() > 1 {
            format!("icems: error: unrecognized arguments: {first}\n")
        } else {
            format!(
                "icems: error: argument command: invalid choice: {} (choose from {})\n",
                repr_s(first),
                names.join(", ")
            )
        };
        return Outcome::Usage(format!("{top_usage}{msg}"));
    };

    let (mut json, mut only_pos) = (false, false);
    let (mut pos, mut extra) = (vec![], vec![]);
    for t in &args[1..] {
        match t.as_str() {
            _ if only_pos => pos.push(t.clone()),
            "--" => only_pos = true,
            "-h" | "--help" => return Outcome::Print(sub_help(spec)),
            "--json" if spec.json => json = true,
            s if s.len() > 1 && s.starts_with('-') && !is_number(s) => extra.push(t.clone()),
            _ => pos.push(t.clone()),
        }
    }

    let required = spec.args.iter().filter(|a| a.arity == Arity::One).count();
    let capacity = if spec.args.iter().any(|a| a.arity == Arity::Many) {
        usize::MAX
    } else {
        spec.args.len()
    };
    let fail = |msg: String| {
        Outcome::Usage(format!(
            "{}\nicems {}: error: {msg}\n",
            usage_line(spec),
            spec.name
        ))
    };
    if pos.len() < required {
        let missing: Vec<&str> = spec
            .args
            .iter()
            .filter(|a| a.arity == Arity::One)
            .skip(pos.len())
            .map(|a| a.metavar)
            .collect();
        return fail(format!(
            "the following arguments are required: {}",
            missing.join(", ")
        ));
    }
    if pos.len() > capacity {
        extra.extend(pos.split_off(capacity));
    }
    if !extra.is_empty() {
        return fail(format!("unrecognized arguments: {}", extra.join(" ")));
    }
    Outcome::Run(Parsed { spec, json, pos })
}

/// Run the parsed command. `ask` reads a line from a person at a terminal, or is None.
pub fn dispatch(
    cx: &Ctx,
    w: &mut dyn Write,
    p: &Parsed,
    ask: Option<&dyn Fn() -> Option<String>>,
) -> Res<()> {
    let at = |i: usize| p.pos.get(i).map(String::as_str);
    match p.spec.name {
        "login" => commands::login(cx, w, at(0).unwrap_or(""), at(1), ask),
        "logout" => commands::logout(cx, w),
        "profile" => commands::profile(cx, w),
        "performance" => commands::performance(cx, w),
        "attendance" => commands::attendance(cx, w, at(0)),
        "timetable" => commands::timetable(cx, w, at(0)),
        "results" => commands::results(cx, w, &p.pos),
        "seating" => commands::seating(cx, w),
        "admit-card" => commands::admit_card(cx, w, &p.pos),
        "exam-form" => commands::exam_form(cx, w),
        "enrollment" => commands::enrollment(cx, w),
        "lms" => commands::lms(cx, w, at(0)),
        "assignments" => commands::assignments(cx, w),
        "fees" => commands::fees(cx, w, &p.pos),
        "calendar" => commands::calendar(cx, w),
        "notifications" => commands::notifications(cx, w, at(0)),
        "feedback" => commands::feedback(cx, w),
        "mentorship" => commands::mentorship(cx, w),
        "grievance" => commands::grievance(cx, w),
        "requests" => commands::requests(cx, w),
        "medical-leave" => commands::medical_leave(cx, w),
        "exams" => commands::exams_online(cx, w),
        "placement" => commands::placement(cx, w),
        "certificates" => commands::certificates(cx, w),
        "digilocker" => commands::digilocker(cx, w),
        other => Err(format!("unknown command {}", repr_s(other))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    fn rejected(a: &[&str]) -> bool {
        matches!(parse(&args(a)), Outcome::Usage(_))
    }

    #[test]
    fn bare_help_and_minimal_flags() {
        let Outcome::Print(out) = parse(&[]) else {
            panic!("bare icems prints help")
        };
        assert!(
            out.contains("usage: icems <command> [args]") && out.contains("attendance [DATE]"),
            "{out}"
        );
        assert!(!out.contains("--account") && !out.contains("--summary") && out.contains("v3.2.8"));

        for removed in [
            "--account",
            "--year",
            "--class-id",
            "--timeout",
            "--retries",
            "--refresh",
            "--raw",
            "-s",
            "--summary",
            "--day",
            "--target",
            "--pdf",
            "--receipts",
            "--circulars",
        ] {
            assert!(rejected(&["attendance", removed]), "{removed}");
        }

        let Outcome::Run(p) = parse(&args(&["results", "save", "sem1", "--json"])) else {
            panic!("results parses")
        };
        assert_eq!(
            (p.spec.name, p.pos.as_slice(), p.json),
            (
                "results",
                &["save".to_string(), "sem1".to_string()][..],
                true
            )
        );

        assert!(rejected(&["login", "a@b.com", "--json"]));
    }

    #[test]
    fn arity_and_errors() {
        assert!(rejected(&["login"]), "contact is required");
        assert!(rejected(&["attendance", "a", "b"]), "one date at most");
        assert!(rejected(&["nope"]));
        assert!(matches!(
            parse(&args(&["login", "a@b.com", "123456"])),
            Outcome::Run(_)
        ));
        assert!(matches!(
            parse(&args(&["fees", "--json", "R-1"])),
            Outcome::Run(_)
        ));
        let Outcome::Print(v) = parse(&args(&["-V"])) else {
            panic!()
        };
        assert_eq!(v, format!("icems {VERSION} (protocol 3.2.8)\n"));
        let Outcome::Print(h) = parse(&args(&["attendance", "-h"])) else {
            panic!()
        };
        assert!(
            h.starts_with("usage: icems attendance [-h] [--json] [DATE]\n") && h.contains("--json"),
            "{h}"
        );
    }

    #[test]
    fn every_spec_is_dispatched() {
        let src = include_str!("cli.rs");
        for s in SPECS {
            assert!(
                src.contains(&format!("\"{}\" =>", s.name)),
                "{} has no dispatch arm",
                s.name
            );
        }
    }
}
