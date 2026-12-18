//! Session storage, authentication, and the domain-locked HTTP client for iCloudEMS.

use crate::render::{find, head, pystr, truthy};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const API: &str = "https://api.icloudems.com/";
pub const PROTOCOL: &str = "3.2.8";
const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64)";
const TRANSIENT_HTTP: [u16; 5] = [429, 500, 502, 503, 504];
const TIMEOUT: u64 = 20;
const RETRIES: u32 = 2;
const LOGIN_TIMEOUT: u64 = 30;
const LOGIN_RETRIES: u32 = 1;

/// User-facing error text.
pub type Res<T> = Result<T, String>;

pub struct Req<'a> {
    pub url: &'a str,
    pub payload: &'a Value,
    pub auth: &'a str,
    pub referer: &'a str,
    pub form: bool,
    pub timeout: u64,
    pub retries: u32,
}

/// Everything above the socket: host lock, retries, and body encoding live behind this.
pub trait Net: Sync {
    fn bytes(&self, r: &Req) -> Res<Vec<u8>>;
}

/// One POST, no policy. Returns the status and body for any HTTP status.
pub trait Wire: Sync {
    fn post(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        body: Vec<u8>,
        timeout: u64,
    ) -> Res<(u16, Vec<u8>)>;
}

pub struct Client<W: Wire> {
    pub wire: W,
    pub nap: fn(Duration),
}

pub struct Minreq;

impl Wire for Minreq {
    fn post(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        body: Vec<u8>,
        timeout: u64,
    ) -> Res<(u16, Vec<u8>)> {
        // Redirects are refused: they would carry the bearer token to whatever host the reply names.
        let mut req = minreq::post(url)
            .with_body(body)
            .with_timeout(timeout)
            .with_max_redirects(0);
        for (k, v) in headers {
            req = req.with_header(*k, *v);
        }
        let r = req.send().map_err(|e| e.to_string())?;
        Ok((r.status_code as u16, r.into_bytes()))
    }
}

fn allowed(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    host.len() > ".icloudems.com".len()
        && host.ends_with(".icloudems.com")
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
}

/// Process-random hex without a crate: RandomState is seeded from the OS.
pub fn random_hex(bytes: usize) -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut s = String::new();
    while s.len() < bytes * 2 {
        s += &format!(
            "{:016x}",
            std::collections::hash_map::RandomState::new()
                .build_hasher()
                .finish()
        );
    }
    s.truncate(bytes * 2);
    s
}

fn build_body(payload: &Value, form: bool) -> (Vec<u8>, String) {
    if !form {
        return (payload.to_string().into_bytes(), "application/json".into());
    }
    let boundary = random_hex(16);
    let mut body = String::new();
    for (k, v) in payload.as_object().into_iter().flatten() {
        body += &format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{}\r\n",
            pystr(v)
        );
    }
    body += &format!("--{boundary}--\r\n");
    (
        body.into_bytes(),
        format!("multipart/form-data; boundary={boundary}"),
    )
}

impl<W: Wire> Net for Client<W> {
    fn bytes(&self, r: &Req) -> Res<Vec<u8>> {
        if !allowed(r.url) {
            return Err(format!("refusing to call non-icloudems host: {}", r.url));
        }
        let (body, ctype) = build_body(r.payload, r.form);
        let mut headers = vec![
            ("Content-Type", ctype.as_str()),
            ("Accept", "application/json"),
            ("User-Agent", UA),
            ("Referer", r.referer),
        ];
        if !r.auth.is_empty() {
            headers.push(("Authorization", r.auth));
        }
        let attempts = r.retries + 1;
        let mut last = String::new();
        for attempt in 0..attempts {
            match self.wire.post(r.url, &headers, body.clone(), r.timeout) {
                Ok((code, data)) if (200..300).contains(&code) => return Ok(data),
                Ok((code, data)) => {
                    let e = format!(
                        "HTTP {code} from {}: {}",
                        r.url,
                        String::from_utf8_lossy(&data[..data.len().min(300)])
                    );
                    if !TRANSIENT_HTTP.contains(&code) || attempt + 1 >= attempts {
                        return Err(e);
                    }
                    last = e;
                }
                Err(e) => {
                    last = format!("network error calling {}: {e}", r.url);
                    if attempt + 1 >= attempts {
                        return Err(last);
                    }
                }
            }
            (self.nap)(Duration::from_secs_f64(
                (0.4 * 2f64.powi(attempt as i32)).min(2.0),
            ));
        }
        Err(last)
    }
}

