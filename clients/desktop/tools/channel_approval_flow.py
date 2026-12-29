"""Telegram inline approval callbacks against the real daemon workers."""

from __future__ import annotations

import time
from pathlib import Path

from channel_flow_support import (
    PAIRED_CHAT,
    PAIRED_USER,
    UNPAIRED_CHAT,
    UNPAIRED_USER,
    channel_records,
    run_records,
    store_records,
    wait_message,
    wait_refusal,
    wait_run_state,
)
from channel_fixtures import TelegramFixture, wait_until
from channel_harness import Serve


def wait_approval(service: Serve, approval_id: str, wanted: str, timeout: float = 25):
    def check_state():
        status, current = service.request("GET", f"/v1/approvals/{approval_id}")
        return current if status == 200 and current.get("state") == wanted else None

    return wait_until(check_state, timeout=timeout)


def wait_prompt(telegram: TelegramFixture, count: int, timeout: float = 25):
    def check_prompt():
        prompts = telegram.approval_prompts(PAIRED_CHAT)
        return prompts[count - 1] if len(prompts) >= count else None

    return wait_until(check_prompt, timeout=timeout)


def wait_edit(telegram: TelegramFixture, message_id: int, needle: str, timeout: float = 15):
    return wait_until(
        lambda: next(
            (
                edit
                for edit in telegram.edits
                if edit.get("message_id") == message_id and needle in str(edit.get("text", ""))
            ),
            None,
        ),
        timeout=timeout,
    )


def start_parked(service: Serve, app_data: Path, telegram: TelegramFixture, text: str, message_id: int, prompt_count: int):
    telegram.push(PAIRED_USER, PAIRED_CHAT, text, message_id=message_id)
    record, _ = wait_message(app_data, "telegram", text, "steer")
    run_id = record["run_id"]
    wait_run_state(service, run_id, {"waiting_approval"})
    approval = wait_until(
        lambda: next(
            (
                item
                for item in (service.request("GET", "/v1/approvals?state=pending")[1] or [])
                if item.get("run_id") == run_id
            ),
            None,
        ),
        timeout=20,
    )
    prompt = wait_prompt(telegram, prompt_count)
    return run_id, approval, prompt


