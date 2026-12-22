#!/usr/bin/env python3
"""Shared helpers for the S4.2 relay subscription end-to-end check."""

from __future__ import annotations

import argparse
import base64
import socket
import hashlib
import hmac
import json
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from channel_fixtures import write_live_provider, write_policy, write_scripted_acp
from channel_harness import Serve, fresh_dir, run_selftest
from shell_harness import ROOT, write_evidence as evidence

ACCOUNTS = ROOT / "target" / "debug" / "hutch-accounts"
RELAY = ROOT / "target" / "debug" / "hutch-relay"
WEBHOOK_SECRET = "whsec_scripted"
BASE_NOW = 1_800_000_000
ASSERTIONS: list[dict] = []


def check(condition: bool, message: str) -> None:
    ASSERTIONS.append({"passed": bool(condition), "message": message})
    if not condition:
        raise AssertionError(message)


def build() -> None:
    subprocess.run(
        [
            "cargo",
            "build",
            "-p",
            "hutch-accounts",
            "-p",
            "hutch-daemon",
            "-p",
            "hutch-relay",
            "-p",
            "hutch-desktop",
        ],
        cwd=ROOT,
        check=True,
    )


def http_json(method: str, url: str, body: dict | None = None, headers: dict | None = None) -> tuple[int, dict]:
    data = json.dumps(body).encode() if body is not None else None
    request = urllib.request.Request(url, data=data, method=method)
    request.add_header("Content-Type", "application/json")
    for name, value in (headers or {}).items():
        request.add_header(name, value)
    try:
        with urllib.request.urlopen(request, timeout=20) as response:
            return response.status, json.load(response)
    except urllib.error.HTTPError as error:
        payload = json.loads(error.read().decode() or "{}")
        return error.code, payload


class Recorder:
    def __init__(self) -> None:
        self.requests: list[dict] = []
        self.lock = threading.Lock()

    def add(self, entry: dict) -> None:
        with self.lock:
            self.requests.append(entry)

    def count(self, predicate) -> int:
        with self.lock:
            return sum(1 for item in self.requests if predicate(item))


def fake_http_server(handler_fn):
    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):  # noqa: N802
            self._handle("GET")

        def do_POST(self):  # noqa: N802
            self._handle("POST")

        def _handle(self, method):
            length = int(self.headers.get("Content-Length") or "0")
            body = self.rfile.read(length) if length else b""
            status, payload = handler_fn(method, self.path, body, self.headers)
            data = payload if isinstance(payload, bytes) else payload.encode()
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def log_message(self, *_args):
            return

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    return server


def sign_webhook(event: dict, now: int = BASE_NOW) -> tuple[str, str]:
    payload = json.dumps(event, separators=(",", ":"))
    signature = hmac.new(WEBHOOK_SECRET.encode(), f"{now}.{payload}".encode(), hashlib.sha256).hexdigest()
    return payload, f"t={now},v1={signature}"


def send_webhook(port: int, event: dict) -> tuple[int, dict]:
    payload, header = sign_webhook(event)
    request = urllib.request.Request(
        f"http://127.0.0.1:{port}/v1/stripe/webhook",
        data=payload.encode(),
        method="POST",
    )
    request.add_header("Content-Type", "application/json")
    request.add_header("Stripe-Signature", header)
    with urllib.request.urlopen(request, timeout=20) as response:
        return response.status, json.load(response)


def start_accounts(root: Path, stripe_port: int, clock: Path) -> tuple[subprocess.Popen, int, Path]:
    config = {
        "listen": "127.0.0.1:0",
        "data_file": str(root / "accounts.json"),
        "stripe_api_base": f"http://127.0.0.1:{stripe_port}",
        "stripe_secret": "sk_test_scripted",
        "stripe_webhook_secret": WEBHOOK_SECRET,
        "clock_file": str(clock),
    }
    path = root / "accounts-config.json"
    path.write_text(json.dumps(config), encoding="utf-8")
    process = subprocess.Popen(
        [str(ACCOUNTS), "serve", "--config", str(path)],
        cwd=ROOT,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        text=True,
    )
    assert process.stdout is not None
    line = process.stdout.readline().strip()
    event = json.loads(line)
    check(event.get("event") == "listening", f"accounts service listening line: {line}")
    return process, int(event["port"]), root / "accounts.json"


def accounts_request(port: int, method: str, path: str, token: str = "", body: dict | None = None) -> tuple[int, dict]:
    headers = {"Authorization": f"Bearer {token}"} if token else {}
    return http_json(method, f"http://127.0.0.1:{port}{path}", body, headers)


def create_account(port: int, email: str) -> dict:
    status, value = accounts_request(port, "POST", "/v1/accounts", body={"email": email})
    check(status == 201, f"create account {email}: {status} {value}")
    return value


