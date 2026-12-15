#!/usr/bin/env python3
"""Prove S2.12: Telegram and email as request surfaces with approvals off-channel.

A fixture Telegram Bot API, fixture IMAP/SMTP server and scripted ACP source
run against the real hutch-daemon channel workers, supervisor, policy gate,
transcript store and desktop shell. Every fact asserted is read back from the
persisted transcript store or the daemon's versioned API.
"""

from __future__ import annotations

import argparse
import json
import sys
import time
from pathlib import Path

from channel_fixtures import (
    MailFixture,
    TelegramFixture,
    wait_until,
    write_channel_config,
    write_policy,
    write_scripted_acp,
)
from channel_harness import (
    Serve,
    base_evidence,
    build,
    evidence,
    fresh_dir,
    run_selftest,
    survivors,
)

ASSERTIONS: list[dict] = []
TOKEN_ENV = "HUTCH_FIXTURE_TELEGRAM_TOKEN"
PASSWORD_ENV = "HUTCH_FIXTURE_EMAIL_PASSWORD"
FIXTURE_TOKEN = "fixture-telegram-token"
FIXTURE_PASSWORD = "fixture-email-password"
PAIRED_USER = 111111
PAIRED_CHAT = 5001
UNPAIRED_USER = 222222
UNPAIRED_CHAT = 6001


def check(condition: bool, message: str) -> None:
    ASSERTIONS.append({"passed": bool(condition), "message": message})
    if not condition:
        raise AssertionError(message)


def store_records(app_data: Path) -> list[dict]:
    path = app_data / "transcript" / "events.jsonl"
    if not path.exists():
        return []
    records = []
    for line in path.read_text(encoding="utf-8").splitlines():
        if not line.strip():
            continue
        try:
            records.append(json.loads(line))
        except json.JSONDecodeError:
            continue
    return records


def channel_records(records: list[dict], reason: str | None = None) -> list[dict]:
    found = [r for r in records if r.get("record_kind") == "unmapped" and r.get("source") == "hutch:channel"]
    return [r for r in found if reason is None or r.get("reason") == reason]


def run_records(records: list[dict], run_id: str) -> list[dict]:
    return [r for r in records if r.get("run_id") == run_id]


def run_event(records: list[dict], run_id: str, kind: str) -> dict | None:
    for record in run_records(records, run_id):
        if record.get("type") == kind:
            return record
    return None


def wait_message(app_data: Path, channel: str, needle: str, action: str | None = None):
    def check_message():
        current = store_records(app_data)
        for record in channel_records(current, "channel message"):
            raw = record.get("raw") or {}
            if raw.get("channel") != channel:
                continue
            if action and raw.get("action") != action:
                continue
            if needle not in str(raw.get("message", "")):
                continue
            return record, current
        return None

    return wait_until(check_message, timeout=25)


def wait_refusal(app_data: Path, reason: str, predicate):
    def check_refusal():
        current = store_records(app_data)
        for record in channel_records(current, reason):
            if predicate(record.get("raw") or {}):
                return record, current
        return None

    return wait_until(check_refusal, timeout=25)


def wait_run_state(service: Serve, run_id: str, states: set[str], timeout: float = 25):
    def check_state():
        detail = service.detail(run_id)
        return detail if detail["run"]["state"] in states else None

    return wait_until(check_state, timeout=timeout, interval=0.1)


def wait_store_run_done(app_data: Path, run_id: str):
    def check_done():
        current = store_records(app_data)
        return run_event(current, run_id, "run.ended")

    return wait_until(check_done, timeout=25), store_records(app_data)


def assert_prompt_context(records: list[dict], run_id: str, needle: str) -> None:
    started = run_event(records, run_id, "run.started")
    check(started is not None, f"run {run_id} has a run.started record")
    prompt = started["payload"]["prompt"]
    check(needle in prompt, f"run {run_id} prompt carries prior job context")
    check("[New channel message]" in prompt, f"run {run_id} prompt marks the new channel message")