#[allow(clippy::too_many_arguments)]
pub fn call_bytes(
    net: &dyn Net,
    url: &str,
    payload: &Value,
    auth: &str,
    referer: &str,
    form: bool,
    timeout: u64,
    retries: u32,
) -> Res<Vec<u8>> {
    net.bytes(&Req {
        url,
        payload,
        auth,
        referer,
        form,
        timeout,
        retries,
    })
}

#[allow(clippy::too_many_arguments)]
pub fn call(
    net: &dyn Net,
    url: &str,
    payload: &Value,
    auth: &str,
    referer: &str,
    form: bool,
    allow_empty: bool,
    timeout: u64,
    retries: u32,
) -> Res<Value> {
    let text = String::from_utf8_lossy(&call_bytes(
        net, url, payload, auth, referer, form, timeout, retries,
    )?)
    .into_owned();
    if allow_empty && text.trim().is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_str(&text)
        .map_err(|_| format!("non-JSON reply from {url}: {}", head(&text, 200)))
}

// --- config and sessions --------------------------------------------------------

pub fn config_dir() -> Res<PathBuf> {
    let var = |k: &str| {
        std::env::var_os(k)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let base = var("XDG_CONFIG_HOME").or_else(|| {
        var("HOME")
            .or_else(|| var("USERPROFILE"))
            .map(|h| h.join(".config"))
    });
    base.map(|b| b.join("icems"))
        .ok_or_else(|| "cannot find a config directory: set HOME or XDG_CONFIG_HOME".to_string())
}

pub fn account() -> String {
    std::env::var("ICEMS_ACCOUNT")
        .ok()
        .filter(|a| !a.is_empty())
        .unwrap_or_else(|| "default".into())
}

pub fn session_path(cfg: &Path, account: &str) -> Res<PathBuf> {
    if account.is_empty() || account == "default" {
        return Ok(cfg.join("session.json"));
    }
    let safe: String = account
        .chars()
        .filter(|c| c.is_alphanumeric() || "-_.".contains(*c))
        .collect();
    if safe.is_empty() {
        return Err(format!(
            "invalid account name: {}",
            crate::render::repr_s(account)
        ));
    }
    Ok(cfg.join("accounts").join(format!("{safe}.json")))
}

fn app_token_path(cfg: &Path) -> PathBuf {
    cfg.join("app_token")
}

pub fn app_token(cfg: &Path) -> String {
    let env = std::env::var("ICEMS_APP_TOKEN").unwrap_or_default();
    if !env.trim().is_empty() {
        return env.trim().to_string();
    }
    std::fs::read_to_string(app_token_path(cfg))
        .map(|t| t.trim().to_string())
        .unwrap_or_default()
}

pub fn load_session(cfg: &Path, account: &str) -> Value {
    let raw = session_path(cfg, account)
        .ok()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .unwrap_or_default();
    serde_json::from_str(raw.trim())
        .ok()
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

#[cfg(unix)]
fn private(path: &Path, dir: bool) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(
        path,
        std::fs::Permissions::from_mode(if dir { 0o700 } else { 0o600 }),
    )
}

#[cfg(not(unix))]
fn private(_: &Path, _: bool) -> std::io::Result<()> {
    Ok(())
}

/// Write a file that is never readable by anyone else, not even for an instant (like Python's `os.open(.., 0o600)`).
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path)?.write_all(bytes)
}

pub fn save_session(cfg: &Path, account: &str, data: &Value) -> Res<()> {
    let path = session_path(cfg, account)?;
    let write = || -> std::io::Result<()> {
        let dir = path.parent().unwrap_or(cfg);
        std::fs::create_dir_all(dir)?;
        private(cfg, true)?;
        private(dir, true)?;
        write_private(&path, data.to_string().as_bytes())?;
        private(&path, false)
    };
    write().map_err(|e| format!("cannot write {}: {e}", path.display()))
}

