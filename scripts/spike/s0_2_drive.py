#!/usr/bin/env python3
"""S0.2 external drive test: drive pinned ZeroClaw over ACP and stream a run.

ACP is JSON-RPC 2.0 over stdin/stdout. This script starts a real task, saves
every server line in arrival order, then cancels a second run mid-stream and
records how the cancellation appears in the event stream.
"""

from __future__ import annotations

import argparse
import json
import os
import queue
import subprocess
import sys
import threading
import time
from datetime import datetime, timezone
from pathlib import Path

EXPECTED_VERSION = "zeroclaw 0.9.0 (6c78ba5)"
KEYCHAIN_ARGS = ("secret-tool", "lookup", "service", "hutch-s0.1", "provider", "openrouter")
KEY_ENV = "ZEROCLAW_providers__models__openrouter__default__api_key"
DEFAULT_BINARY = Path.home() / ".cargo" / "bin" / "zeroclaw"
DEFAULT_OUT_ROOT = Path.home() / ".cache" / "hutch-spike" / "s0.2"
TASK_PROMPT = (
    "Write a six-line numbered list of ways to prepare tea. "
    "One short sentence per line. Do not use tools."
)
STOP_PROMPT = "Write a 250-word story about a lighthouse keeper. Do not use tools."
REQUEST_TIMEOUT = 120.0
SHUTDOWN_TIMEOUT = 15.0


def utc_stamp() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%fZ")


def expect(condition: bool, message: str) -> None:
    if not condition:
        raise AssertionError(message)


def running(pattern: str) -> list[str]:
    result = subprocess.run(
        ["pgrep", "-af", pattern], capture_output=True, text=True, check=False
    )
    if result.returncode != 0:
        return []
    return [line for line in result.stdout.splitlines() if line.strip()]