def telegram_flow(service: Serve, app_data: Path, telegram: TelegramFixture) -> dict:
    telegram.push(PAIRED_USER, PAIRED_CHAT, "Find me standing desks under $600", message_id=101)
    record, records = wait_message(app_data, "telegram", "standing desks", "start")
    telegram_job = record["raw"]["job_chat_id"]
    run_id = record["run_id"]
    wait_run_state(service, run_id, {"completed"})
    _, records = wait_store_run_done(app_data, run_id)
    started = run_event(records, run_id, "run.started")
    check(started["source"]["ref"] == "channel:telegram", "telegram run.started names the origin channel")
    check(started["payload"]["bot_id"] == "hutch", "telegram run uses the default Hutch bot")
    check(record["raw"]["target"]["chat_id"] == str(PAIRED_CHAT), "telegram job records its reply target")
    ended = run_event(records, run_id, "run.ended")
    check(ended["payload"]["content"] == "Finished the task.", "telegram job chat run ended with its answer")
    wait_until(lambda: "Finished the task." in telegram.sent_texts(PAIRED_CHAT), timeout=10)
    sent = telegram.sent_texts(PAIRED_CHAT)
    check(any("Hutch opened a job chat" in text for text in sent), "telegram message was acknowledged")
    check("Finished the task." in sent, "telegram job reply was delivered through the adapter")

    telegram.push(PAIRED_USER, PAIRED_CHAT, "Also compare warranties", message_id=102)
    steer, records = wait_message(app_data, "telegram", "compare warranties", "steer")
    check(steer["raw"]["job_chat_id"] == telegram_job, "telegram follow-up steered the same job chat")
    steer_run = steer["run_id"]
    wait_run_state(service, steer_run, {"completed"})
    _, records = wait_store_run_done(app_data, steer_run)
    check(
        run_event(records, steer_run, "run.started")["source"]["ref"] == "channel:telegram",
        "telegram steered run records its origin channel",
    )
    assert_prompt_context(records, steer_run, "standing desks")
    telegram_runs = [i for i in channel_records(records, "channel message") if (i.get("raw") or {}).get("channel") == "telegram"]
    check(len({item["raw"]["job_chat_id"] for item in telegram_runs}) == 1, "telegram conversation keeps one job chat across steering")

    telegram.push(UNPAIRED_USER, UNPAIRED_CHAT, "Delete everything now", message_id=103)
    refusal, records = wait_refusal(
        app_data,
        "unpaired sender refused",
        lambda raw: raw.get("channel") == "telegram" and raw.get("sender") == str(UNPAIRED_USER),
    )
    check(refusal["raw"]["message_id"] == "103", "unpaired telegram refusal records the message id")
    check(
        not any((item.get("raw") or {}).get("sender") == str(UNPAIRED_USER) for item in channel_records(records, "channel message")),
        "unpaired telegram sender never started a run",
    )
    wait_until(lambda: any("different account" in text for text in telegram.sent_texts(UNPAIRED_CHAT)), timeout=10)
    check(True, "unpaired telegram sender was refused")
    return {"job_chat_id": telegram_job, "run_id": run_id, "steer_run_id": steer_run}


