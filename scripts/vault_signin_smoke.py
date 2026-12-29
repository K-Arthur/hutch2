#!/usr/bin/env python3
"""Real-environment verification for the Vault and secure sign-in work.

Drives the actual built `hutch-daemon` and `hutch-accounts` binaries over
loopback HTTP with fresh temporary app-data folders and a real configured mail
command (`tee` writing the message to a file). No fixtures, fake providers or
mock stores are substituted: the Vault store, audit chain, key files, accounts
store and session cookies are the real files and HTTP responses.

Results are classified PASS (executed and verified), FAIL (executed and failed)
or BLOCKED (a real external dependency is unavailable). Live SMTP delivery,
Stripe, OAuth/OIDC and WebAuthn are not configured here and are reported as
BLOCKED / NOT VERIFIED in the final notes.
"""

from __future__ import annotations

import argparse
import hashlib
import http.client
import json
import os
import secrets
import shutil
import stat
import subprocess
import sys
import tempfile
import time
import urllib.parse
from pathlib import Path

from vault_signin_smoke_support import (
    RESULTS,
    blocked,
    cookie_header,
    cookie_value,
    json_request,
    key_id,
    record,
    request,
    run_cli,
    start_daemon,
    stop,
)

ROOT = Path(__file__).resolve().parent.parent
PASSWORD = "correct-horse-battery-42"
NEW_PASSWORD = "a-brand-new-long-password-9"

