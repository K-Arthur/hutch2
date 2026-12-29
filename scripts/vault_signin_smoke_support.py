"""Helpers for the real-environment Vault and sign-in smoke script."""

from __future__ import annotations

import hashlib
import http.client
import json
import os
import subprocess
import time
from pathlib import Path

RESULTS: list[dict[str, str]] = []



def record(check_id: str, ok: bool, detail: str) -> bool:
    RESULTS.append({"id": check_id, "status": "PASS" if ok else "FAIL", "detail": detail})
    print(f"{'PASS' if ok else 'FAIL'} {check_id}: {detail}")
    return ok


def blocked(check_id: str, detail: str) -> None:
    RESULTS.append({"id": check_id, "status": "BLOCKED", "detail": detail})
    print(f"BLOCKED {check_id}: {detail}")


def key_id(hex_key: str) -> str:
    return "mk-" + hashlib.sha256(bytes.fromhex(hex_key)).hexdigest()[:12]


def request(port: int, method: str, path: str, headers=None, body=b"") -> tuple[int, dict, str]:
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=120)
    headers = dict(headers or {})
    headers.setdefault("Content-Length", str(len(body)))
    connection.request(method, path, body=body, headers=headers)
    response = connection.getresponse()
    raw = response.read()
    head = response.getheaders()
    set_cookies = [value for name, value in head if name.lower() == "set-cookie"]
    connection.close()
    headers_map = {name.lower(): value for name, value in head}
    headers_map["set-cookie"] = set_cookies
    return response.status, headers_map, raw.decode("utf-8", "replace")


def json_request(port, method, path, payload=None, headers=None):
    headers = dict(headers or {})
    body = b""
    if payload is not None:
        headers["Content-Type"] = "application/json"
        body = json.dumps(payload).encode()
    status, response_headers, text = request(port, method, path, headers, body)
    try:
        parsed = json.loads(text)
    except json.JSONDecodeError:
        parsed = {"raw": text}
    return status, response_headers, parsed


def cookie_value(headers: dict, name: str) -> str:
    for cookie in headers.get("set-cookie", []):
        pair = cookie.split(";", 1)[0]
        if pair.startswith(name + "="):
            return pair.split("=", 1)[1]
    return ""


def cookie_header(cookies: dict) -> str:
    return "; ".join(f"{name}={value}" for name, value in cookies.items())


def start_daemon(binary: Path, app_data: Path, env: dict) -> tuple[subprocess.Popen, int]:
    full_env = {key: value for key, value in os.environ.items() if not key.startswith("HUTCH_VAULT_")}
    full_env.update(env)
    process = subprocess.Popen(
        [
            str(binary),
            "serve",
            "--port",
            "0",
            "--no-health",
            "--app-data",
            str(app_data),
            "--token",
            "smoke-token-0123456789",
        ],
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        env=full_env,
    )
    deadline = time.time() + 30
    port = 0
    while time.time() < deadline:
        line = process.stdout.readline()
        if not line:
            if process.poll() is not None:
                break
            continue
        try:
            value = json.loads(line.strip())
        except json.JSONDecodeError:
            continue
        if "port" in value:
            port = int(value["port"])
            break
    if not port:
        stderr = process.stderr.read() if process.stderr else ""
        process.kill()
        raise RuntimeError(f"daemon did not report a port: {stderr[:400]}")
    return process, port


def stop(process: subprocess.Popen) -> None:
    process.kill()
    process.wait(timeout=10)


def run_cli(binary: Path, args: list[str], env: dict | None = None) -> subprocess.CompletedProcess:
    full_env = {key: value for key, value in os.environ.items() if not key.startswith("HUTCH_VAULT_")}
    full_env.update(env or {})
    return subprocess.run(
        [str(binary), *args],
        capture_output=True,
        text=True,
        timeout=60,
        env=full_env,
    )


