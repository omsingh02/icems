"""Session storage, authentication, and domain-locked HTTP client for iCloudEMS."""

from __future__ import annotations

import base64
import hashlib
import http.client
import json
import os
import secrets
import time
import urllib.error
import urllib.request
from pathlib import Path
from typing import Any
from urllib.parse import urlparse

from . import PROTOCOL_VERSION

API = "https://api.icloudems.com/"
UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64)"
TRANSIENT_HTTP = frozenset({429, 500, 502, 503, 504})


class Err(Exception):
    """User-facing CLI or protocol error."""


def config_dir() -> Path:
    base = os.environ.get("XDG_CONFIG_HOME") or os.path.expanduser("~/.config")
    return Path(base) / "icems"


def session_path(account: str = "default") -> Path:
    cfg = config_dir()
    if not account or account == "default":
        return cfg / "session.json"
    safe = "".join(c for c in account if c.isalnum() or c in "-_.")
    if not safe:
        raise Err(f"invalid account name: {account!r}")
    return cfg / "accounts" / f"{safe}.json"


def app_token_path() -> Path:
    return config_dir() / "app_token"


def read_text(path: Path) -> str:
    try:
        return path.read_text().strip()
    except FileNotFoundError:
        return ""


def get_app_token() -> str:
    return os.environ.get("ICEMS_APP_TOKEN", "").strip() or read_text(app_token_path())


def load_session(account: str = "default") -> dict[str, Any]:
    raw = read_text(session_path(account))
    if not raw:
        return {}
    try:
        data = json.loads(raw)
        return data if isinstance(data, dict) else {}
    except ValueError:
        return {}


def save_session(data: dict[str, Any], account: str = "default") -> None:
    path = session_path(account)
    path.parent.mkdir(parents=True, exist_ok=True)
    os.chmod(config_dir(), 0o700)
    if path.parent != config_dir():
        os.chmod(path.parent, 0o700)
    fd = os.open(str(path), os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, "w") as f:
        json.dump(data, f)


def clear_session(account: str = "default") -> bool:
    path = session_path(account)
    if path.exists():
        path.unlink()
        return True
    return False


def decode_claims(tok: str) -> dict[str, Any]:
    try:
        part = tok.split(".")[1]
        return json.loads(base64.urlsafe_b64decode(part + "=" * (-len(part) % 4)))
    except (IndexError, ValueError, TypeError) as e:
        raise Err(f"invalid JWT token: {e}") from e


def find(obj: Any, *keys: str) -> Any:
    """Return the first non-empty value for any of `keys` in nested dicts/lists."""
    if isinstance(obj, dict):
        for k in keys:
            if obj.get(k) not in (None, ""):
                return obj[k]
        obj = list(obj.values())
    if isinstance(obj, list):
        for v in obj:
            if (r := find(v, *keys)) is not None:
                return r
    return None


def _build_body(payload: dict[str, Any], form: bool) -> tuple[bytes, str]:
    if not form:
        return json.dumps(payload).encode(), "application/json"
    boundary = secrets.token_hex(16)
    parts = [
        f'--{boundary}\r\nContent-Disposition: form-data; name="{k}"\r\n\r\n{v}\r\n'
        for k, v in payload.items()
    ]
    return ("".join(parts) + f"--{boundary}--\r\n").encode(), f"multipart/form-data; boundary={boundary}"


def call_bytes(
    url: str,
    payload: dict[str, Any],
    auth: str = "",
    referer: str = "",
    form: bool = False,
    timeout: int = 30,
    retries: int = 2,
) -> bytes:
    host = urlparse(url).hostname or ""
    if not host.endswith(".icloudems.com"):
        raise Err(f"refusing to call non-icloudems host: {url}")

    body, ctype = _build_body(payload, form)
    headers = {"Content-Type": ctype, "Accept": "application/json", "User-Agent": UA, "Referer": referer}
    if auth:
        headers["Authorization"] = auth

    last_err: Exception | None = None
    attempts = max(1, retries + 1)
    for attempt in range(attempts):
        req = urllib.request.Request(url, body, headers)
        try:
            with urllib.request.urlopen(req, timeout=timeout) as r:
                return r.read()
        except urllib.error.HTTPError as e:
            raw = e.read()[:300].decode(errors="replace")
            if e.code in TRANSIENT_HTTP and attempt + 1 < attempts:
                last_err = Err(f"HTTP {e.code} from {url}: {raw}")
            else:
                raise Err(f"HTTP {e.code} from {url}: {raw}")
        except (urllib.error.URLError, TimeoutError, OSError, http.client.HTTPException) as e:
            last_err = Err(f"network error calling {url}: {e}")
            if attempt + 1 >= attempts:
                raise last_err
        time.sleep(min(2.0, 0.4 * (2 ** attempt)))
    raise last_err or Err(f"request failed: {url}")


def call_raw(
    url: str,
    payload: dict[str, Any],
    auth: str = "",
    referer: str = "",
    form: bool = False,
    timeout: int = 30,
    retries: int = 2,
) -> str:
    return call_bytes(url, payload, auth, referer, form, timeout, retries).decode(errors="replace")


def call(
    url: str,
    payload: dict[str, Any],
    auth: str = "",
    referer: str = "",
    form: bool = False,
    allow_empty: bool = False,
    timeout: int = 30,
    retries: int = 2,
) -> Any:
    text = call_raw(url, payload, auth, referer, form, timeout, retries)
    if allow_empty and not text.strip():
        return None
    try:
        return json.loads(text)
    except ValueError:
        raise Err(f"non-JSON reply from {url}: {text[:200]}")