pub fn clear_session(cfg: &Path, account: &str) -> Res<bool> {
    let path = session_path(cfg, account)?;
    if !path.exists() {
        return Ok(false);
    }
    std::fs::remove_file(&path).map_err(|e| format!("cannot remove {}: {e}", path.display()))?;
    Ok(true)
}

fn b64url_decode(s: &str) -> Vec<u8> {
    let (mut out, mut acc, mut bits) = (vec![], 0u32, 0);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => continue,
        };
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
}

pub fn decode_claims(tok: &str) -> Res<Value> {
    let part = tok
        .split('.')
        .nth(1)
        .ok_or("invalid JWT token: no payload segment")?;
    serde_json::from_slice::<Value>(&b64url_decode(part))
        .ok()
        .filter(Value::is_object)
        .ok_or_else(|| "invalid JWT token: payload is not a JSON object".to_string())
}

/// RFC 1321. Only used to build the portal's api_key handshake.
pub fn md5_hex(msg: &[u8]) -> String {
    const S: [u32; 16] = [7, 12, 17, 22, 5, 9, 14, 20, 4, 11, 16, 23, 6, 10, 15, 21];
    let k: Vec<u32> = (0..64)
        .map(|i| ((i as f64 + 1.0).sin().abs() * 4294967296.0) as u32)
        .collect();
    let mut m = msg.to_vec();
    m.push(0x80);
    while m.len() % 64 != 56 {
        m.push(0);
    }
    m.extend((msg.len() as u64 * 8).to_le_bytes());
    let mut h: [u32; 4] = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476];
    for chunk in m.chunks(64) {
        let w: Vec<u32> = chunk
            .chunks(4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect();
        let [mut a, mut b, mut c, mut d] = h;
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let t = d;
            d = c;
            c = b;
            b = b.wrapping_add(
                a.wrapping_add(f)
                    .wrapping_add(k[i])
                    .wrapping_add(w[g])
                    .rotate_left(S[(i / 16) * 4 + i % 4]),
            );
            a = t;
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d]) {
            *x = x.wrapping_add(y);
        }
    }
    h.iter()
        .flat_map(|x| x.to_le_bytes())
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub(crate) fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

pub fn login(
    net: &dyn Net,
    cfg: &Path,
    account: &str,
    contact: &str,
    otp: Option<&str>,
) -> Res<String> {
    let app = app_token(cfg);
    if app.is_empty() {
        return Err(format!(
            "missing {} (or ICEMS_APP_TOKEN): login requires the app's client token",
            app_token_path(cfg).display()
        ));
    }
    let mut s = load_session(cfg, account);
    if s.get("deviceid").is_none() {
        s["deviceid"] = random_hex(32).into();
        save_session(cfg, account, &s)?;
    }
    let mut base = json!({"contact": contact, "lastmodifiedby": contact, "deviceid": s["deviceid"], "appversion": PROTOCOL});
    let Some(otp) = otp.filter(|o| !o.is_empty()) else {
        base["method"] = if contact.contains('@') {
            "email"
        } else {
            "phone"
        }
        .into();
        let r = call(
            net,
            &format!("{API}users/login"),
            &base,
            &app,
            "users/login",
            false,
            false,
            LOGIN_TIMEOUT,
            LOGIN_RETRIES,
        )?;
        return Ok(format!(
            "otp sent to {contact}: {}\nrun: icems login {contact} <code>",
            head(&r.to_string(), 200)
        ));
    };
    base["otp"] = otp.trim().into();
    base["username"] = contact.into();
    let r = call(
        net,
        &format!("{API}users/login/validate"),
        &base,
        &app,
        "users/login/validate",
        false,
        false,
        LOGIN_TIMEOUT,
        LOGIN_RETRIES,
    )?;
    if find(&r, &["access_token"]).is_none() {
        return Err(format!("login failed: {}", head(&r.to_string(), 300)));
    }
    if let Some(o) = s.as_object_mut() {
        o.remove("profile");
        o.remove("plans");
    }
    s["response"] = r;
    s["contact"] = contact.into();
    save_session(cfg, account, &s)?;
    Ok("logged in".into())
}