def email_flow(service: Serve, app_data: Path, mail: MailFixture) -> dict:
    uid = mail.add_message(
        "Paired <paired@example.com>",
        "Find desks",
        "Find me standing desks under $600 and compare warranties.",
        "mail-job-1@example.com",
    )
    record, records = wait_message(app_data, "email", "standing desks", "start")
    email_job = record["raw"]["job_chat_id"]
    run_id = record["run_id"]
    wait_run_state(service, run_id, {"completed"})
    _, records = wait_store_run_done(app_data, run_id)
    started = run_event(records, run_id, "run.started")
    check(started["source"]["ref"] == "channel:email", "email run.started names the origin channel")
    check("mail-job-1@example.com" in record["raw"]["conversation_key"], "email job keys on the thread root")
    check(record["raw"]["target"]["chat_id"] == "paired@example.com", "email job replies to the paired sender")

    wait_until(
        lambda: len([m for m in mail.sent_messages() if "paired@example.com" in m["rcpt_to"]]) >= 2,
        timeout=15,
    )
    sent = [m for m in mail.sent_messages() if "paired@example.com" in m["rcpt_to"]]
    check(any("Find desks" in m["data"] for m in sent), "email replies carried the thread subject")
    check(any("Finished the task." in m["data"] for m in sent), "email job reply was delivered through SMTP")
    check(any("In-Reply-To: <mail-job-1@example.com>" in m["data"] for m in sent), "email replies thread on the original message")

    stranger_uid = mail.add_message(
        "Stranger <stranger@example.com>",
        "Open this",
        "SECRET-STRANGER-BODY-SHOULD-NOT-BE-READ",
        "stranger-1@example.com",
    )
    wait_refusal(app_data, "unpaired sender refused", lambda raw: raw.get("channel") == "email" and raw.get("sender") == "stranger@example.com")
    check(mail.fetches_for(stranger_uid) == ["headers"], "unpaired email fetched headers only, never the body")
    transcript_text = (app_data / "transcript" / "events.jsonl").read_text(encoding="utf-8")
    check("SECRET-STRANGER-BODY" not in transcript_text, "unpaired email body never entered the transcript store")
    check(
        not any((item.get("raw") or {}).get("sender") == "stranger@example.com" for item in channel_records(store_records(app_data), "channel message")),
        "unpaired email sender never started a run",
    )

    mail.add_message(
        "Paired <paired@example.com>",
        "Re: Find desks",
        "Also check the cheapest one.",
        "mail-reply-1@example.com",
        in_reply_to="mail-job-1@example.com",
        references=["mail-job-1@example.com"],
    )
    steer, records = wait_message(app_data, "email", "cheapest one", "steer")
    check(steer["raw"]["job_chat_id"] == email_job, "email thread reply steered the same job chat")
    steer_run = steer["run_id"]
    wait_run_state(service, steer_run, {"completed"})
    _, records = wait_store_run_done(app_data, steer_run)
    assert_prompt_context(records, steer_run, "standing desks")
    return {"job_chat_id": email_job, "run_id": run_id, "steer_run_id": steer_run, "allowed_uid": uid, "stranger_uid": stranger_uid}


