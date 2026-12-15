#!/usr/bin/env python3
"""Drive hutch-tui through a PTY and snapshot real terminal frames."""
from __future__ import annotations

import argparse
import codecs
import fcntl
import os
import pty
import select
import signal
import struct
import subprocess
import sys
import termios
import time


class Terminal:
    def __init__(self, rows: int, cols: int):
        self.rows = rows
        self.cols = cols
        self.grid = [[" "] * cols for _ in range(rows)]
        self.row = 0
        self.col = 0
        self.pending = ""

    def resize(self, rows: int, cols: int):
        self.rows = rows
        self.cols = cols
        self.grid = [[" "] * cols for _ in range(rows)]
        self.row = 0
        self.col = 0

    def feed(self, text: str):
        data = self.pending + text
        self.pending = ""
        i = 0
        while i < len(data):
            ch = data[i]
            if ch == "\x1b":
                j = i + 1
                if j >= len(data):
                    self.pending = data[i:]
                    return
                if data[j] == "[":
                    j += 1
                    while j < len(data) and not ("@" <= data[j] <= "~"):
                        j += 1
                    if j >= len(data):
                        self.pending = data[i:]
                        return
                    self.csi(data[i + 2 : j], data[j])
                    i = j + 1
                    continue
                if j < len(data) and data[j] == "]":
                    end = data.find("\x07", j)
                    if end < 0:
                        self.pending = data[i:]
                        return
                    i = end + 1
                    continue
                i += 1
                continue
            if ch == "\r":
                self.col = 0
            elif ch == "\n":
                self.row = min(self.rows - 1, self.row + 1)
            elif ch >= " " and ch != "\x7f":
                if 0 <= self.row < self.rows and 0 <= self.col < self.cols:
                    self.grid[self.row][self.col] = ch
                self.col += 1
            i += 1

    def csi(self, params: str, final: str):
        if final == "H":
            parts = params.split(";") if params else ["1", "1"]
            row = int(parts[0] or "1") - 1
            col = int(parts[1] or "1") - 1 if len(parts) > 1 else 0
            self.row = max(0, min(self.rows - 1, row))
            self.col = max(0, min(self.cols - 1, col))
        elif final == "J":
            if params in ("", "2"):
                self.grid = [[" "] * self.cols for _ in range(self.rows)]
        elif final == "K":
            for col in range(self.col, self.cols):
                self.grid[self.row][col] = " "

    def lines(self) -> list[str]:
        return ["".join(row).rstrip() for row in self.grid]

    def text(self) -> str:
        return "\n".join(self.lines())


class Session:
    def __init__(self, argv: list[str], env: dict[str, str], rows: int = 40, cols: int = 120, cwd: str | None = None):
        self.master, slave = pty.openpty()
        self.set_size(rows, cols)
        self.term = Terminal(rows, cols)
        self.decoder = codecs.getincrementaldecoder("utf-8")("replace")
        self.raw = bytearray()
        slave_fd = slave

        def _attach_ctty():
            os.setsid()
            fcntl.ioctl(slave_fd, termios.TIOCSCTTY, 0)

        self.spawn_ms = int(time.time() * 1000)
        self.proc = subprocess.Popen(
            argv,
            stdin=slave,
            stdout=slave,
            stderr=slave,
            env=env,
            cwd=cwd,
            close_fds=True,
            preexec_fn=_attach_ctty,
        )
        os.close(slave)
        fcntl.fcntl(self.master, fcntl.F_SETFL, os.O_NONBLOCK)
        self.exit_code = None

    def set_size(self, rows: int, cols: int):
        fcntl.ioctl(self.master, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))

    def resize(self, rows: int, cols: int):
        self.set_size(rows, cols)
        self.term.resize(rows, cols)

    def pump(self, timeout: float = 0.2) -> bool:
        deadline = time.time() + timeout
        got = False
        while True:
            remaining = deadline - time.time()
            if remaining <= 0:
                break
            readable, _, _ = select.select([self.master], [], [], remaining)
            if not readable:
                break
            try:
                chunk = os.read(self.master, 65536)
            except OSError:
                break
            if not chunk:
                break
            got = True
            self.raw.extend(chunk)
            self.term.feed(self.decoder.decode(chunk))
        if self.exit_code is None:
            self.exit_code = self.proc.poll()
        return got

    def send(self, data: str | bytes):
        if isinstance(data, str):
            data = data.encode()
        os.write(self.master, data)

    def wait_for(self, predicate, timeout: float = 15.0) -> bool:
        deadline = time.time() + timeout
        while time.time() < deadline:
            self.pump(0.1)
            if self.exit_code is not None:
                return predicate(self.term.text())
            if predicate(self.term.text()):
                return True
        return predicate(self.term.text())

    def close(self):
        if self.proc.poll() is None:
            try:
                os.killpg(self.proc.pid, signal.SIGTERM)
            except OSError:
                self.proc.terminate()
            try:
                self.proc.wait(timeout=2)
            except subprocess.TimeoutExpired:
                os.killpg(self.proc.pid, signal.SIGKILL)
                self.proc.wait(timeout=2)
        try:
            os.close(self.master)
        except OSError:
            pass


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--app-data", required=True)
    parser.add_argument("--tui", required=True)
    parser.add_argument("--daemon", required=True)
    parser.add_argument("--run-prompt")
    parser.add_argument("--out", required=True)
    parser.add_argument("--cols", type=int, default=120)
    parser.add_argument("--rows", type=int, default=40)
    args = parser.parse_args()

    env = os.environ.copy()
    env.pop("HUTCH_DAEMON_URL", None)
    env.pop("HUTCH_CHANNEL_TOKEN", None)
    env.update(
        {
            "HUTCH_APP_DATA": args.app_data,
            "HUTCH_DAEMON_BIN": args.daemon,
            "HUTCH_TUI_TIMING_LOG": args.out + ".timing",
            "TERM": "xterm-256color",
            "COLORTERM": "truecolor",
        }
    )
    session = Session(
        [args.tui, "--app-data", args.app_data],
        env,
        rows=args.rows,
        cols=args.cols,
    )
    try:
        start_ok = session.wait_for(lambda text: "your assistant" in text or "daemon unavailable" in text, 20)
        with open(args.out + ".start.txt", "w") as handle:
            handle.write(session.term.text())
        print("start_ok=" + str(start_ok))
        print("start_text=" + repr(session.term.text()[:400]))
        if "start engine" in session.term.text():
            session.send("\r")
            session.wait_for(lambda text: "daemon connected" in text, 40)
            with open(args.out + ".connected.txt", "w") as handle:
                handle.write(session.term.text())
            print("connected=" + str("daemon connected" in session.term.text()))
        if args.run_prompt:
            session.send(args.run_prompt)
            session.send("\r")
            session.wait_for(lambda text: "working" in text or "send failed" in text, 15)
            with open(args.out + ".run.txt", "w") as handle:
                handle.write(session.term.text())
            print("run_text=" + repr(session.term.text()[:500]))
    finally:
        session.close()


if __name__ == "__main__":
    main()