// --- the signed-in context ------------------------------------------------------

pub struct Me<'a> {
    pub net: &'a dyn Net,
    pub cfg: PathBuf,
    pub account: String,
    pub tok: String,
    pub claims: Value,
    pub profile: Value,
    session: Mutex<Value>,
    pub client: String,
    pub base: String,
    pub admno: Value,
    pub br_id: Value,
    pub year: Value,
    pub class_id: Value,
    pub rollno: Value,
    pub email: String,
    pub sem: Value,
}

fn first_truthy(c: [Option<&Value>; 2]) -> Value {
    c.into_iter()
        .flatten()
        .find(|v| truthy(v))
        .cloned()
        .unwrap_or(Value::Null)
}

/// Active token and identity, refreshing the token and profile as needed.
pub fn context<'a>(
    net: &'a dyn Net,
    cfg: &Path,
    account: &str,
    refresh_profile: bool,
) -> Res<Me<'a>> {
    let mut s = load_session(cfg, account);
    if s.get("response").is_none() {
        return Err("not logged in: run `icems login <email|phone>`".into());
    }
    let unreadable =
        || "saved session is unreadable: run `icems login <email|phone>` again".to_string();
    let mut tok = s["response"]["data"]["token"]["access_token"]
        .as_str()
        .ok_or_else(unreadable)?
        .to_string();
    let mut claims = decode_claims(&tok)?;
    if claims["exp"].as_f64().unwrap_or(0.0) <= now() + 30.0 {
        let app = app_token(cfg);
        if app.is_empty() {
            return Err(format!(
                "token expired and missing {} (or ICEMS_APP_TOKEN) for refresh",
                app_token_path(cfg).display()
            ));
        }
        let email = if truthy(&claims["email"]) {
            pystr(&claims["email"])
        } else {
            "user@example.com".into()
        };
        let payload = json!({"refreshtoken": s["response"]["data"]["token"]["refresh_token"], "accesstoken": tok, "lastmodifiedby": email});
        let r = call(
            net,
            &format!("{API}users/login/refresh"),
            &payload,
            &app,
            "users/login/refresh",
            false,
            false,
            TIMEOUT,
            RETRIES,
        )?;
        if find(&r, &["access_token"]).is_none() {
            return Err("session expired: run `icems login` again".into());
        }
        s["response"] = r;
        tok = s["response"]["data"]["token"]["access_token"]
            .as_str()
            .ok_or_else(unreadable)?
            .to_string();
        claims = decode_claims(&tok)?;
        save_session(cfg, account, &s)?;
    }
    if !truthy(&s["profile"]) || refresh_profile {
        let payload = json!({"code": claims["admno"], "type": claims["user_type"]});
        s["profile"] = call(
            net,
            &format!("{API}users/personaldetails"),
            &payload,
            &tok,
            "users/personaldetails",
            false,
            false,
            TIMEOUT,
            RETRIES,
        )?;
        save_session(cfg, account, &s)?;
    }
    let p = s["profile"].clone();
    let client = claims["client_id"]
        .as_str()
        .ok_or("token has no client_id: run `icems login` again")?
        .to_string();
    Ok(Me {
        net,
        cfg: cfg.to_path_buf(),
        account: account.to_string(),
        base: format!("https://{}.icloudems.com/", client.to_lowercase()),
        admno: first_truthy([find(&claims, &["admno"]), find(&p, &["admno"])]),
        br_id: first_truthy([Some(&claims["br_id"]), find(&p, &["br_id"])]),
        year: find(&p, &["academic_year"]).cloned().unwrap_or(Value::Null),
        class_id: find(&p, &["stu_class"]).cloned().unwrap_or(Value::Null),
        rollno: find(&p, &["rollno"]).cloned().unwrap_or(Value::Null),
        email: pystr(&first_truthy([
            Some(&claims["email"]),
            find(&p, &["email"]),
        ]))
        .replace("None", ""),
        sem: find(&p, &["semesterNumeric"])
            .cloned()
            .unwrap_or_else(|| "".into()),
        session: Mutex::new(s),
        profile: p,
        client,
        claims,
        tok,
    })
}