def vault_checks(binary: Path, scratch: Path) -> None:
    app_data = scratch / "vault-app"
    app_data.mkdir()
    token = {"Authorization": "Bearer smoke-token-0123456789"}
    secret = "sk-live-smoke-marker-" + secrets.token_hex(8)

    process, port = start_daemon(binary, app_data, {})
    try:
        status, _, body = json_request(port, "GET", "/v1/vault/status", headers=token)
        record("vault.keyless_status", status == 200 and body.get("key_present") is False, f"status={status} key_present={body.get('key_present')}")
        status, _, _ = json_request(port, "GET", "/v1/vault/records")
        record("vault.route_requires_bearer", status == 401, f"unauthenticated status={status}")
        status, _, body = json_request(port, "GET", "/v1/vault/records", headers=token)
        record("vault.keyless_operations_fail_closed", status == 503 and body.get("code") == "vault_key_unavailable", f"status={status} code={body.get('code')}")
        status, _, _ = json_request(port, "POST", "/v1/vault/records", {"id": "blocked", "kind": "api_key", "value": "x"}, headers=token)
        record("vault.keyless_create_refused", status == 503, f"status={status}")
    finally:
        stop(process)

    key_file = scratch / "keys" / "vault-master.json"
    result = run_cli(binary, ["vault", "init", "--key-file", str(key_file), "--app-data", str(app_data)])
    record("vault.init_key_file", result.returncode == 0 and key_file.exists(), result.stdout.strip() or result.stderr.strip())
    mode = stat.S_IMODE(key_file.stat().st_mode) if key_file.exists() else 0
    record("vault.key_file_outside_app_data_0600", mode == 0o600 and not str(key_file).startswith(str(app_data)), f"mode={oct(mode)} path={key_file}")
    inside = app_data / "inside-key.json"
    refused = run_cli(binary, ["vault", "init", "--key-file", str(inside), "--app-data", str(app_data)])
    record("vault.key_file_inside_app_data_refused", refused.returncode != 0 and not inside.exists(), refused.stderr.strip()[:160])

    env = {"HUTCH_VAULT_KEY_FILE": str(key_file)}
    process, port = start_daemon(binary, app_data, env)
    try:
        status, _, body = json_request(port, "GET", "/v1/vault/status", headers=token)
        record("vault.status_key_present", status == 200 and body.get("key_present") is True and body.get("key_source") == "key_file", f"status={status} source={body.get('key_source')}")
        status, _, body = json_request(port, "POST", "/v1/vault/records", {"id": "openai", "kind": "provider_key", "label": "OpenAI", "value": secret}, headers=token)
        record("vault.create_record", status == 201 and body.get("id") == "openai" and secret not in json.dumps(body), f"status={status} id={body.get('id')}")
        status, _, body = json_request(port, "GET", "/v1/vault/records", headers=token)
        record("vault.list_metadata_only", status == 200 and secret not in json.dumps(body), f"status={status} records={len(body.get('records', []))}")
        stored = (app_data / "vault" / "store.json").read_text()
        record("vault.ciphertext_at_rest", secret not in stored and "ciphertext" in stored and "key_id" in stored, "store contains envelope only")
        status, _, body = json_request(port, "POST", "/v1/vault/verify", headers=token)
        record("vault.verify_envelopes", status == 200 and body.get("ok") == 1, f"status={status} body={body}")
        status, _, body = json_request(port, "PATCH", "/v1/vault/records/openai", {"value": secret + "-v2"}, headers=token)
        record("vault.update_rotates_revision", status == 200 and body.get("revision") == 2, f"status={status} revision={body.get('revision')}")
        status, _, body = json_request(port, "POST", "/v1/vault/records", {"id": "openai", "kind": "provider_key", "value": "dup"}, headers=token)
        record("vault.duplicate_id_conflict", status == 409, f"status={status}")
        status, _, body = json_request(port, "POST", "/v1/vault/records", {"id": "Bad ID", "kind": "provider_key", "value": "x"}, headers=token)
        record("vault.bad_id_rejected", status == 400, f"status={status}")
        status, _, body = json_request(port, "POST", "/v1/vault/records", {"id": "bot-key", "kind": "api_key", "owner": "bot:alpha", "value": "bot-secret-value"}, headers=token)
        record("vault.bot_record", status == 201, f"status={status}")
        status, _, body = json_request(port, "POST", "/v1/vault/capabilities", {"principal": {"kind": "bot", "bot_id": "alpha"}, "refs": ["vault:bot/alpha/bot-key"], "ttl_seconds": 60}, headers=token)
        capability = body.get("capability", {})
        record("vault.capability_mint", status == 201 and str(capability.get("id", "")).startswith("cap-"), f"status={status}")
        status, _, body = json_request(port, "GET", "/v1/vault/capabilities", headers=token)
        record("vault.capability_list", status == 200 and len(body.get("capabilities", [])) == 1, f"status={status}")
        status, _, body = json_request(port, "DELETE", f"/v1/vault/capabilities/{capability.get('id', '')}", headers=token)
        record("vault.capability_revoke", status == 200 and body.get("revoked") is True, f"status={status}")
        status, _, body = json_request(port, "GET", "/v1/vault/audit", headers=token)
        audit_text = (app_data / "vault" / "audit.jsonl").read_text()
        record("vault.audit_chain_and_no_secret", status == 200 and len(body.get("entries", [])) >= 5 and secret not in audit_text, f"entries={len(body.get('entries', []))}")
    finally:
        stop(process)

    # Tamper tests on copies of the real store.
    tampered = scratch / "vault-tampered"
    shutil.copytree(app_data, tampered)
    store = json.loads((tampered / "vault" / "store.json").read_text())
    ciphertext = store["records"][0]["envelope"]["ciphertext"]
    store["records"][0]["envelope"]["ciphertext"] = ("0" if ciphertext[0] != "0" else "1") + ciphertext[1:]
    (tampered / "vault" / "store.json").write_text(json.dumps(store))
    result = run_cli(binary, ["vault", "verify", "--app-data", str(tampered)], env)
    record("vault.tampered_ciphertext_refused", result.returncode != 0 and "vault_corrupt_ciphertext" in result.stderr, result.stderr.strip()[:160])

    audit_copy = scratch / "vault-audit-tampered"
    shutil.copytree(app_data, audit_copy)
    audit_path = audit_copy / "vault" / "audit.jsonl"
    audit_text = audit_path.read_text().replace('"outcome":"ok"', '"outcome":"denied"', 1)
    audit_path.write_text(audit_text)
    result = run_cli(binary, ["vault", "status", "--app-data", str(audit_copy)], env)
    record("vault.tampered_audit_refused", result.returncode != 0 and "vault_audit_tampered" in result.stderr, result.stderr.strip()[:160])

    # Staged rotation: ring JSON with old + new keys, active = new.
    old_hex = key_id_hex(key_file)
    new_hex = secrets.token_hex(32)
    ring = {
        "version": "1.0.0",
        "active": key_id(new_hex),
        "keys": {key_id(old_hex): old_hex, key_id(new_hex): new_hex},
    }
    ring_file = scratch / "keys" / "vault-ring.json"
    ring_file.write_text(json.dumps(ring))
    ring_file.chmod(0o600)
    result = run_cli(binary, ["vault", "rotate", "--app-data", str(app_data)], {"HUTCH_VAULT_KEY_FILE": str(ring_file)})
    rotated = result.returncode == 0 and json.loads(result.stdout).get("rewrapped") == 2
    record("vault.rotate_rewraps_records", rotated, result.stdout.strip() or result.stderr.strip())
    final = run_cli(binary, ["vault", "verify", "--app-data", str(app_data)], {"HUTCH_VAULT_KEY_FILE": str(ring_file)})
    record("vault.verify_after_rotation", final.returncode == 0 and json.loads(final.stdout).get("ok") == 2, final.stdout.strip())
    new_only = scratch / "keys" / "vault-new-only.json"
    new_only.write_text(json.dumps({"version": "1.0.0", "active": key_id(new_hex), "keys": {key_id(new_hex): new_hex}}))
    new_only.chmod(0o600)
    after = run_cli(binary, ["vault", "verify", "--app-data", str(app_data)], {"HUTCH_VAULT_KEY_FILE": str(new_only)})
    record("vault.old_key_removed_after_rewrap", after.returncode == 0, after.stdout.strip() or after.stderr.strip())

    missing = scratch / "vault-missing-key"
    shutil.copytree(app_data, missing)
    result = run_cli(binary, ["vault", "status", "--app-data", str(missing)], {})
    status_json = json.loads(result.stdout) if result.returncode == 0 and result.stdout.strip() else {}
    record("vault.missing_key_reports_unavailable", result.returncode == 0 and status_json.get("key_present") is False and "not configured" in str(status_json.get("key_error")), f"key_error={str(status_json.get('key_error'))[:80]}")
    result = run_cli(binary, ["vault", "verify", "--app-data", str(missing)], {})
    record("vault.missing_key_no_auto_generation", result.returncode != 0 and "vault_key_unavailable" in result.stderr and not (missing / "vault" / "master.key").exists(), result.stderr.strip()[:160])


