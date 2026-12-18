import base64
import io
import json
import urllib.error

import pytest

from icems import http


def _fake_jwt(payload: dict) -> str:
    hdr = base64.urlsafe_b64encode(b'{"alg":"HS256"}').rstrip(b"=").decode()
    body = base64.urlsafe_b64encode(json.dumps(payload).encode()).rstrip(b"=").decode()
    return f"{hdr}.{body}.sig"


def test_refuses_non_icloudems_host():
    with pytest.raises(http.Err, match="refusing to call"):
        http.call("https://evil.example.com/api", {"a": 1})


def test_retries_on_504_then_succeeds(monkeypatch):
    calls = {"n": 0}

    class _Resp:
        def __init__(self, data: bytes):
            self._data = data

        def read(self) -> bytes:
            return self._data

        def __enter__(self):
            return self

        def __exit__(self, *args):
            return False

    def fake_urlopen(req, timeout=30):
        calls["n"] += 1
        if calls["n"] == 1:
            raise urllib.error.HTTPError(req.full_url, 504, "Gateway Timeout", {}, io.BytesIO(b"timeout"))
        return _Resp(b'{"ok": true}')

    monkeypatch.setattr(http.urllib.request, "urlopen", fake_urlopen)
    monkeypatch.setattr(http.time, "sleep", lambda _: None)
    res = http.call("https://api.icloudems.com/test", {"x": 1}, retries=2)
    assert res == {"ok": True}
    assert calls["n"] == 2


def test_does_not_retry_on_401(monkeypatch):
    calls = {"n": 0}

    def fake_urlopen(req, timeout=30):
        calls["n"] += 1
        raise urllib.error.HTTPError(req.full_url, 401, "Unauthorized", {}, io.BytesIO(b"bad token"))

    monkeypatch.setattr(http.urllib.request, "urlopen", fake_urlopen)
    with pytest.raises(http.Err, match="HTTP 401"):
        http.call("https://api.icloudems.com/test", {"x": 1}, retries=2)
    assert calls["n"] == 1


def test_session_storage_and_accounts(tmp_path, monkeypatch):
    monkeypatch.setenv("XDG_CONFIG_HOME", str(tmp_path))
    assert http.session_path("default") == tmp_path / "icems" / "session.json"
    assert http.session_path("work") == tmp_path / "icems" / "accounts" / "work.json"

    http.save_session({"contact": "123"}, account="work")
    assert http.load_session("work") == {"contact": "123"}
    assert (http.session_path("work").stat().st_mode & 0o777) == 0o600
    assert http.clear_session("work") is True
    assert http.clear_session("work") is False


def test_decode_claims():
    tok = _fake_jwt({"client_id": "GUSTUDENTAPP", "admno": "123", "exp": 9999999999})
    c = http.decode_claims(tok)
    assert c["client_id"] == "GUSTUDENTAPP"
    assert c["admno"] == "123"


def test_api_key_falls_back_to_gu_alias(monkeypatch, tmp_path):
    monkeypatch.setenv("XDG_CONFIG_HOME", str(tmp_path))
    seen = []

    def fake_call(url, payload, **kwargs):
        seen.append(payload["clientId"])
        if payload["clientId"] == "gu":
            return {"key": "secret-key"}
        return {"key": None}

    monkeypatch.setattr(http, "call", fake_call)
    me = {
        "account": "default",
        "timeout": 10,
        "retries": 0,
        "client_alias": None,
        "client": "GUSTUDENTAPP",
        "base": "https://gustudentapp.icloudems.com/",
        "br_id": "11",
        "admno": "A1",
        "session": {},
    }
    key, cid = http.api_key(me)
    assert key == "secret-key"
    assert cid == "gu"
    assert seen == ["GUSTUDENTAPP", "gustudentapp", "gu"]


def test_login_resets_plans_and_omits_stale_otp_flag(tmp_path, monkeypatch):
    monkeypatch.setenv("XDG_CONFIG_HOME", str(tmp_path))
    monkeypatch.setenv("ICEMS_APP_TOKEN", "app-tok")
    http.save_session({"plans": {"v2:2025": {"at": 1, "todo": [1]}}}, account="default")

    def fake_call(url, payload, *args, **kwargs):
        if url.endswith("users/login"):
            return {"status": "sent"}
        if url.endswith("users/login/validate"):
            return {"data": {"token": {"access_token": "a.b.c", "refresh_token": "r"}}}
        raise AssertionError(f"unexpected call: {url}")

    monkeypatch.setattr(http, "call", fake_call)
    msg = http.login("user@example.com", None)
    assert "--otp" not in msg
    assert "icems login user@example.com <code>" in msg

    assert http.login("user@example.com", "123456") == "logged in"
    assert http.load_session("default")["plans"] is None


def test_context_respects_icems_account_env(tmp_path, monkeypatch):
    monkeypatch.setenv("XDG_CONFIG_HOME", str(tmp_path))
    monkeypatch.setenv("ICEMS_ACCOUNT", "alt")
    tok = _fake_jwt({"client_id": "GUSTUDENTAPP", "admno": "A9", "br_id": "11", "exp": 9999999999})
    http.save_session({"response": {"data": {"token": {"access_token": tok, "refresh_token": "r"}}}, "profile": {"result": {"academic_year": "2026-2027", "stu_class": "1"}}}, account="alt")
    me = http.context(object())
    assert me["account"] == "alt"
    assert me["admno"] == "A9"
