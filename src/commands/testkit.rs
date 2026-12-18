//! Shared fixtures for command tests: a signed-in session on disk and helpers to capture output.

use super::Ctx;
use crate::http::fake::Tmp;
use crate::http::{Net, Res};
use chrono::NaiveDate;
use serde_json::{json, Value};

/// URL-safe base64 without padding, enough to forge a JWT body.
fn b64url(b: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut o = String::new();
    for c in b.chunks(3) {
        let n = c.iter().fold(0u32, |a, &x| a << 8 | x as u32) << (8 * (3 - c.len()));
        for i in 0..=c.len() {
            o.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    o
}

/// A signed-in student (client GUSTUDENTAPP, admission A1, branch 11, year 2026-2027, class cls-3).
pub(crate) struct Kit {
    pub tmp: Tmp,
}

impl Kit {
    pub fn new() -> Kit {
        Kit::with_session(json!({}))
    }

    /// `extra` keys are merged into the saved session (e.g. cached `plans`).
    pub fn with_session(extra: Value) -> Kit {
        let tmp = Tmp::new();
        let claims = json!({"exp": 1999999999, "client_id": "GUSTUDENTAPP", "admno": "A1", "br_id": "11", "email": "user@example.com", "user_type": "S"});
        let tok = format!("e30.{}.sig", b64url(claims.to_string().as_bytes()));
        let mut session = json!({
            "response": {"data": {"token": {"access_token": tok, "refresh_token": "r"}}},
            "profile": {"result": {"division": "Section-A", "firstname": "Alex", "lastname": "Student", "academic_year": "2026-2027", "stu_class": "cls-3", "rollno": "2500001", "semesterNumeric": "3", "email": "user@example.com"}},
            "tt_branchwise": true
        });
        for (k, v) in extra.as_object().into_iter().flatten() {
            session[k] = v.clone();
        }
        crate::http::save_session(&tmp.0.join("icems"), "default", &session).unwrap();
        Kit { tmp }
    }

    /// Context for 2026-12-18 (a Friday).
    pub fn ctx<'a>(&self, net: &'a dyn Net, json: bool) -> Ctx<'a> {
        Ctx {
            net,
            cfg: self.tmp.0.join("icems"),
            account: "default".into(),
            today: NaiveDate::from_ymd_opt(2026, 12, 18).unwrap(),
            json,
        }
    }

    /// The session file as it is on disk now.
    pub fn session(&self) -> Value {
        crate::http::load_session(&self.tmp.0.join("icems"), "default")
    }
}

/// Run a command into a buffer and give back its result and everything it printed.
pub(crate) fn capture(f: impl FnOnce(&mut dyn std::io::Write) -> Res<()>) -> (Res<()>, String) {
    crate::render::set_color(false);
    let mut buf: Vec<u8> = vec![];
    let r = f(&mut buf);
    (r, String::from_utf8_lossy(&buf).into_owned())
}