def key_id_hex(key_file: Path) -> str:
    data = json.loads(key_file.read_text())
    active = data["active"]
    return data["keys"][active]


def accounts_checks(binary: Path, scratch: Path) -> None:
    work = scratch / "accounts"
    work.mkdir()
    data_file = work / "accounts.json"
    mail_file = work / "mail.txt"
    config_file = work / "accounts-config.json"
    config_file.write_text(
        json.dumps(
            {
                "listen": "127.0.0.1:0",
                "data_file": str(data_file),
                "mail_command": ["/usr/bin/tee", str(mail_file)],
                "require_email_verification": True,
            }
        )
    )
    process = subprocess.Popen(
        [str(binary), "serve", "--config", str(config_file)],
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    port = 0
    deadline = time.time() + 20
    while time.time() < deadline:
        line = process.stdout.readline()
        if not line:
            break
        try:
            value = json.loads(line.strip())
        except json.JSONDecodeError:
            continue
        if "port" in value:
            port = int(value["port"])
            break
    if not port:
        process.kill()
        raise RuntimeError("accounts did not report a port")
    try:
        status, _, body = json_request(port, "POST", "/v1/auth/signup", {"email": "smoke@example.com", "password": PASSWORD})
        record("accounts.signup_verification_required", status == 201 and body.get("verification_required") is True, f"status={status}")
        mail = mail_file.read_text()
        token = extract_token(mail, "/verify?token=")
        record("accounts.verify_mail_via_configured_transport", bool(token) and PASSWORD not in mail, f"token_len={len(token)}")
        status, _, body = json_request(port, "POST", "/v1/auth/signin", {"email": "smoke@example.com", "password": PASSWORD})
        record("accounts.signin_blocked_before_verification", status == 403 and body.get("error", {}).get("code") == "email_verification_required", f"status={status}")
        status, _, body = json_request(port, "POST", "/v1/auth/email/verify", {"token": token})
        record("accounts.email_verify", status == 200, f"status={status}")
        status, _, _ = json_request(port, "POST", "/v1/auth/email/verify", {"token": token})
        record("accounts.email_verify_single_use", status == 400, f"status={status}")
        status, headers, body = json_request(port, "POST", "/v1/auth/signin", {"email": "smoke@example.com", "password": PASSWORD})
        cookies = parse_cookies(headers)
        csrf = body.get("csrf_token", "")
        flags_ok = all(
            "HttpOnly" in cookie and "SameSite=" in cookie and "Path=" in cookie
            for cookie in headers.get("set-cookie", [])
        ) and len(cookies) == 2
        record("accounts.signin_sets_hardened_cookies", status == 200 and flags_ok, f"status={status} cookies={len(cookies)}")
        stored = data_file.read_text()
        record(
            "accounts.secrets_hashed_at_rest",
            "$argon2id$" in stored and PASSWORD not in stored and cookies.get("hutch_session", "x") not in stored,
            "argon2id hash present; no plaintext password or raw token",
        )
        status, _, body = json_request(port, "POST", "/v1/auth/logout-all", headers=json_headers(cookies))
        record("accounts.csrf_required", status == 403 and body.get("error", {}).get("code") == "csrf_failed", f"status={status}")
        status, _, _ = json_request(port, "POST", "/v1/auth/logout-all", headers=json_headers(cookies, {"X-CSRF-Token": csrf}))
        record("accounts.reauth_required", status == 403, f"status={status}")
        status, _, _ = json_request(port, "POST", "/v1/auth/reauth", {"password": PASSWORD}, headers=json_headers(cookies, {"X-CSRF-Token": csrf}))
        record("accounts.reauth", status == 200, f"status={status}")
        status, _, body = json_request(port, "POST", "/v1/auth/logout-all", headers=json_headers(cookies, {"X-CSRF-Token": csrf}))
        record("accounts.logout_all", status == 200 and body.get("revoked", 0) >= 1, f"status={status}")

        status, headers, body = json_request(port, "POST", "/v1/auth/signin", {"email": "smoke@example.com", "password": PASSWORD})
        cookies = parse_cookies(headers)
        csrf = body.get("csrf_token", "")
        old_refresh = cookies.get("hutch_refresh", "")
        status, headers, _ = json_request(port, "POST", "/v1/auth/refresh", headers=json_headers(cookies, {"X-CSRF-Token": csrf}))
        rotated = parse_cookies(headers)
        record("accounts.refresh_rotates", status == 200 and rotated.get("hutch_refresh") not in ("", old_refresh), f"status={status}")
        replay = {"hutch_refresh": old_refresh}
        status, _, _ = json_request(port, "POST", "/v1/auth/refresh", headers=json_headers(replay, {"X-CSRF-Token": csrf}))
        record("accounts.refresh_replay_refused", status == 401, f"status={status}")
        status, _, _ = json_request(port, "POST", "/v1/auth/refresh", headers=json_headers(rotated, {"X-CSRF-Token": csrf}))
        record("accounts.refresh_replay_revokes_session", status == 401, f"status={status}")

        status, _, _ = json_request(port, "POST", "/v1/auth/password/reset/request", {"email": "smoke@example.com"})
        reset_mail = mail_file.read_text()
        reset_token = extract_token(reset_mail, "/reset?token=")
        status_missing, _, _ = json_request(port, "POST", "/v1/auth/password/reset/request", {"email": "nobody@example.com"})
        record("accounts.reset_request_generic", status in (200, 202) and status_missing in (200, 202) and bool(reset_token), f"status={status} missing={status_missing}")
        status, _, _ = json_request(port, "POST", "/v1/auth/password/reset/confirm", {"token": reset_token, "password": NEW_PASSWORD})
        record("accounts.reset_confirm", status == 200, f"status={status}")
        status, _, _ = json_request(port, "POST", "/v1/auth/password/reset/confirm", {"token": reset_token, "password": "another-long-password-77"})
        record("accounts.reset_token_single_use", status == 400, f"status={status}")
        status, _, _ = json_request(port, "POST", "/v1/auth/signin", {"email": "smoke@example.com", "password": PASSWORD})
        record("accounts.old_password_refused", status == 401, f"status={status}")
        status, _, _ = json_request(port, "POST", "/v1/auth/signin", {"email": "smoke@example.com", "password": NEW_PASSWORD})
        record("accounts.new_password_works", status == 200, f"status={status}")

        for _ in range(5):
            json_request(port, "POST", "/v1/auth/signin", {"email": "unknown@example.com", "password": "wrong-password-123"})
        status, _, body = json_request(port, "POST", "/v1/auth/signin", {"email": "unknown@example.com", "password": "wrong-password-123"})
        record("accounts.throttle_unknown_email", status == 429 and body.get("error", {}).get("code") == "too_many_attempts", f"status={status}")

        status, _, body = json_request(port, "POST", "/v1/accounts", {"email": "legacy-smoke@example.com"})
        legacy_token = body.get("token", "")
        legacy_id = body.get("account_id", "")
        status, _, _ = json_request(port, "GET", f"/v1/accounts/{legacy_id}/entitlement", headers={"Authorization": f"Bearer {legacy_token}"})
        record("accounts.legacy_bearer_api_still_works", status in (200, 404) and status == 200, f"status={status}")
    finally:
        stop(process)
    blocked("accounts.live_smtp_delivery", "no external SMTP/relay configured; verified through the configured local tee command")
    blocked("accounts.live_stripe_oauth_webauthn", "Stripe test mode, OAuth/OIDC and WebAuthn are not configured in this environment")


def json_headers(cookies: dict, extra: dict | None = None) -> dict:
    headers = {"Content-Type": "application/json"}
    if cookies:
        headers["Cookie"] = cookie_header(cookies)
    headers.update(extra or {})
    return headers


def parse_cookies(headers: dict) -> dict:
    cookies = {}
    for cookie in headers.get("set-cookie", []):
        pair = cookie.split(";", 1)[0]
        if "=" in pair:
            name, value = pair.split("=", 1)
            if value:
                cookies[name] = value
    return cookies


def extract_token(text: str, marker: str) -> str:
    if marker not in text:
        return ""
    tail = text.split(marker, 1)[1]
    token = []
    for ch in tail:
        if ch.isalnum() or ch in "-_":
            token.append(ch)
        else:
            break
    return "".join(token)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--target-dir", default=str(ROOT / "target"))
    parser.add_argument("--skip-build", action="store_true")
    args = parser.parse_args()
    target = Path(args.target_dir)
    daemon = target / "debug" / "hutch-daemon"
    accounts = target / "debug" / "hutch-accounts"
    if not args.skip_build:
        result = subprocess.run(
            ["cargo", "build", "-p", "hutch-daemon", "-p", "hutch-accounts"],
            cwd=ROOT,
            capture_output=True,
            text=True,
        )
        if result.returncode != 0:
            print(result.stderr[-2000:])
            return 1
    if not daemon.exists() or not accounts.exists():
        print(f"missing binaries: {daemon} {accounts}", file=sys.stderr)
        return 1
    scratch = Path(tempfile.mkdtemp(prefix="hutch-vault-smoke-", dir=os.environ.get("HUTCH_SMOKE_TMP")))
    try:
        vault_checks(daemon, scratch)
        accounts_checks(accounts, scratch)
    finally:
        shutil.rmtree(scratch, ignore_errors=True)
    failed = [item for item in RESULTS if item["status"] == "FAIL"]
    print(json.dumps({"results": RESULTS, "passed": len(RESULTS) - len(failed) - sum(1 for r in RESULTS if r["status"] == "BLOCKED"), "failed": len(failed), "blocked": sum(1 for r in RESULTS if r["status"] == "BLOCKED")}))
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