def login(contact: str, otp: str | None, account: str = "default", timeout: int = 30, retries: int = 1) -> str:
    app_tok = get_app_token()
    if not app_tok:
        raise Err(f"missing {app_token_path()} (or ICEMS_APP_TOKEN): login requires the app's client token")
    s = load_session(account)
    if "deviceid" not in s:
        s["deviceid"] = hashlib.sha256(secrets.token_bytes(32)).hexdigest()
        save_session(s, account)
    base = {"contact": contact, "lastmodifiedby": contact, "deviceid": s["deviceid"], "appversion": PROTOCOL_VERSION}
    if not otp:
        r = call(
            API + "users/login",
            {"method": "email" if "@" in contact else "phone", **base},
            app_tok,
            "users/login",
            timeout=timeout,
            retries=retries,
        )
        return f"otp sent to {contact}: {json.dumps(r)[:200]}\nrun: icems login {contact} <code>"
    r = call(
        API + "users/login/validate",
        {"otp": otp.strip(), "username": contact, **base},
        app_tok,
        "users/login/validate",
        timeout=timeout,
        retries=retries,
    )
    if not find(r, "access_token"):
        raise Err("login failed: " + json.dumps(r)[:300])
    save_session({**s, "response": r, "contact": contact, "profile": None, "plans": None}, account)
    return "logged in"


def context(a: Any, refresh_profile: bool = False) -> dict[str, Any]:
    """Return active token and identity context, refreshing token/profile as needed."""
    account = getattr(a, "account", None) or os.environ.get("ICEMS_ACCOUNT") or "default"
    timeout = getattr(a, "timeout", 20)
    retries = getattr(a, "retries", 2)
    s = load_session(account)
    if "response" not in s:
        raise Err("not logged in: run `icems login <email|phone>`")
    t = s["response"]["data"]["token"]
    c = decode_claims(t["access_token"])
    if c.get("exp", 0) <= time.time() + 30:
        app_tok = get_app_token()
        if not app_tok:
            raise Err(f"token expired and missing {app_token_path()} (or ICEMS_APP_TOKEN) for refresh")
        r = call(
            API + "users/login/refresh",
            {
                "refreshtoken": t["refresh_token"],
                "accesstoken": t["access_token"],
                "lastmodifiedby": c.get("email") or "user@example.com",
            },
            app_tok,
            "users/login/refresh",
            timeout=timeout,
            retries=retries,
        )
        if not find(r, "access_token"):
            raise Err("session expired: run `icems login` again")
        s["response"] = r
        t = r["data"]["token"]
        c = decode_claims(t["access_token"])
        save_session(s, account)
    tok = t["access_token"]
    if not s.get("profile") or refresh_profile or getattr(a, "refresh", False):
        s["profile"] = call(
            API + "users/personaldetails",
            {"code": c.get("admno"), "type": c.get("user_type")},
            tok,
            "users/personaldetails",
            timeout=timeout,
            retries=retries,
        )
        save_session(s, account)
    p = s["profile"]
    return {
        "account": account,
        "timeout": timeout,
        "retries": retries,
        "client_alias": getattr(a, "client_alias", None),
        "tok": tok,
        "claims": c,
        "profile": p,
        "session": s,
        "client": c["client_id"],
        "base": f"https://{c['client_id'].lower()}.icloudems.com/",
        "admno": find(c, "admno") or find(p, "admno"),
        "br_id": c.get("br_id") or find(p, "br_id"),
        "year": getattr(a, "year", None) or find(p, "academic_year"),
        "class_id": getattr(a, "class_id", None) or find(p, "stu_class"),
        "rollno": find(p, "rollno"),
        "email": c.get("email") or find(p, "email") or "",
        "sem": find(p, "semesterNumeric") or "",
    }


def post(me: dict[str, Any], path: str, payload: dict[str, Any], form: bool = False, allow_empty: bool = False) -> Any:
    return call(
        me["base"] + path,
        payload,
        me["tok"],
        path,
        form=form,
        allow_empty=allow_empty,
        timeout=me["timeout"],
        retries=me["retries"],
    )


def api_post(me: dict[str, Any], path: str, payload: dict[str, Any]) -> Any:
    return call(API + path, payload, me["tok"], path, timeout=me["timeout"], retries=me["retries"])


def api_key(me: dict[str, Any], refresh: bool = False) -> tuple[str, str]:
    s = me["session"]
    if not s.get("api_key") or refresh:
        cands = []
        if me.get("client_alias"):
            cands.append(me["client_alias"])
        cands.extend([me["client"], me["client"].lower()])
        if me["client"].upper().startswith("GU"):
            cands.append("gu")
        for cid in dict.fromkeys(cands):
            r = call(
                me["base"] + "api/main.php",
                {
                    "api_key": hashlib.md5(cid.encode()).hexdigest(),
                    "action": "get_key",
                    "clientId": cid,
                    "br_id": me["br_id"],
                    "user_id": me["admno"],
                },
                referer=me["base"] + "api/main.php",
                timeout=me["timeout"],
                retries=me["retries"],
            )
            if isinstance(r, dict) and isinstance(r.get("key"), str) and r["key"]:
                s["api_key"], s["api_client"] = r["key"], cid
                save_session(s, me["account"])
                break
        else:
            raise Err("unable to fetch api_key from api/main.php")
    return s["api_key"], s.get("api_client", me["client"])


def main_post(me: dict[str, Any], action: str, **fields: Any) -> Any:
    k, cid = api_key(me)
    return call(
        me["base"] + "api/main.php",
        {"api_key": k, "action": action, "client": cid, **fields},
        referer=f"{cid}.icloudems.com",
        timeout=me["timeout"],
        retries=me["retries"],
    )


def need(me: dict[str, Any], *keys: str) -> None:
    if miss := [k for k in keys if not me.get(k)]:
        raise Err(f"missing {miss} in profile; run `icems profile` or `icems login`")