class AcpClient:
    def __init__(self, binary: Path, env: dict[str, str], out_dir: Path):
        self.raw = (out_dir / "stdout.raw.jsonl").open("w", encoding="utf-8")
        self.trace = (out_dir / "trace.jsonl").open("w", encoding="utf-8")
        self.stderr = (out_dir / "stderr.log").open("w", encoding="utf-8")
        self.lock = threading.Lock()
        self.seq = 0
        self.next_id = 0
        self.events: queue.Queue[dict] = queue.Queue()
        self.closed = False
        self.exit_code: int | None = None
        self.process = subprocess.Popen(
            [str(binary), "acp"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            bufsize=1,
            env=env,
        )
        self.reader = threading.Thread(target=self._read_stdout, daemon=True)
        self.err_reader = threading.Thread(target=self._read_stderr, daemon=True)
        self.reader.start()
        self.err_reader.start()

    def _record(self, direction: str, message: dict | None, raw: str | None = None) -> int:
        entry: dict = {"seq": 0, "ts": utc_stamp(), "direction": direction}
        if raw is None:
            entry["message"] = message
        else:
            entry["raw"] = raw
        with self.lock:
            self.seq += 1
            entry["seq"] = self.seq
            self.trace.write(json.dumps(entry, separators=(",", ":")) + "\n")
            self.trace.flush()
            return self.seq

    def _read_stdout(self) -> None:
        assert self.process.stdout is not None
        for line in self.process.stdout:
            self.raw.write(line)
            self.raw.flush()
            stripped = line.strip()
            if not stripped:
                continue
            try:
                message = json.loads(stripped)
            except json.JSONDecodeError:
                seq = self._record("in", None, raw=stripped)
                self.events.put({"seq": seq, "ts": utc_stamp(), "message": None, "raw": stripped})
                continue
            seq = self._record("in", message)
            self.events.put({"seq": seq, "ts": utc_stamp(), "message": message})
        self.events.put({"eof": True})

    def _read_stderr(self) -> None:
        assert self.process.stderr is not None
        for line in self.process.stderr:
            self.stderr.write(line)
            self.stderr.flush()

    def send(self, method: str, params: dict) -> tuple[int, int]:
        self.next_id += 1
        message = {"jsonrpc": "2.0", "id": self.next_id, "method": method, "params": params}
        seq = self._record("out", message)
        assert self.process.stdin is not None
        self.process.stdin.write(json.dumps(message, separators=(",", ":")) + "\n")
        self.process.stdin.flush()
        return self.next_id, seq

    def next_event(self, timeout: float) -> dict:
        try:
            event = self.events.get(timeout=timeout)
        except queue.Empty:
            raise TimeoutError(f"no ACP message within {timeout:.1f}s") from None
        if event.get("eof"):
            raise ConnectionError("ACP stdout closed before the expected response")
        return event

    def wait_response(self, request_id: int, timeout: float = REQUEST_TIMEOUT, on_event=None) -> dict:
        deadline = time.monotonic() + timeout
        while True:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TimeoutError(f"no response for request {request_id}")
            event = self.next_event(remaining)
            if on_event is not None:
                on_event(event)
            message = event["message"]
            if message is not None and message.get("id") == request_id:
                return event

    def close(self) -> int:
        if self.closed:
            assert self.exit_code is not None
            return self.exit_code
        self.closed = True
        try:
            if self.process.stdin is not None and not self.process.stdin.closed:
                self.process.stdin.close()
        except BrokenPipeError:
            pass
        try:
            self.exit_code = self.process.wait(timeout=SHUTDOWN_TIMEOUT)
        except subprocess.TimeoutExpired:
            self.process.terminate()
            try:
                self.exit_code = self.process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.exit_code = self.process.wait(timeout=5)
        self.reader.join(timeout=5)
        self.err_reader.join(timeout=5)
        for handle in (self.raw, self.trace, self.stderr):
            handle.close()
        return self.exit_code


def describe(event: dict) -> str:
    message = event.get("message") or {}
    if message.get("method") != "session/update":
        return f"response id={message.get('id')}"
    update = message["params"]["update"]
    kind = update.get("sessionUpdate")
    if kind == "agent_message_chunk":
        return f"{kind} {len(update['content']['text'])} chars"
    return str(kind)


def preflight(binary: Path) -> str:
    version = subprocess.run([str(binary), "--version"], capture_output=True, text=True, check=False)
    expect(version.returncode == 0, f"{binary} --version exited {version.returncode}")
    expect(
        version.stdout.strip() == EXPECTED_VERSION,
        f"binary is {version.stdout.strip()!r}, expected {EXPECTED_VERSION!r}",
    )
    busy = running(r"zeroclaw (daemon|gateway|acp)")
    expect(not busy, "another zeroclaw process is running: " + "; ".join(busy))
    key = subprocess.run(list(KEYCHAIN_ARGS), capture_output=True, text=True, check=False)
    expect(key.returncode == 0 and bool(key.stdout.strip()), "keychain lookup failed")
    return key.stdout.strip()


def initialize(client: AcpClient) -> dict:
    request_id, _ = client.send("initialize", {"clientCapabilities": {}})
    result = client.wait_response(request_id)["message"].get("result", {})
    expect(result.get("protocolVersion") == 1, f"unexpected protocolVersion: {result}")
    expect(result.get("agentInfo", {}).get("version") == "0.9.0", f"unexpected agentInfo: {result.get('agentInfo')}")
    return result


def start_session(client: AcpClient, agent_alias: str) -> str:
    request_id, _ = client.send("session/new", {"agentAlias": agent_alias})
    result = client.wait_response(request_id)["message"].get("result", {})
    session_id = result.get("sessionId")
    expect(isinstance(session_id, str) and bool(session_id), f"session/new: {result}")
    return session_id


def stop_session(client: AcpClient, session_id: str) -> int:
    request_id, _ = client.send("session/stop", {"sessionId": session_id})
    response = client.wait_response(request_id)
    result = response["message"].get("result", {})
    expect(result.get("stopped") is True, f"session/stop: {result}")
    return response["seq"]


def run_task(client: AcpClient, session_id: str) -> dict:
    chunks: list[tuple[int, str]] = []
    notifications: list[dict] = []

    def collect(event: dict) -> None:
        message = event.get("message") or {}
        if message.get("method") != "session/update":
            return
        notifications.append(event)
        print(f"  [{event['seq']}] {describe(event)}", flush=True)
        update = message["params"]["update"]
        if update.get("sessionUpdate") == "agent_message_chunk":
            chunks.append((event["seq"], update["content"]["text"]))

    request_id, request_seq = client.send(
        "session/prompt", {"sessionId": session_id, "prompt": TASK_PROMPT}
    )
    response = client.wait_response(request_id, on_event=collect)
    result = response["message"].get("result", {})
    expect(result.get("stopReason") == "end_turn", f"task stopReason: {result}")
    expect(len(chunks) >= 2, f"task produced {len(chunks)} content chunks")
    streamed = "".join(text for _, text in chunks)
    expect(streamed == result.get("content"), "streamed chunks do not equal terminal content")
    seqs = [event["seq"] for event in notifications]
    expect(seqs == sorted(seqs), "task notifications are out of order")
    return {
        "prompt_request_seq": request_seq,
        "notifications": len(notifications),
        "chunks": len(chunks),
        "first_chunk_seq": chunks[0][0],
        "last_chunk_seq": chunks[-1][0],
        "result_seq": response["seq"],
        "stop_reason": result.get("stopReason"),
        "content_chars": len(streamed),
    }


def is_turn_cancelled(event: dict) -> bool:
    message = event.get("message") or {}
    if message.get("method") != "session/update":
        return False
    update = message.get("params", {}).get("update", {})
    return update.get("sessionUpdate") == "tool_call" and update.get("name") == "turn-cancelled"


def run_stop_test(client: AcpClient, session_id: str) -> dict:
    chunks: list[tuple[int, str]] = []
    seen: list[dict] = []
    cancel: dict = {"request_id": None, "seq": None, "chunk_seq": None}

    def collect(event: dict) -> None:
        seen.append(event)
        message = event.get("message") or {}
        if message.get("method") != "session/update":
            return
        print(f"  [{event['seq']}] {describe(event)}", flush=True)
        update = message["params"]["update"]
        if update.get("sessionUpdate") != "agent_message_chunk":
            return
        chunks.append((event["seq"], update["content"]["text"]))
        if cancel["request_id"] is None:
            cancel["chunk_seq"] = event["seq"]
            request_id, seq = client.send("session/cancel", {"sessionId": session_id})
            cancel["request_id"], cancel["seq"] = request_id, seq

    request_id, request_seq = client.send(
        "session/prompt", {"sessionId": session_id, "prompt": STOP_PROMPT}
    )
    response = client.wait_response(request_id, on_event=collect)
    result = response["message"].get("result", {})
    expect(cancel["request_id"] is not None, "run completed before a chunk could be cancelled")
    expect(result.get("stopReason") == "cancelled", f"stopped run stopReason: {result}")
    cancelled = [event for event in seen if is_turn_cancelled(event)]
    expect(len(cancelled) == 1, f"expected one turn-cancelled event, saw {len(cancelled)}")
    cancel_ack = next(
        event
        for event in seen
        if (event.get("message") or {}).get("id") == cancel["request_id"]
    )
    expect(cancel["chunk_seq"] < cancel["seq"], "cancel was not sent after the first chunk")
    expect(cancel["seq"] < cancelled[0]["seq"], "cancel request does not precede its notification")
    expect(cancelled[0]["seq"] < response["seq"], "turn-cancelled did not precede the result")
    before_cancel = [text for seq, text in chunks if seq < cancel["seq"]]
    return {
        "prompt_request_seq": request_seq,
        "first_chunk_seq": cancel["chunk_seq"],
        "cancel_seq": cancel["seq"],
        "cancel_ack_seq": cancel_ack["seq"],
        "turn_cancelled_seq": cancelled[0]["seq"],
        "result_seq": response["seq"],
        "stop_reason": result.get("stopReason"),
        "chunks_observed": len(chunks),
        "chunks_before_cancel": len(before_cancel),
        "chars_before_cancel": len("".join(before_cancel)),
        "content_chars_until_stop": len("".join(text for _, text in chunks)),
    }


def scan_for_key(out_dir: Path, key: str) -> None:
    needle = key.encode()
    for path in sorted(out_dir.glob("*")):
        expect(needle not in path.read_bytes(), f"key material found in {path.name}")


def main() -> int:
    parser = argparse.ArgumentParser(description="S0.2 ACP external drive test")
    parser.add_argument("--binary", type=Path, default=DEFAULT_BINARY)
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT_ROOT)
    args = parser.parse_args()

    try:
        key = preflight(args.binary)
    except (AssertionError, OSError) as exc:
        print(f"S0.2 FAIL: {exc}")
        return 1

    stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    out_dir = args.out / f"run-{stamp}-{os.getpid()}"
    out_dir.mkdir(parents=True, exist_ok=False)
    env = os.environ.copy()
    env[KEY_ENV] = key
    started = time.monotonic()
    client = AcpClient(args.binary, env, out_dir)
    summary: dict = {
        "surface": "acp",
        "binary": str(args.binary),
        "expected_version": EXPECTED_VERSION,
        "task_prompt": TASK_PROMPT,
        "stop_prompt": STOP_PROMPT,
        "started": utc_stamp(),
    }
    try:
        summary["initialize"] = initialize(client)
        task_session = start_session(client, "default")
        summary["task"] = run_task(client, task_session)
        summary["task"]["session_stop_seq"] = stop_session(client, task_session)

        stop_test_session = start_session(client, "default")
        summary["stop_test"] = run_stop_test(client, stop_test_session)
        summary["stop_test"]["session_stop_seq"] = stop_session(client, stop_test_session)

        summary["acp_exit_code"] = client.close()
        expect(summary["acp_exit_code"] == 0, f"ACP exited with {summary['acp_exit_code']}")
        leftovers = running(r"zeroclaw (daemon|gateway|acp)")
        expect(not leftovers, "unmanaged zeroclaw process remains: " + "; ".join(leftovers))
        scan_for_key(out_dir, key)
    except BaseException as exc:
        summary["error"] = f"{type(exc).__name__}: {exc}"
        try:
            summary["acp_exit_code"] = client.close()
        except OSError as close_exc:
            summary["close_error"] = str(close_exc)
        (out_dir / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
        print(f"S0.2 FAIL: {exc}")
        print(f"artifacts: {out_dir}")
        return 1

    summary["elapsed_seconds"] = round(time.monotonic() - started, 2)
    summary["artifacts"] = str(out_dir)
    (out_dir / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
    task, stop = summary["task"], summary["stop_test"]
    print("S0.2 PASS: ACP start, stream and stop")
    print(
        f"  task: {task['chunks']} chunks across {task['notifications']} stream events, "
        f"stopReason={task['stop_reason']}"
    )
    print(
        f"  stop: cancel seq {stop['cancel_seq']} after chunk seq {stop['first_chunk_seq']}; "
        f"turn-cancelled seq {stop['turn_cancelled_seq']}; result stopReason={stop['stop_reason']}"
    )
    print(f"  artifacts: {out_dir}")
    print(f"  acp exit: {summary['acp_exit_code']}; daemon: not running")
    return 0


if __name__ == "__main__":
    sys.exit(main())