impl Me<'_> {
    pub fn sess(&self) -> MutexGuard<'_, Value> {
        self.session.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn sess_save(&self) -> Res<()> {
        save_session(&self.cfg, &self.account, &self.sess())
    }

    fn call(&self, path: &str, payload: Value, form: bool, allow_empty: bool) -> Res<Value> {
        call(
            self.net,
            &format!("{}{path}", self.base),
            &payload,
            &self.tok,
            path,
            form,
            allow_empty,
            TIMEOUT,
            RETRIES,
        )
    }

    /// JSON body; an empty reply is an error.
    pub fn post(&self, path: &str, payload: Value) -> Res<Value> {
        self.call(path, payload, false, false)
    }

    /// JSON body; an empty reply is Null.
    pub fn post_opt(&self, path: &str, payload: Value) -> Res<Value> {
        self.call(path, payload, false, true)
    }

    /// Multipart body; an empty reply is an error.
    pub fn form(&self, path: &str, payload: Value) -> Res<Value> {
        self.call(path, payload, true, false)
    }

    /// Multipart body; an empty reply is Null.
    pub fn form_opt(&self, path: &str, payload: Value) -> Res<Value> {
        self.call(path, payload, true, true)
    }

    pub fn raw(&self, path: &str, payload: Value, form: bool) -> Res<Vec<u8>> {
        call_bytes(
            self.net,
            &format!("{}{path}", self.base),
            &payload,
            &self.tok,
            path,
            form,
            TIMEOUT,
            RETRIES,
        )
    }

    pub fn text(&self, path: &str, payload: Value, form: bool) -> Res<String> {
        Ok(String::from_utf8_lossy(&self.raw(path, payload, form)?).into_owned())
    }

    /// Call on the shared api.icloudems.com host.
    pub fn api(&self, path: &str, payload: Value) -> Res<Value> {
        call(
            self.net,
            &format!("{API}{path}"),
            &payload,
            &self.tok,
            path,
            false,
            false,
            TIMEOUT,
            RETRIES,
        )
    }

    pub fn api_key(&self) -> Res<(String, String)> {
        let cached = self.sess()["api_key"].clone();
        if truthy(&cached) {
            let cid = self
                .sess()
                .get("api_client")
                .map_or_else(|| self.client.clone(), pystr);
            return Ok((pystr(&cached), cid));
        }
        let mut cands = vec![self.client.clone(), self.client.to_lowercase()];
        if self.client.to_uppercase().starts_with("GU") {
            cands.push("gu".into());
        }
        cands.dedup();
        let url = format!("{}api/main.php", self.base);
        for cid in cands {
            let payload = json!({"api_key": md5_hex(cid.as_bytes()), "action": "get_key", "clientId": cid, "br_id": self.br_id, "user_id": self.admno});
            let r = call(
                self.net, &url, &payload, "", &url, false, false, TIMEOUT, RETRIES,
            )?;
            if let Some(k) = r["key"].as_str().filter(|k| !k.is_empty()) {
                {
                    let mut s = self.sess();
                    s["api_key"] = k.into();
                    s["api_client"] = cid.clone().into();
                }
                self.sess_save()?;
                return Ok((k.to_string(), cid));
            }
        }
        Err("unable to fetch api_key from api/main.php".into())
    }

    pub fn main_post(&self, action: &str, fields: Value) -> Res<Value> {
        let (k, cid) = self.api_key()?;
        let mut payload = json!({"api_key": k, "action": action, "client": cid});
        for (key, v) in fields.as_object().into_iter().flatten() {
            payload[key] = v.clone();
        }
        call(
            self.net,
            &format!("{}api/main.php", self.base),
            &payload,
            "",
            &format!("{cid}.icloudems.com"),
            false,
            false,
            TIMEOUT,
            RETRIES,
        )
    }

    pub fn field(&self, k: &str) -> &Value {
        match k {
            "admno" => &self.admno,
            "br_id" => &self.br_id,
            "year" => &self.year,
            "class_id" => &self.class_id,
            "rollno" => &self.rollno,
            _ => &Value::Null,
        }
    }

    pub fn need(&self, keys: &[&str]) -> Res<()> {
        let miss: Vec<String> = keys
            .iter()
            .filter(|k| !truthy(self.field(k)))
            .map(|k| format!("'{k}'"))
            .collect();
        if miss.is_empty() {
            return Ok(());
        }
        Err(format!(
            "missing [{}] in profile; run `icems profile` or `icems login`",
            miss.join(", ")
        ))
    }
}

