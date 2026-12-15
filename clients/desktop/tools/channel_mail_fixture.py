#!/usr/bin/env python3
"""Fixture IMAP and SMTP servers speaking the real wire protocols."""

from __future__ import annotations

import base64
import socket
import threading


class MailFixture:
    def __init__(self):
        self.lock = threading.Lock()
        self.messages: list[dict] = []
        self.fetches: list[dict] = []
        self.sent: list[dict] = []
        self.next_uid = 1
        self.imap_sock = self._listen()
        self.smtp_sock = self._listen()
        self.imap_port = self.imap_sock.getsockname()[1]
        self.smtp_port = self.smtp_sock.getsockname()[1]
        threading.Thread(target=self._accept, args=(self.imap_sock, self._imap), daemon=True).start()
        threading.Thread(target=self._accept, args=(self.smtp_sock, self._smtp), daemon=True).start()

    @staticmethod
    def _listen() -> socket.socket:
        sock = socket.socket()
        sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        sock.bind(("127.0.0.1", 0))
        sock.listen(16)
        return sock

    def _accept(self, sock: socket.socket, handler) -> None:
        while True:
            try:
                conn, _ = sock.accept()
            except OSError:
                return
            threading.Thread(target=handler, args=(conn,), daemon=True).start()

    def add_message(self, sender: str, subject: str, body: str, message_id: str,
                    in_reply_to: str | None = None, references: list[str] | None = None) -> int:
        headers = [
            f"From: {sender}",
            "To: paired@example.com",
            f"Subject: {subject}",
            f"Message-ID: <{message_id}>",
            "Date: Tue, 15 Dec 2026 10:00:00 +0000",
            "MIME-Version: 1.0",
            "Content-Type: text/plain; charset=utf-8",
        ]
        if in_reply_to:
            headers.append(f"In-Reply-To: <{in_reply_to}>")
        if references:
            headers.append("References: " + " ".join(f"<{item}>" for item in references))
        raw = ("\r\n".join(headers) + "\r\n\r\n" + body).encode("utf-8")
        header_block = ("\r\n".join(headers) + "\r\n\r\n").encode("utf-8")
        with self.lock:
            uid = self.next_uid
            self.next_uid += 1
            self.messages.append({"uid": uid, "raw": raw, "headers": header_block})
            return uid

    def _imap(self, conn: socket.socket) -> None:
        conn.settimeout(5)
        reader = conn.makefile("rb")
        conn.sendall(b"* OK fixture IMAP ready\r\n")
        try:
            while True:
                line = reader.readline()
                if not line:
                    return
                text = line.decode("utf-8", errors="replace").strip()
                if not text:
                    continue
                tag, _, command = text.partition(" ")
                upper = command.upper()
                if upper.startswith("CAPABILITY"):
                    conn.sendall(b"* CAPABILITY IMAP4rev1\r\n" + tag.encode() + b" OK done\r\n")
                elif upper.startswith("LOGIN"):
                    conn.sendall(tag.encode() + b" OK LOGIN done\r\n")
                elif upper.startswith("SELECT") or upper.startswith("EXAMINE"):
                    with self.lock:
                        count = len(self.messages)
                        next_uid = self.next_uid
                    conn.sendall(
                        f"* {count} EXISTS\r\n* OK [UIDVALIDITY 1] ok\r\n"
                        f"* OK [UIDNEXT {next_uid}] ok\r\n".encode() + tag.encode() + b" OK SELECT done\r\n"
                    )
                elif upper.startswith("UID SEARCH"):
                    with self.lock:
                        uids = [item["uid"] for item in self.messages]
                    listing = " ".join(str(uid) for uid in uids)
                    conn.sendall(f"* SEARCH {listing}\r\n".encode() + tag.encode() + b" OK SEARCH done\r\n")
                elif upper.startswith("UID FETCH"):
                    self._imap_fetch(conn, tag, command)
                elif upper.startswith("UID STORE") or upper.startswith("NOOP"):
                    conn.sendall(tag.encode() + b" OK done\r\n")
                elif upper.startswith("LOGOUT"):
                    conn.sendall(b"* BYE bye\r\n" + tag.encode() + b" OK LOGOUT done\r\n")
                    return
                else:
                    conn.sendall(tag.encode() + b" OK done\r\n")
        finally:
            try:
                reader.close()
                conn.close()
            except OSError:
                pass

    def _imap_fetch(self, conn: socket.socket, tag: str, command: str) -> None:
        parts = command.split()
        try:
            uid = int(parts[2])
        except (IndexError, ValueError):
            conn.sendall(tag.encode() + b" BAD fetch\r\n")
            return
        headers_only = "HEADER.FIELDS" in command.upper()
        with self.lock:
            self.fetches.append({"uid": uid, "kind": "headers" if headers_only else "full"})
            message = next((item for item in self.messages if item["uid"] == uid), None)
        if message is None:
            conn.sendall(f"* 0 FETCH (UID {uid} BODY[] {{0}}\r\n)\r\n".encode() + tag.encode() + b" OK FETCH done\r\n")
            return
        data = message["headers"] if headers_only else message["raw"]
        response = (
            f"* 1 FETCH (UID {uid} BODY[] {{{len(data)}}}\r\n".encode("ascii")
            + data
            + b")\r\n"
            + tag.encode()
            + b" OK FETCH done\r\n"
        )
        conn.sendall(response)

    def _smtp(self, conn: socket.socket) -> None:
        conn.settimeout(5)
        reader = conn.makefile("rb")
        conn.sendall(b"220 fixture SMTP ready\r\n")
        auth_seen = False
        mail_from = ""
        rcpt_to: list[str] = []
        try:
            while True:
                line = reader.readline()
                if not line:
                    return
                text = line.decode("utf-8", errors="replace").strip()
                upper = text.upper()
                if upper.startswith("EHLO") or upper.startswith("HELO"):
                    conn.sendall(b"250-fixture\r\n250 AUTH PLAIN LOGIN\r\n")
                elif upper.startswith("AUTH PLAIN"):
                    if len(text.split()) == 2:
                        conn.sendall(b"334 \r\n")
                        challenge = reader.readline().strip()
                        base64.b64decode(challenge)
                    auth_seen = True
                    conn.sendall(b"235 ok\r\n")
                elif upper.startswith("AUTH"):
                    auth_seen = True
                    conn.sendall(b"235 ok\r\n")
                elif upper.startswith("MAIL FROM"):
                    mail_from = text.split(":", 1)[1].strip().strip("<>")
                    conn.sendall(b"250 OK\r\n")
                elif upper.startswith("RCPT TO"):
                    rcpt_to.append(text.split(":", 1)[1].strip().strip("<>"))
                    conn.sendall(b"250 OK\r\n")
                elif upper == "DATA":
                    conn.sendall(b"354 end with <CRLF>.<CRLF>\r\n")
                    lines = []
                    while True:
                        chunk = reader.readline()
                        if not chunk or chunk in (b".\r\n", b".\n"):
                            break
                        lines.append(chunk)
                    with self.lock:
                        self.sent.append({
                            "mail_from": mail_from,
                            "rcpt_to": list(rcpt_to),
                            "data": b"".join(lines).decode("utf-8", errors="replace"),
                            "auth_seen": auth_seen,
                        })
                    conn.sendall(b"250 OK queued\r\n")
                elif upper == "QUIT":
                    conn.sendall(b"221 Bye\r\n")
                    return
                else:
                    conn.sendall(b"250 OK\r\n")
        finally:
            try:
                reader.close()
                conn.close()
            except OSError:
                pass

    def fetches_for(self, uid: int) -> list[str]:
        with self.lock:
            return [item["kind"] for item in self.fetches if item["uid"] == uid]

    def sent_messages(self) -> list[dict]:
        with self.lock:
            return list(self.sent)

    def stop(self) -> None:
        for sock in (self.imap_sock, self.smtp_sock):
            try:
                sock.close()
            except OSError:
                pass