def seed_provider(app_data: Path) -> None:
    write_live_provider(app_data)
    router_path = app_data / "router.json"
    router = json.loads(router_path.read_text(encoding="utf-8"))
    router["contract_version"] = "1.1.0"
    router_path.write_text(json.dumps(router, indent=2) + "\n", encoding="utf-8")


def create_daemon(root: Path, name: str, relay_port: int) -> tuple[Serve, Path, Path]:
    app_data = fresh_dir(f"hutch-s42-{name}")
    workspace = fresh_dir(f"hutch-s42-{name}-ws")
    write_policy(app_data, workspace)
    seed_provider(app_data)
    source = write_scripted_acp(root / f"acp-{name}")
    relay = {
        "base_url": f"http://127.0.0.1:{relay_port}",
        "registration_token": "register-secret-token",
        "app": "com.hutch.pushproof",
        "environment": "prod",
    }
    (app_data / "relay.json").write_text(json.dumps(relay), encoding="utf-8")
    service = Serve(app_data, require_key=False, source=source)
    return service, app_data, workspace


def start_relay(root: Path, fcm_port: int) -> tuple[subprocess.Popen, int]:
    key = subprocess.check_output(
        ["openssl", "genpkey", "-algorithm", "RSA", "-pkeyopt", "rsa_keygen_bits:2048"],
        text=True,
    )
    service_account = {
        "project_id": "hutch-test",
        "client_email": "push@hutch-test.iam.gserviceaccount.com",
        "private_key": key,
        "token_uri": "https://oauth2.googleapis.com/token",
    }
    seal_key = base64.urlsafe_b64encode(bytes([9] * 32)).decode().rstrip("=")
    probe = socket.socket()
    probe.bind(("127.0.0.1", 0))
    relay_port = probe.getsockname()[1]
    probe.close()
    config = {
        "listen": f"127.0.0.1:{relay_port}",
        "public_base_url": f"http://127.0.0.1:{relay_port}",
        "registration_token": "register-secret-token",
        "seal_keys": [{"id": "k1", "key": seal_key}],
        "active_seal_key": "k1",
        "rate_limit_per_minute": 60,
        "fcm": {
            "project_id": "hutch-test",
            "app": "com.hutch.pushproof",
            "environment": "prod",
            "service_account": json.dumps(service_account),
            "token_uri": f"http://127.0.0.1:{fcm_port}/token",
            "base_url": f"http://127.0.0.1:{fcm_port}/v1/projects",
        },
    }
    path = root / "relay-config.json"
    path.write_text(json.dumps(config), encoding="utf-8")
    process = subprocess.Popen(
        [str(RELAY), "serve", "--config", str(path)],
        cwd=ROOT,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        text=True,
    )
    assert process.stdout is not None
    line = process.stdout.readline().strip()
    check("listening on 127.0.0.1:" in line, f"relay listening line: {line}")
    return process, relay_port


def pair_phone(service: Serve, token: str) -> str:
    from cryptography.hazmat.primitives.asymmetric import ed25519

    signing = ed25519.Ed25519PrivateKey.generate()
    public_key = signing.public_key().public_bytes_raw().hex()
    status, session = service.request("POST", "/v1/pairing/sessions", {})
    check(status == 201, f"pairing session: {status} {session}")
    body = {
        "session_id": session["session_id"],
        "code": session["code"],
        "platform": "android",
        "token": token,
        "public_key": public_key,
        "device_name": "Test phone",
    }
    status, paired = service.request("POST", "/v1/pairing/complete", body)
    check(status == 200, f"pairing complete: {status} {paired}")
    return str(paired["id"])


def register_relay_subscription(service: Serve, device_id: str) -> tuple[int, dict]:
    from cryptography.hazmat.primitives import serialization
    from cryptography.hazmat.primitives.asymmetric import ec

    key = ec.generate_private_key(ec.SECP256R1())
    public = key.public_key().public_bytes(
        serialization.Encoding.X962,
        serialization.PublicFormat.UncompressedPoint,
    ).hex()
    body = {
        "device_id": device_id,
        "device_public_key": public,
        "auth_secret": "11" * 16,
    }
    return service.request("POST", "/v1/push/relay/subscriptions", body)


def ensure_engine(service: Serve) -> None:
    status = service.status()
    if status.get("state") != "running":
        service.start_engine()
        service.wait_engine("running", timeout=60)


def wait_for_count(recorder: Recorder, predicate, expected: int, timeout: float = 10.0) -> int:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        count = recorder.count(predicate)
        if count >= expected:
            return count
        time.sleep(0.05)
    return recorder.count(predicate)


