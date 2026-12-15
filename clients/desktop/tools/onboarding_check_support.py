from __future__ import annotations

import json
import os
import subprocess
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from channel_harness import DAEMON, ROOT
from shell_harness import SHELL

KEYCHAIN_SOURCE = ("hutch-s0.1", "openrouter")


class FakeLocalServer:
    """A fixture Ollama-compatible endpoint for the local connect path.

    It answers the live metadata read and the router test call. It is a
    fixture, not a model; the evidence labels it as one.
    """

    MODEL = "mock-local:latest"

    def __enter__(self):
        self.start()
        return self

    def __exit__(self, *_exc):
        self.stop()

    def start(self) -> None:
        model = self.MODEL
        tags = {
            "models": [
                {
                    "name": model,
                    "model": model,
                    "size": 123456789,
                    "details": {
                        "context_length": 8192,
                        "parameter_size": "1B",
                        "family": "llama",
                        "quantization_level": "Q4_K_M",
                    },
                }
            ]
        }

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *_args):
                pass

            def send_json(self, value: dict, status: int = 200) -> None:
                body = json.dumps(value).encode()
                self.send_response(status)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def do_GET(self):
                if self.path.rstrip("/") == "/api/tags":
                    self.send_json(tags)
                elif self.path.rstrip("/").endswith("/models"):
                    self.send_json({"data": [{"id": model}]})
                else:
                    self.send_json({"error": "not found"}, 404)

            def do_POST(self):
                length = int(self.headers.get("Content-Length", "0"))
                if length:
                    self.rfile.read(length)
                if self.path.rstrip("/").endswith("/chat/completions"):
                    self.send_json(
                        {
                            "id": "chatcmpl-fixture",
                            "object": "chat.completion",
                            "model": model,
                            "choices": [
                                {
                                    "index": 0,
                                    "message": {"role": "assistant", "content": "OK"},
                                    "finish_reason": "stop",
                                }
                            ],
                            "usage": {
                                "prompt_tokens": 12,
                                "completion_tokens": 2,
                                "total_tokens": 14,
                            },
                        }
                    )
                else:
                    self.send_json({"error": "not found"}, 404)

        ThreadingHTTPServer.allow_reuse_address = True
        self.server = ThreadingHTTPServer(("127.0.0.1", 11434), Handler)
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.thread.start()

    def stop(self) -> None:
        self.server.shutdown()
        self.server.server_close()
        self.thread.join(timeout=2)


def provider_key() -> str:
    try:
        key = subprocess.check_output(
            ["secret-tool", "lookup", "service", KEYCHAIN_SOURCE[0], "provider", KEYCHAIN_SOURCE[1]],
            text=True,
            stderr=subprocess.DEVNULL,
        ).strip()
    except (OSError, subprocess.CalledProcessError):
        key = ""
    if not key:
        raise SystemExit(
            "the OpenRouter key is not in the OS keychain (service=hutch-s0.1); "
            "the real first-run evidence needs it"
        )
    return key


def clear_service(service: str) -> None:
    subprocess.run(
        ["secret-tool", "clear", "service", service, "provider", "openrouter"],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        check=False,
    )


def read_json(path: Path) -> dict:
    return json.loads(path.read_text(encoding="utf-8"))


def cli_json(args: list[str]) -> dict | list:
    completed = subprocess.run(args, capture_output=True, text=True, check=False)
    if completed.returncode != 0:
        raise RuntimeError(
            f"{' '.join(args)} exited {completed.returncode}: {completed.stderr.strip()}"
        )
    return json.loads(completed.stdout)


def run_detail(app_data: Path, run_id: str) -> dict:
    return cli_json(
        [str(DAEMON), "run", "--run-id", run_id, "--app-data", str(app_data), "--json"]
    )


def run_list(app_data: Path) -> list[dict]:
    return cli_json([str(DAEMON), "runs", "--app-data", str(app_data), "--json"])


def of_type(events: list[dict], kind: str) -> list[dict]:
    return [event for event in events if event.get("type") == kind]


def related_pids(paths: list[str]) -> list[int]:
    found = []
    for entry in Path("/proc").iterdir():
        if not entry.name.isdigit():
            continue
        pid = int(entry.name)
        if pid == os.getpid():
            continue
        try:
            cmdline = (entry / "cmdline").read_bytes().replace(b"\0", b" ").decode(errors="replace")
            environ = (entry / "environ").read_bytes().replace(b"\0", b"\n").decode(errors="replace")
        except (OSError, PermissionError):
            continue
        if any(path in cmdline for path in paths):
            found.append(pid)
        elif any(f"ZEROCLAW_CONFIG_DIR={path}/zeroclaw" in environ for path in paths):
            found.append(pid)
    return sorted(set(found))


def kill_pids(pids: list[int]) -> None:
    for pid in pids:
        try:
            os.kill(pid, 9)
        except ProcessLookupError:
            pass


def scan_for_key(root: Path, key: str) -> list[str]:
    hits = []
    needle = key.encode()
    for path in root.rglob("*"):
        if not path.is_file() or path.stat().st_size > 4_000_000:
            continue
        if "bin" in path.parts or path.suffix not in {
            ".json", ".jsonl", ".log", ".md", ".txt", ".toml", ".yaml", ".yml",
            ".html", ".js", ".css", ".rs",
        }:
            continue
        try:
            data = path.read_bytes()
        except OSError:
            continue
        if needle in data:
            hits.append(f"key material in {path}")
        if b"sk-or-" in data:
            hits.append(f"provider key prefix in {path}")
    return hits


def selftest(name: str, app_data: Path, extra_env: dict[str, str]) -> dict:
    env = os.environ.copy()
    env.pop("HUTCH_DAEMON_URL", None)
    env.pop("HUTCH_NO_DAEMON_SPAWN", None)
    env.pop("HUTCH_SHELL_SELFTEST_VISIBLE", None)
    env.update(extra_env)
    env["HUTCH_APP_DATA"] = str(app_data)
    completed = subprocess.run(
        [str(SHELL), "--selftest", name, "--app-data", str(app_data)],
        cwd=ROOT,
        env=env,
        capture_output=True,
        text=True,
        timeout=420,
        check=False,
    )
    for line in reversed(completed.stdout.splitlines()):
        try:
            value = json.loads(line)
        except json.JSONDecodeError:
            continue
        if isinstance(value, dict) and value.get("selftest") == name:
            value["exit_code"] = completed.returncode
            return value
    raise RuntimeError(
        f"the {name} selftest produced no report; stdout tail: {completed.stdout[-2000:]} "
        f"stderr tail: {completed.stderr[-2000:]}"
    )

