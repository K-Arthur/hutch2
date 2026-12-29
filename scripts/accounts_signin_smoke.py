#!/usr/bin/env python3
"""Real-binary verification for the accounts service secure sign-in system.

Spawns the actual built `hutch-accounts` binary over loopback HTTP against a
fresh temporary data file, a temporary clock file and a real local mail
transport (`tee -a`) that appends RFC 5322 messages to a file. No fixtures,
mocked stores or simulated providers are used: passwords are Argon2id hashed by
the service, sessions are real cookies, MFA codes are computed with RFC 6238
and tokens are read from the delivered mail.

External SMTP delivery, Stripe, OAuth/OIDC and WebAuthn are not configured here
and are reported as BLOCKED. Exit status is non-zero on any failed check.
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import hmac
import http.client
import json
import re
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PASSWORD = "correct-horse-battery-42"
NEW_PASSWORD = "a-brand-new-long-password-9"
EMAIL = "smoke@example.net"
START_CLOCK = 1_800_000_000
RESULTS: list[tuple[str, bool, str]] = []


def check(name: str, passed: bool, detail: str = "") -> None:
    RESULTS.append((name, bool(passed), detail))
    print(f"{'PASS' if passed else 'FAIL'} {name}: {detail[:160]}")


def parse_cookies(headers: list[tuple[str, str]], jar: dict[str, str]) -> None:
    for name, value in headers:
        if name.lower() != "set-cookie":
            continue
        pair = value.split(";", 1)[0]
        cookie_name, _, cookie_value = pair.partition("=")
        cookie_name = cookie_name.strip()
        if not cookie_value or "Max-Age=0" in value:
            jar.pop(cookie_name, None)
        else:
            jar[cookie_name] = cookie_value


class Client:
    def __init__(self, port: int) -> None:
        self.port = port
        self.jar: dict[str, str] = {}

    def request(
        self,
        method: str,
        path: str,
        headers: dict[str, str] | None = None,
        body: bytes | str = b"",
        cookie: bool = True,
    ) -> tuple[int, dict[str, str], str]:
        payload = body.encode() if isinstance(body, str) else body
        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=20)
        send_headers = dict(headers or {})
        if cookie and self.jar:
            send_headers["Cookie"] = "; ".join(f"{k}={v}" for k, v in self.jar.items())
        conn.request(method, path, body=payload, headers=send_headers)
        response = conn.getresponse()
        raw = response.read().decode("utf-8", "replace")
        header_list = response.getheaders()
        if cookie:
            parse_cookies(header_list, self.jar)
        lower = {name.lower(): value for name, value in header_list}
        status = response.status
        conn.close()
        return status, lower, raw

    def json(
        self,
        method: str,
        path: str,
        payload: dict | None = None,
        headers: dict[str, str] | None = None,
    ) -> tuple[int, dict, str]:
        send_headers = {"Content-Type": "application/json"}
        send_headers.update(headers or {})
        body = json.dumps(payload) if payload is not None else ""
        status, _, raw = self.request(method, path, send_headers, body)
        try:
            value = json.loads(raw)
        except json.JSONDecodeError:
            value = {"raw": raw}
        return status, value, raw

    def csrf_headers(self, csrf: str) -> dict[str, str]:
        return {"X-CSRF-Token": csrf}


def totp(secret: str, clock: int) -> str:
    padding = "=" * ((8 - len(secret) % 8) % 8)
    key = base64.b32decode(secret.upper() + padding)
    digest = hmac.new(key, struct.pack(">Q", clock // 30), hashlib.sha1).digest()
    offset = digest[-1] & 0x0F
    binary = struct.unpack(">I", digest[offset : offset + 4])[0] & 0x7FFFFFFF
    return f"{binary % 1_000_000:06d}"


def mail_tokens(path: Path, marker: str) -> list[str]:
    if not path.exists():
        return []
    text = path.read_text(encoding="utf-8")
    return re.findall(re.escape(marker) + r"token=([A-Za-z0-9_-]+)", text)


def write_clock(path: Path, value: int) -> int:
    path.write_text(str(value), encoding="utf-8")
    return value


def advance_clock(path: Path, seconds: int) -> int:
    return write_clock(path, int(path.read_text(encoding="utf-8").strip()) + seconds)


def start_service(binary: Path, work: Path, mail_file: Path) -> tuple[subprocess.Popen[str], int]:
    clock_file = work / "clock"
    write_clock(clock_file, START_CLOCK)
    config = {
        "listen": "127.0.0.1:0",
        "data_file": str(work / "accounts.json"),
        "clock_file": str(clock_file),
        "require_email_verification": True,
        "mail_command": ["tee", "-a", str(mail_file)],
    }
    config_file = work / "config.json"
    config_file.write_text(json.dumps(config), encoding="utf-8")
    process = subprocess.Popen(
        [str(binary), "serve", "--config", str(config_file)],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    assert process.stdout is not None
    line = process.stdout.readline()
    try:
        port = int(json.loads(line)["port"])
    except (json.JSONDecodeError, KeyError, ValueError) as error:
        process.kill()
        raise RuntimeError(f"service did not report a port: {line!r} {error}") from error
    return process, port


def stop(process: subprocess.Popen[str]) -> None:
    process.terminate()
    try:
        process.wait(timeout=5)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait(timeout=5)


def sign_in(client: Client, password: str = PASSWORD) -> tuple[int, dict]:
    status, value, _ = client.json(
        "POST", "/v1/auth/signin", {"email": EMAIL, "password": password, "label": "smoke"}
    )
    return status, value


def check_headers(client: Client) -> None:
    status, headers, body = client.request("GET", "/signin", cookie=False)
    check("web.signin_page", status == 200 and "Sign in" in body, f"status={status}")
    csp = headers.get("content-security-policy", "")
    check(
        "headers.csp_and_nosniff",
        headers.get("x-content-type-options") == "nosniff"
        and "default-src 'none'" in csp
        and headers.get("referrer-policy") == "no-referrer",
        csp[:80],
    )
    status, headers, _ = client.request("OPTIONS", "/v1/auth/signin", cookie=False)
    check(
        "headers.no_cors_preflight",
        status == 405 and "access-control-allow-origin" not in headers,
        f"status={status}",
    )


def check_registration(client: Client, mail_file: Path, data_file: Path) -> None:
    status, _, _ = client.json(
        "POST", "/v1/auth/signup", {"email": EMAIL, "password": PASSWORD}
    )
    check(
        "signup.generic_accepted",
        status == 202 and "hutch_session" not in client.jar,
        f"status={status}",
    )
    text = mail_file.read_text(encoding="utf-8")
    token = (mail_tokens(mail_file, "/verify?") or [""])[-1]
    check("signup.mail_contains_verify_link", bool(token) and PASSWORD not in text, "")
    status, _ = sign_in(client)
    check("signin.blocked_before_verification", status == 403, f"status={status}")
    status, _, _ = client.request("GET", f"/verify?token={token}", cookie=False)
    replay, _, _ = client.request("GET", f"/verify?token={token}", cookie=False)
    check(
        "verify.single_use",
        status == 200 and replay == 400,
        f"first={status} replay={replay}",
    )
    stored = data_file.read_text(encoding="utf-8")
    check(
        "storage.argon2id_and_no_raw_password",
        "$argon2id$" in stored and PASSWORD not in stored,
        "",
    )


def check_session_and_refresh(client: Client, clock_file: Path) -> str:
    status, value = sign_in(client)
    check(
        "signin.session_cookies",
        status == 200 and "hutch_session" in client.jar and "hutch_refresh" in client.jar,
        f"status={status}",
    )
    csrf = value.get("csrf_token", "")
    headers = client.csrf_headers(csrf)
    status, _, _ = client.request("POST", "/v1/auth/logout-all", {"Content-Type": "application/json"}, "{}")
    check("logout_all.requires_csrf", status == 403, f"status={status}")
    status, _, _ = client.json("POST", "/v1/auth/logout-all", None, headers)
    check("logout_all.requires_reauth", status == 403, f"status={status}")
    old_refresh = client.jar.get("hutch_refresh", "")
    status, _, _ = client.json("POST", "/v1/auth/refresh", None, headers)
    check(
        "refresh.rotates",
        status == 200 and old_refresh != client.jar.get("hutch_refresh"),
        f"status={status}",
    )
    saved = dict(client.jar)
    client.jar = {"hutch_refresh": old_refresh}
    status, replay, _ = client.json("POST", "/v1/auth/refresh", None, headers)
    check(
        "refresh.grace_window_keeps_session",
        status == 401 and replay.get("error", {}).get("code") == "refresh_in_progress",
        f"status={status}",
    )
    advance_clock(clock_file, 6)
    status, _, _ = client.json("POST", "/v1/auth/refresh", None, headers)
    check("refresh.reuse_after_grace_refused", status == 401, f"status={status}")
    client.jar = saved
    status, _, _ = client.json("GET", "/v1/auth/sessions", None)
    check("refresh.reuse_revoked_session", status == 401, f"status={status}")
    return csrf


def check_mfa(client: Client, clock_file: Path) -> tuple[str, list[str]]:
    client.jar.clear()
    status, value = sign_in(client)
    check("signin.after_replay_for_mfa", status == 200, f"status={status}")
    csrf = value.get("csrf_token", "")
    headers = client.csrf_headers(csrf)
    status, _, _ = client.json("POST", "/v1/auth/mfa/enroll", None, headers)
    check("mfa.enroll_requires_reauth", status == 403, f"status={status}")
    status, _, _ = client.json("POST", "/v1/auth/reauth", {"password": PASSWORD}, headers)
    check("reauth.password_ok", status == 200, f"status={status}")
    status, enrollment, _ = client.json("POST", "/v1/auth/mfa/enroll", None, headers)
    secret = enrollment.get("secret", "")
    check("mfa.enroll_secret", status == 200 and bool(secret), f"status={status}")
    now = advance_clock(clock_file, 30)
    status, confirmed, _ = client.json(
        "POST", "/v1/auth/mfa/confirm", {"code": totp(secret, now)}, headers
    )
    codes = confirmed.get("recovery_codes", [])
    check(
        "mfa.confirm_recovery_codes",
        status == 200 and len(codes) == 10 and len(set(codes)) == 10,
        f"status={status} count={len(codes)}",
    )
    now = advance_clock(clock_file, 30)
    second = Client(client.port)
    status, value, _ = second.json(
        "POST", "/v1/auth/signin", {"email": EMAIL, "password": PASSWORD}
    )
    check(
        "mfa.signin_challenge_required",
        status == 202 and value.get("mfa_required") is True and "hutch_session" not in second.jar,
        f"status={status}",
    )
    status, _, _ = second.json("POST", "/v1/auth/mfa/verify", {"code": "000000"})
    check("mfa.wrong_code_refused", status == 401, f"status={status}")
    status, _, _ = second.json("POST", "/v1/auth/mfa/verify", {"code": totp(secret, now)})
    check("mfa.totp_signin", status == 200 and "hutch_session" in second.jar, f"status={status}")
    recovery_jar = Client(client.port)
    recovery_jar.json("POST", "/v1/auth/signin", {"email": EMAIL, "password": PASSWORD})
    status, _, _ = recovery_jar.json("POST", "/v1/auth/mfa/verify", {"recovery_code": codes[0]})
    check("mfa.recovery_code_signin", status == 200, f"status={status}")
    repeat = Client(client.port)
    repeat.json("POST", "/v1/auth/signin", {"email": EMAIL, "password": PASSWORD})
    status, _, _ = repeat.json("POST", "/v1/auth/mfa/verify", {"recovery_code": codes[0]})
    check("mfa.recovery_code_reuse_refused", status == 401, f"status={status}")
    return secret, codes


def check_reset_and_delete(
    port: int, clock_file: Path, mail_file: Path, secret: str
) -> None:
    fresh = Client(port)
    status, value, _ = fresh.json(
        "POST", "/v1/auth/signin", {"email": EMAIL, "password": PASSWORD}
    )
    now = advance_clock(clock_file, 30)
    status, verify_value, _ = fresh.json(
        "POST", "/v1/auth/mfa/verify", {"code": totp(secret, now)}
    )
    check("mfa.signin_for_reset", status == 200, f"status={status}")
    del value
    status, _, _ = fresh.json("POST", "/v1/auth/password/reset/request", {"email": EMAIL})
    check("reset.request_generic", status == 202, f"status={status}")
    token = (mail_tokens(mail_file, "/reset?") or [""])[-1]
    status, _, _ = fresh.json(
        "POST", "/v1/auth/password/reset/confirm", {"token": token, "password": NEW_PASSWORD}
    )
    check("reset.confirm", status == 200, f"status={status}")
    status, _, _ = fresh.json("GET", "/v1/auth/sessions", None)
    check("reset.revokes_sessions", status == 401, f"status={status}")
    del verify_value, fresh
    after = Client(port)
    status, value, _ = after.json(
        "POST", "/v1/auth/signin", {"email": EMAIL, "password": NEW_PASSWORD}
    )
    check(
        "reset.does_not_bypass_mfa",
        status == 202 and value.get("mfa_required") is True,
        f"status={status}",
    )
    now = advance_clock(clock_file, 30)
    status, value, _ = after.json("POST", "/v1/auth/mfa/verify", {"code": totp(secret, now)})
    check("mfa.signin_after_reset", status == 200, f"status={status}")
    csrf = value.get("csrf_token", "")
    now = advance_clock(clock_file, 30)
    status, _, _ = after.json(
        "POST",
        "/v1/auth/reauth",
        {"password": NEW_PASSWORD, "code": totp(secret, now)},
        {"X-CSRF-Token": csrf},
    )
    check("reauth.with_mfa", status == 200, f"status={status}")
    now = advance_clock(clock_file, 30)
    status, _, _ = after.json(
        "POST",
        "/v1/auth/account/delete",
        {"password": NEW_PASSWORD, "confirm": EMAIL, "code": totp(secret, now)},
        {"X-CSRF-Token": csrf},
    )
    check("account.delete", status == 200, f"status={status}")
    status, _, _ = after.json("GET", "/v1/auth/sessions", None)
    check("account.delete_revokes_session", status == 401, f"status={status}")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", default=str(ROOT / "target/debug/hutch-accounts"))
    args = parser.parse_args()
    binary = Path(args.binary)
    if not binary.exists():
        print(f"FAIL binary not found: {binary}")
        return 2
    with tempfile.TemporaryDirectory(prefix="hutch-accounts-smoke-") as temporary:
        work = Path(temporary)
        mail_file = work / "mail.txt"
        process, port = start_service(binary, work, mail_file)
        try:
            client = Client(port)
            clock_file = work / "clock"
            check_headers(client)
            check_registration(client, mail_file, work / "accounts.json")
            check_session_and_refresh(client, clock_file)
            secret, _codes = check_mfa(client, clock_file)
            check_reset_and_delete(port, clock_file, mail_file, secret)
        finally:
            stop(process)
    failed = [name for name, passed, _ in RESULTS if not passed]
    print("BLOCKED live external SMTP: no external relay configured; local mail command delivered messages")
    print("BLOCKED live Stripe: not configured for this smoke")
    print("BLOCKED web OAuth/OIDC and WebAuthn: no identity provider or passkey stack configured")
    print(f"SUMMARY passed={len(RESULTS) - len(failed)} failed={len(failed)}")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