def approval_flow(service: Serve, app_data: Path, telegram: TelegramFixture, telegram_job: str, check) -> dict:
    run_id, approval, prompt = start_parked(
        service, app_data, telegram, "APPROVAL_DELETE approve loop", 200, 1
    )
    approval_id = approval["id"]
    record, _ = wait_message(app_data, "telegram", "APPROVAL_DELETE approve loop", "steer")
    check(record["raw"]["job_chat_id"] == telegram_job, "channel action ran inside the Telegram job chat")
    check(approval["state"] == "pending", "consequential channel action parked for approval")
    detail = service.detail(run_id)
    check(detail["run"]["state"] == "waiting_approval", "channel run waits on its parked approval")
    prompt_text = prompt["text"]
    check("Waiting on you" in prompt_text and "One-time decision only" in prompt_text,
          "inline approval prompt carries status and one-time rule")
    check("desktop or phone" not in prompt_text, "inline prompt does not direct the person away from Telegram")
    buttons = [b.get("text") for row in prompt["reply_markup"]["inline_keyboard"] for b in row]
    check(buttons == ["Approve once", "Deny"], f"inline prompt offers Approve once and Deny, got {buttons}")
    approve_data = telegram.callback_button(prompt["message_id"], "Approve once")
    deny_data = telegram.callback_button(prompt["message_id"], "Deny")
    check("approval:" in approve_data and len(approve_data) <= 64, "callback data is a bounded opaque mapping")
    check(approval_id not in approve_data and "rm -f" not in approve_data,
          "callback data carries no approval id or argument")

    before = len(channel_records(store_records(app_data), "channel message"))
    telegram.push(PAIRED_USER, PAIRED_CHAT, "yes", message_id=201)
    wait_until(
        lambda: any("Typed replies in this channel cannot approve" in text for text in telegram.sent_texts(PAIRED_CHAT)),
        timeout=15,
    )
    refused, _ = wait_refusal(
        app_data,
        "channel approval reply refused",
        lambda raw: raw.get("message") == "yes" and approval_id in (raw.get("approval_ids") or []),
    )
    check(refused["run_id"] == run_id, "approval-shaped reply refusal is recorded on the run")
    time.sleep(0.3)
    status, current = service.request("GET", f"/v1/approvals/{approval_id}")
    check(status == 200 and current["state"] == "pending", "yes in the channel did not approve the parked action")

    answers_before = len(telegram.callback_answers)
    telegram.push_callback(UNPAIRED_USER, PAIRED_CHAT, prompt["message_id"], approve_data)
    wait_until(lambda: len(telegram.callback_answers) > answers_before, timeout=15)
    check(telegram.callback_answers[-1]["text"] == "Not allowed.", "unpaired user callback was refused")
    telegram.push_callback(PAIRED_USER, UNPAIRED_CHAT, prompt["message_id"], approve_data)
    wait_until(lambda: len(telegram.callback_answers) >= answers_before + 2, timeout=15)
    check(telegram.callback_answers[-1]["text"] == "Not allowed.", "callback from another chat was refused")
    telegram.push_callback(PAIRED_USER, PAIRED_CHAT, 999999, approve_data)
    wait_until(lambda: len(telegram.callback_answers) >= answers_before + 3, timeout=15)
    check(
        telegram.callback_answers[-1]["text"] == "This request is no longer available.",
        "callback for a different message was refused",
    )
    status, current = service.request("GET", f"/v1/approvals/{approval_id}")
    check(current["state"] == "pending", "refused callbacks left the approval pending")

    answers = len(telegram.callback_answers)
    telegram.push_callback(PAIRED_USER, PAIRED_CHAT, prompt["message_id"], approve_data)
    approved = wait_approval(service, approval_id, "approved")
    check(approved["decision"] == "approve_once" and approved["decided_by"] == "telegram",
          "Telegram callback recorded one approve_once decision with telegram origin")
    wait_run_state(service, run_id, {"completed"})
    wait_until(lambda: len(telegram.callback_answers) > answers, timeout=15)
    check("Approved once" in telegram.callback_answers[-1]["text"], "approve callback was answered")
    edit = wait_edit(telegram, prompt["message_id"], "Approved once")
    check(edit["chat_id"] == str(PAIRED_CHAT), "prompt edit targets the paired chat")
    check(edit["message_id"] == prompt["message_id"], "prompt edit targets the sent prompt")
    check("Approved once" in edit["text"], "prompt edit shows the approved outcome")
    markup = edit.get("reply_markup") or {}
    check(markup.get("inline_keyboard") == [], "prompt edit removes the inline keyboard")
    records = store_records(app_data)
    check(len([r for r in run_records(records, run_id) if r.get("type") == "tool.executed"]) == 1,
          "approved action executed exactly once")
    check(len([r for r in run_records(records, run_id) if r.get("type") == "approval.decided"]) == 1,
          "approved action recorded exactly one decision")
    check(len([r for r in channel_records(records, "approval callback refused") if r.get("run_id") == run_id]) >= 1,
          "unauthorized and forged callbacks were recorded")

    answers = len(telegram.callback_answers)
    telegram.push_callback(PAIRED_USER, PAIRED_CHAT, prompt["message_id"], approve_data)
    wait_until(lambda: len(telegram.callback_answers) > answers, timeout=15)
    check("Already approved" in telegram.callback_answers[-1]["text"], "duplicate callback was rejected as stale")
    time.sleep(0.4)
    records = store_records(app_data)
    check(len([r for r in run_records(records, run_id) if r.get("type") == "tool.executed"]) == 1,
          "duplicate callback did not execute the action twice")
    check(len([r for r in run_records(records, run_id) if r.get("type") == "approval.decided"]) == 1,
          "duplicate callback did not record a second decision")
    before_after = len(channel_records(records, "channel message"))
    check(before_after == before, "approval-shaped reply did not start another job chat run")

    deny_run, deny_approval, deny_prompt = start_parked(
        service, app_data, telegram, "APPROVAL_DELETE deny loop", 202, 2
    )
    deny_id = deny_approval["id"]
    telegram.push_callback(
        PAIRED_USER,
        PAIRED_CHAT,
        deny_prompt["message_id"],
        telegram.callback_button(deny_prompt["message_id"], "Deny"),
    )
    denied = wait_approval(service, deny_id, "denied")
    check(denied["decision"] == "deny" and denied["decided_by"] == "telegram",
          "Telegram deny recorded with telegram origin")
    wait_run_state(service, deny_run, {"completed"})
    time.sleep(0.3)
    records = store_records(app_data)
    check(not [r for r in run_records(records, deny_run) if r.get("type") == "tool.executed"],
          "denied Telegram request never executed")
    deny_edit = wait_edit(telegram, deny_prompt["message_id"], "Denied on Telegram")
    check("Denied on Telegram" in deny_edit["text"], "deny prompt edit says denied")

    cancel_run, cancel_approval, cancel_prompt = start_parked(
        service, app_data, telegram, "APPROVAL_DELETE cancel loop", 203, 3
    )
    cancel_id = cancel_approval["id"]
    status, _ = service.request("POST", f"/v1/runs/{cancel_run}/cancel", {})
    check(status in (200, 202), "parked run cancellation was accepted")
    wait_approval(service, cancel_id, "withdrawn")
    withdrawn_edit = wait_edit(telegram, cancel_prompt["message_id"], "Withdrawn")
    check("Withdrawn" in withdrawn_edit["text"], "cancelled request prompt is withdrawn")
    check((withdrawn_edit.get("reply_markup") or {}).get("inline_keyboard") == [],
          "withdrawn request prompt keyboard is removed")

    desktop_run, desktop_approval, _ = start_parked(
        service, app_data, telegram, "APPROVAL_DELETE desktop pending", 204, 4
    )
    return {
        "run_id": run_id,
        "approval_id": approval_id,
        "deny_run_id": deny_run,
        "cancel_run_id": cancel_run,
        "desktop_run_id": desktop_run,
        "desktop_approval_id": desktop_approval["id"],
        "prompt_message_id": prompt["message_id"],
    }