#[cfg(test)]
pub mod fake {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    /// Net whose replies come from a closure of (url, payload).
    pub struct Fake<F>(pub F);

    impl<F: Fn(&str, &Value) -> Res<Vec<u8>> + Sync> Net for Fake<F> {
        fn bytes(&self, r: &Req) -> Res<Vec<u8>> {
            (self.0)(r.url, r.payload)
        }
    }

    pub fn j(v: Value) -> Res<Vec<u8>> {
        Ok(v.to_string().into_bytes())
    }

    /// Scratch directory removed on drop.
    pub struct Tmp(pub PathBuf);

    impl Tmp {
        pub fn new() -> Tmp {
            static N: AtomicU64 = AtomicU64::new(0);
            let p = std::env::temp_dir().join(format!(
                "icems-test-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&p).unwrap();
            Tmp(p)
        }
    }

    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::*;
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn fake_jwt(payload: Value) -> String {
        format!("e30.{}.sig", b64url_encode(payload.to_string().as_bytes()))
    }

    fn b64url_encode(b: &[u8]) -> String {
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

    struct Script {
        calls: AtomicUsize,
        replies: Vec<Result<(u16, Vec<u8>), String>>,
    }

    impl Wire for Script {
        fn post(&self, _: &str, _: &[(&str, &str)], _: Vec<u8>, _: u64) -> Res<(u16, Vec<u8>)> {
            self.replies[self.calls.fetch_add(1, Ordering::Relaxed)].clone()
        }
    }

    fn client(replies: Vec<Result<(u16, Vec<u8>), String>>) -> Client<Script> {
        Client {
            wire: Script {
                calls: AtomicUsize::new(0),
                replies,
            },
            nap: |_| {},
        }
    }

    fn get(c: &Client<Script>, url: &str) -> Res<Value> {
        call(c, url, &json!({"x": 1}), "", "", false, false, 30, 2)
    }

    #[test]
    fn refuses_non_icloudems_host() {
        let c = client(vec![]);
        for url in [
            "https://evil.example.com/api",
            "http://api.icloudems.com/",
            "https://icloudems.com/",
            "https://a.icloudems.com@evil.com/",
            "https://x.icloudems.com.evil.com/",
        ] {
            assert!(
                get(&c, url).unwrap_err().contains("refusing to call"),
                "{url}"
            );
        }
        assert_eq!(c.wire.calls.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn retries_on_504_then_succeeds() {
        let c = client(vec![
            Ok((504, b"timeout".to_vec())),
            Ok((200, br#"{"ok": true}"#.to_vec())),
        ]);
        assert_eq!(
            get(&c, "https://api.icloudems.com/test").unwrap(),
            json!({"ok": true})
        );
        assert_eq!(c.wire.calls.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn does_not_retry_on_401() {
        let c = client(vec![Ok((401, b"bad token".to_vec()))]);
        let e = get(&c, "https://api.icloudems.com/test").unwrap_err();
        assert!(e.contains("HTTP 401") && e.contains("bad token"), "{e}");
        assert_eq!(c.wire.calls.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn gives_up_after_retries_and_reports_network_errors() {
        let c = client(vec![
            Err("dns".into()),
            Err("dns".into()),
            Err("reset".into()),
        ]);
        let e = get(&c, "https://api.icloudems.com/test").unwrap_err();
        assert!(e.contains("network error") && e.contains("reset"), "{e}");
        assert_eq!(c.wire.calls.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn redirects_and_non_json_are_errors() {
        let c = client(vec![Ok((302, vec![]))]);
        assert!(get(&c, "https://api.icloudems.com/a")
            .unwrap_err()
            .contains("HTTP 302"));
        let c = client(vec![Ok((200, b"<html>".to_vec()))]);
        assert!(get(&c, "https://api.icloudems.com/a")
            .unwrap_err()
            .contains("non-JSON reply"));
        let c = client(vec![Ok((200, b"  ".to_vec()))]);
        assert_eq!(
            call(
                &c,
                "https://api.icloudems.com/a",
                &json!({}),
                "",
                "",
                false,
                true,
                30,
                0
            )
            .unwrap(),
            Value::Null
        );
    }

    #[test]
    fn multipart_body_has_every_field() {
        let (body, ctype) = build_body(&json!({"a": "1", "b": 2, "c": null}), true);
        let b = ctype.rsplit('=').next().unwrap();
        let body = String::from_utf8(body).unwrap();
        assert!(
            body.contains("name=\"a\"\r\n\r\n1\r\n")
                && body.contains("name=\"b\"\r\n\r\n2\r\n")
                && body.contains("name=\"c\"\r\n\r\nNone\r\n")
        );
        assert!(body.starts_with(&format!("--{b}\r\n")) && body.ends_with(&format!("--{b}--\r\n")));
    }

    #[test]
    fn session_storage_and_accounts() {
        let t = Tmp::new();
        let cfg = t.0.join("icems");
        assert_eq!(
            session_path(&cfg, "default").unwrap(),
            cfg.join("session.json")
        );
        assert_eq!(
            session_path(&cfg, "work").unwrap(),
            cfg.join("accounts").join("work.json")
        );
        assert_eq!(
            session_path(&cfg, "w/../x").unwrap(),
            cfg.join("accounts").join("w..x.json")
        );
        assert!(session_path(&cfg, "///").is_err());

        save_session(&cfg, "work", &json!({"contact": "123"})).unwrap();
        assert_eq!(load_session(&cfg, "work"), json!({"contact": "123"}));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: PathBuf| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(session_path(&cfg, "work").unwrap()), 0o600);
            assert_eq!(mode(cfg.clone()), 0o700);
            // an existing loose file is tightened on the next save
            std::fs::set_permissions(
                session_path(&cfg, "work").unwrap(),
                std::fs::Permissions::from_mode(0o644),
            )
            .unwrap();
            save_session(&cfg, "work", &json!({})).unwrap();
            assert_eq!(mode(session_path(&cfg, "work").unwrap()), 0o600);
        }
        assert!(clear_session(&cfg, "work").unwrap());
        assert!(!clear_session(&cfg, "work").unwrap());
        assert_eq!(load_session(&cfg, "work"), json!({}));
    }

    #[test]
    fn decode_claims_reads_payload() {
        let c = decode_claims(&fake_jwt(
            json!({"client_id": "GUSTUDENTAPP", "admno": "123", "exp": 9999999999u64}),
        ))
        .unwrap();
        assert_eq!(c["client_id"], "GUSTUDENTAPP");
        assert_eq!(c["admno"], "123");
        assert!(decode_claims("nodots").is_err());
        assert!(decode_claims("a.!!.c").is_err());
    }

    #[test]
    fn md5_matches_rfc_1321() {
        assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            md5_hex(
                b"12345678901234567890123456789012345678901234567890123456789012345678901234567890"
            ),
            "57edf4a22be3c955ac49da2e2107b67a"
        );
    }

    fn me_with<'a>(net: &'a dyn Net, cfg: &Path, client: &str) -> Me<'a> {
        let tok = fake_jwt(
            json!({"client_id": client, "admno": "A1", "br_id": "11", "exp": 9999999999u64}),
        );
        save_session(cfg, "default", &json!({"response": {"data": {"token": {"access_token": tok, "refresh_token": "r"}}}, "profile": {"result": {"academic_year": "2026-2027", "stu_class": "1"}}})).unwrap();
        context(net, cfg, "default", false).unwrap()
    }

    #[test]
    fn api_key_falls_back_to_gu_alias() {
        let t = Tmp::new();
        let seen = Mutex::new(vec![]);
        let net = Fake(|_: &str, p: &Value| {
            seen.lock()
                .unwrap()
                .push(p["clientId"].as_str().unwrap().to_string());
            assert_eq!(
                p["api_key"],
                md5_hex(p["clientId"].as_str().unwrap().as_bytes())
            );
            j(if p["clientId"] == "gu" {
                json!({"key": "secret-key"})
            } else {
                json!({"key": null})
            })
        });
        let me = me_with(&net, &t.0, "GUSTUDENTAPP");
        assert_eq!(
            me.api_key().unwrap(),
            ("secret-key".to_string(), "gu".to_string())
        );
        assert_eq!(
            *seen.lock().unwrap(),
            ["GUSTUDENTAPP", "gustudentapp", "gu"]
        );
        // cached in the session file: no further calls
        assert_eq!(me.api_key().unwrap().1, "gu");
        assert_eq!(seen.lock().unwrap().len(), 3);
        assert_eq!(load_session(&t.0, "default")["api_key"], "secret-key");
    }

    #[test]
    fn login_resets_plans_and_never_stores_stale_profile() {
        let t = Tmp::new();
        std::fs::write(t.0.join("app_token"), "app-tok\n").unwrap();
        save_session(
            &t.0,
            "default",
            &json!({"plans": {"v2:2025": {"at": 1, "todo": [1]}}, "profile": {"x": 1}}),
        )
        .unwrap();
        let net = Fake(|url: &str, _: &Value| {
            if url.ends_with("users/login") {
                j(json!({"status": "sent"}))
            } else if url.ends_with("users/login/validate") {
                j(json!({"data": {"token": {"access_token": "a.b.c", "refresh_token": "r"}}}))
            } else {
                panic!("unexpected call: {url}")
            }
        });
        let msg = login(&net, &t.0, "default", "user@example.com", None).unwrap();
        assert!(
            !msg.contains("--otp") && msg.contains("icems login user@example.com <code>"),
            "{msg}"
        );
        assert_eq!(
            login(&net, &t.0, "default", "user@example.com", Some("123456")).unwrap(),
            "logged in"
        );
        let s = load_session(&t.0, "default");
        assert!(s.get("plans").is_none() && s.get("profile").is_none());
        assert_eq!(s["deviceid"].as_str().unwrap().len(), 64);
    }

    #[test]
    fn context_reads_the_named_account_and_requires_login() {
        let t = Tmp::new();
        let net = Fake(|_: &str, _: &Value| -> Res<Vec<u8>> { panic!("no network expected") });
        assert!(context(&net, &t.0, "alt", false)
            .err()
            .unwrap()
            .contains("not logged in"));
        let tok = fake_jwt(
            json!({"client_id": "GUSTUDENTAPP", "admno": "A9", "br_id": "11", "exp": 9999999999u64}),
        );
        save_session(&t.0, "alt", &json!({"response": {"data": {"token": {"access_token": tok, "refresh_token": "r"}}}, "profile": {"result": {"academic_year": "2026-2027", "stu_class": "1"}}})).unwrap();
        let me = context(&net, &t.0, "alt", false).unwrap();
        assert_eq!(
            (me.account.as_str(), me.admno.as_str(), me.base.as_str()),
            ("alt", Some("A9"), "https://gustudentapp.icloudems.com/")
        );
        assert_eq!(
            (me.year.as_str(), me.class_id.as_str()),
            (Some("2026-2027"), Some("1"))
        );
        assert!(me
            .need(&["admno", "rollno"])
            .unwrap_err()
            .contains("['rollno']"));
    }

    #[test]
    fn context_refreshes_an_expired_token() {
        let t = Tmp::new();
        std::fs::write(t.0.join("app_token"), "app-tok").unwrap();
        let old = fake_jwt(json!({"client_id": "C", "admno": "A1", "exp": 1}));
        let new = fake_jwt(json!({"client_id": "C", "admno": "A1", "exp": 9999999999u64}));
        save_session(&t.0, "default", &json!({"response": {"data": {"token": {"access_token": old, "refresh_token": "r0"}}}, "profile": {"result": {}}})).unwrap();
        let net = Fake(|url: &str, p: &Value| {
            assert!(url.ends_with("users/login/refresh"), "{url}");
            assert_eq!(p["refreshtoken"], "r0");
            j(json!({"data": {"token": {"access_token": new.clone(), "refresh_token": "r1"}}}))
        });
        let me = context(&net, &t.0, "default", false).unwrap();
        assert_eq!(me.tok, new);
        assert_eq!(
            load_session(&t.0, "default")["response"]["data"]["token"]["refresh_token"],
            "r1"
        );
    }
}