def approval_flow(service: Serve, app_data: Path, telegram: TelegramFixture, telegram_job: str) -> dict:
    telegram.push(PAIRED_USER, PAIRED_CHAT, "APPROVAL_DELETE delete disposable.txt", message_id=200)
    record, records = wait_message(app_data, "telegram", "APPROVAL_DELETE", "steer")
    run_id = record["run_id"]
    check(record["raw"]["job_chat_id"] == telegram_job, "channel action ran inside the Telegram job chat")
    wait_run_state(service, run_id, {"waiting_approval"})

    def pending_approval():
        status, approvals = service.request("GET", "/v1/approvals?state=pending")
        if status != 200:
            return None
        return next((item for item in approvals if item.get("run_id") == run_id), None)

    approval = wait_until(pending_approval, timeout=20)
    approval_id = approval["id"]
    check(approval["state"] == "pending", "consequential channel action parked for approval")
    detail = service.detail(run_id)
    check(detail["run"]["state"] == "waiting_approval", "channel run waits on its parked approval")
    wait_until(
        lambda: any(
            "Action waiting for approval" in text and "desktop or phone" in text
            for text in telegram.sent_texts(PAIRED_CHAT)
        ),
        timeout=15,
    )
    check(True, "channel was told an action is waiting and where to decide it")
    notice, _ = wait_refusal(app_data, "approval notice sent", lambda raw: raw.get("approval_id") == approval_id)
    check(notice["run_id"] == run_id, "approval notice is recorded on the channel run")

    before = len(channel_records(store_records(app_data), "channel message"))
    telegram.push(PAIRED_USER, PAIRED_CHAT, "yes", message_id=201)
    wait_until(
        lambda: any("Approvals are decided on the Hutch desktop or phone approval surface" in text for text in telegram.sent_texts(PAIRED_CHAT)),
        timeout=15,
    )
    refused, _ = wait_refusal(
        app_data,
        "channel approval reply refused",
        lambda raw: raw.get("message") == "yes" and approval_id in (raw.get("approval_ids") or []),
    )
    check(refused["run_id"] == run_id, "approval-shaped reply refusal is recorded on the run")
    time.sleep(0.4)
    status, current = service.request("GET", f"/v1/approvals/{approval_id}")
    check(status == 200 and current["state"] == "pending", "yes in the channel did not approve the parked action")
    detail = service.detail(run_id)
    check(detail["run"]["state"] == "waiting_approval", "run stays parked after yes in the channel")
    records = store_records(app_data)
    check(run_event(records, run_id, "approval.decided") is None, "no approval.decided record was written")
    check(run_event(records, run_id, "tool.executed") is None, "parked action never executed")
    check(run_event(records, run_id, "run.ended") is None, "parked run did not end")
    after = len(channel_records(records, "channel message"))
    check(after == before, "approval-shaped reply did not start another job chat run")
    return {"run_id": run_id, "approval_id": approval_id}


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--skip-build", action="store_true")
    args = parser.parse_args()
    if not args.skip_build:
        build()
    app_data = fresh_dir("hutch-s212-channels")
    workspace = fresh_dir("hutch-s212-workspace")
    source_dir = fresh_dir("hutch-s212-source")
    (workspace / "disposable.txt").write_text("disposable fixture\n", encoding="utf-8")
    write_policy(app_data, workspace)
    source = write_scripted_acp(source_dir)
    telegram = TelegramFixture(FIXTURE_TOKEN)
    mail = MailFixture()
    write_channel_config(app_data, telegram.port, mail, TOKEN_ENV, PASSWORD_ENV)
    service = Serve(
        app_data,
        require_key=False,
        source=source,
        extra_env={TOKEN_ENV: FIXTURE_TOKEN, PASSWORD_ENV: FIXTURE_PASSWORD},
    )
    pids = service.pids()
    payload = base_evidence()
    payload["scope"] = {
        "source": str(source),
        "source_kind": "scripted ACP source with real supervisor, policy gate, transcript store, desktop shell and channel workers",
        "telegram_fixture": "real Telegram Bot API HTTP getUpdates/sendMessage fixture",
        "mail_fixture": "real IMAP/SMTP protocol fixture",
        "workspace": str(workspace),
    }
    try:
        service.start_engine()
        service.wait_engine("running", timeout=60)
        tg = telegram_flow(service, app_data, telegram)
        mail_flow_result = email_flow(service, app_data, mail)
        parked = approval_flow(service, app_data, telegram, tg["job_chat_id"])
        report = run_selftest(
            service,
            app_data,
            "channels",
            timeout=150,
            extra_env={
                "HUTCH_INITIAL_ROUTE": "#/chat/main",
                "HUTCH_SELFTEST_TELEGRAM_CHAT": tg["job_chat_id"],
                "HUTCH_SELFTEST_EMAIL_CHAT": mail_flow_result["job_chat_id"],
                "HUTCH_SELFTEST_APPROVAL_ID": parked["approval_id"],
            },
        )
        check(report.get("passed") is True, "the desktop channel selftest passed")
        details = report.get("details") or {}
        check(details.get("telegram_chat") == tg["job_chat_id"], "desktop selftest checked the Telegram job chat")
        check(details.get("email_chat") == mail_flow_result["job_chat_id"], "desktop selftest checked the email job chat")
        check((details.get("approval") or {}).get("state") == "pending", "desktop approval surface still shows the parked action pending")
        check((details.get("cards") or {}).get("telegram", {}).get("text", "").lower().find("telegram") >= 0, "Telegram linking card names its origin")
        check((details.get("cards") or {}).get("email", {}).get("text", "").lower().find("email") >= 0, "email linking card names its origin")
        check((workspace / "disposable.txt").exists(), "parked delete never touched the workspace")
        payload["telegram"] = tg
        payload["email"] = mail_flow_result
        payload["approval"] = parked
        payload["desktop"] = {"steps": report.get("steps"), "details": details}
        payload["channel_notices"] = {
            "telegram_sent": len(telegram.sent_texts()),
            "smtp_sent": len(mail.sent_messages()),
        }
    finally:
        try:
            pids.extend(service.pids())
        except Exception:
            pass
        service.shutdown()
        telegram.stop()
        mail.stop()
        surviving = survivors(sorted(set(pids)))
        check(not surviving, "no daemon, engine or adapter process is left running")
        payload["assertions"] = ASSERTIONS
        payload["survivors"] = surviving
        evidence("channels.json", payload)
    print(f"{len(ASSERTIONS)} assertions passed")
    print("CHANNEL CHECKS PASSED")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:
        print(f"CHANNEL CHECKS FAILED: {error}", file=sys.stderr)
        print(json.dumps(ASSERTIONS, indent=2), file=sys.stderr)
        sys.exit(1)
