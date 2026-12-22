#!/usr/bin/env python3
"""S4.2 scripted end-to-end proof: purchase, refund, lapse, trial and sync.

Drives the real accounts service, the real stateless relay forwarder (against a
scripted FCM provider), the real daemon channel, and the real desktop shell
selftest. All money movement is Stripe test mode against a scripted Stripe API;
no live keys and no live charges.
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
import time
import urllib.parse
import urllib.request

from channel_fixtures import write_policy, write_scripted_acp
from channel_harness import Serve, fresh_dir, run_selftest
from shell_harness import ROOT
from relay_subscription_support import (
    ASSERTIONS,
    Recorder,
    BASE_NOW,
    accounts_request,
    build,
    check,
    create_account,
    create_daemon,
    ensure_engine,
    evidence,
    fake_http_server,
    pair_phone,
    register_relay_subscription,
    seed_provider,
    send_webhook,
    start_accounts,
    start_relay,
    wait_for_count,
)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--skip-build", action="store_true")
    args = parser.parse_args()
    if not args.skip_build:
        build()
    root = fresh_dir("hutch-s42-e2e")
    clock = root / "clock"
    clock.write_text(str(BASE_NOW), encoding="utf-8")
    stripe = Recorder()
    fcm = Recorder()

    def stripe_handler(method, path, body, _headers):
        stripe.add({"method": method, "path": path, "body": body.decode("utf-8", "replace")})
        if method == "POST" and path == "/v1/checkout/sessions":
            form = urllib.parse.parse_qs(body.decode())
            session_id = f"cs_test_{len(stripe.requests)}"
            return 200, json.dumps({
                "id": session_id,
                "url": f"http://127.0.0.1:0/stripe-checkout/{session_id}",
                "form": form,
            })
        if method == "GET" and path.startswith("/v1/subscriptions/"):
            return 200, json.dumps({"current_period_end": BASE_NOW + 365 * 86_400})
        return 404, json.dumps({"error": {"message": "not found"}})

    def fcm_handler(method, path, body, _headers):
        fcm.add({"method": method, "path": path, "body": body.decode("utf-8", "replace")})
        if path == "/token":
            return 200, json.dumps({"access_token": "test-access-token", "expires_in": 3600})
        if path == "/v1/projects/hutch-test/messages:send":
            return 200, json.dumps({"name": "projects/hutch-test/messages/1"})
        return 404, json.dumps({"error": "not found"})

    stripe_server = fake_http_server(stripe_handler)
    fcm_server = fake_http_server(fcm_handler)
    stripe_port = stripe_server.server_address[1]
    fcm_port = fcm_server.server_address[1]
    processes: list[subprocess.Popen] = []
    services: list[Serve] = []
    try:
        accounts_proc, accounts_port, accounts_file = start_accounts(root, stripe_port, clock)
        processes.append(accounts_proc)
        relay_proc, relay_port = start_relay(root, fcm_port)
        processes.append(relay_proc)

        with urllib.request.urlopen(f"http://127.0.0.1:{accounts_port}/checkout", timeout=10) as response:
            page = response.read().decode()
        check("When your subscription lapses, the relay stops." in page, "checkout page carries the lapse sentence")
        check("Every local feature, transcript and memory stays fully usable." in page, "checkout page carries the kept-local sentence")
        check("$9 a month" in page and "$90 a year" in page, "checkout page shows monthly and annual prices on one screen")

        buyer = create_account(accounts_port, "buyer@example.com")
        account_id, token = buyer["account_id"], buyer["token"]
        status, checkout = accounts_request(
            accounts_port,
            "POST",
            f"/v1/accounts/{account_id}/checkout",
            token,
            {"plan": "relay_monthly"},
        )
        check(
            status == 200 and checkout["checkout_url"].startswith("http://127.0.0.1:0/stripe-checkout/"),
            f"stripe checkout session created: {status} {checkout}",
        )
        purchase = {
            "id": "evt_purchase_1",
            "type": "checkout.session.completed",
            "data": {
                "object": {
                    "id": checkout["session_id"],
                    "customer": "cus_test_1",
                    "subscription": "sub_test_1",
                    "metadata": {"account_id": account_id, "plan": "relay_monthly"},
                    "current_period_end": BASE_NOW + 30 * 86_400,
                }
            },
        }
        status, receipt = send_webhook(accounts_port, purchase)
        check(status == 200 and receipt["duplicate"] is False, f"signed purchase webhook accepted: {status} {receipt}")

        service, app_data, workspace = create_daemon(root, "a", relay_port)
        services.append(service)
        api_base = f"http://127.0.0.1:{accounts_port}"
        status, linked = service.request(
            "POST",
            "/v1/account",
            {"base_url": api_base, "account_id": account_id, "account_token": token},
        )
        check(status == 200 and linked["entitlement"]["relay_enabled"] is True, f"daemon linked: {status} {linked}")
        sync_key = linked["sync_key"]
        check(bool(sync_key), "daemon returned a local sync key")
        device_id = pair_phone(service, "relay-phone-token-0001")
        status, subscription = register_relay_subscription(service, device_id)
        check(
            status == 201 and subscription.get("endpoint", "").startswith(f"http://127.0.0.1:{relay_port}/v1/push/"),
            f"paired phone minted a relay endpoint: {status} {subscription}",
        )
        subscription_id = subscription["subscription_id"]

        status, proof = service.request("POST", "/v1/push/test", {"summary": "Relay proof purchase SECRET-PROMPT"})
        check(status == 201, f"proof approval parked: {status} {proof}")
        sent_path = "/v1/projects/hutch-test/messages:send"
        count = wait_for_count(fcm, lambda item: item["path"] == sent_path, 1)
        check(count >= 1, "active subscription delivered a relay push through the forwarder")
        first_push = next(item for item in fcm.requests if item["path"] == sent_path)
        check("hutch_relay" in first_push["body"], "forwarded FCM message is the opaque relay payload")
        check("SECRET-PROMPT" not in first_push["body"], "relay payload carries no prompt content")

        active_ui = run_selftest(service, app_data, "relay", timeout=180)
        check(active_ui.get("passed") is True and active_ui.get("exit_code") == 0, f"desktop 19 selftest: {active_ui}")
        check(active_ui["details"]["state"] == "active", "desktop renders Desktop 19 while active")

        service_b, app_data_b, _ws_b = create_daemon(root, "b", relay_port)
        services.append(service_b)
        status, linked_b = service_b.request(
            "POST",
            "/v1/account",
            {"base_url": api_base, "account_id": account_id, "account_token": token, "sync_key": sync_key},
        )
        check(status == 200 and linked_b["entitlement"]["sync_enabled"] is True, f"second computer linked: {status} {linked_b}")
        marker = "SYNC-MARKER-UNIQUE-4F2A"
        (app_data / "bots").mkdir(parents=True, exist_ok=True)
        (app_data / "bots" / "research.json").write_text(json.dumps({"id": "research", "name": "Research", "marker": marker}), encoding="utf-8")
        (app_data / "skills" / "lens").mkdir(parents=True, exist_ok=True)
        (app_data / "skills" / "lens" / "SKILL.md").write_text(f"# Lens\n\n{marker}\n", encoding="utf-8")
        provider_secret = "PLANTED-PROVIDER-SECRET-4F2A"
        ref_secret = "PLANTED-REF-SECRET-9C1D"
        channel_secret = "PLANTED-CHANNEL-SECRET-7E3B"
        (app_data / "providers").mkdir(parents=True, exist_ok=True)
        (app_data / "providers" / "openrouter.json").write_text(json.dumps({
            "provider": {"id": "openrouter", "auth": {"method": "api_key", "credential_ref": "keychain:hutch/openrouter"}},
            "api_key": f"sk-{provider_secret}",
        }), encoding="utf-8")
        (app_data / "providers" / "leaky.json").write_text(json.dumps({
            "provider": {"id": "leaky", "auth": {"method": "api_key", "credential_ref": ref_secret}},
        }), encoding="utf-8")
        (app_data / "channels").mkdir(parents=True, exist_ok=True)
        (app_data / "channels" / "config.json").write_text(json.dumps({
            "version": 1,
            "telegram": {"enabled": False, "credential_ref": "keychain:hutch/telegram/bot-token", "secret": channel_secret},
        }), encoding="utf-8")
        status, pushed = service.request("POST", "/v1/account/sync/push", {})
        check(status == 200 and pushed.get("pushed") is True, f"encrypted sync push: {status} {pushed}")
        stored_text = accounts_file.read_text(encoding="utf-8")
        check(marker not in stored_text, "accounts service stores only opaque ciphertext for sync")
        status, pulled = service_b.request("POST", "/v1/account/sync/pull", {})
        check(status == 200 and pulled.get("pulled") is True, f"sync pull: {status} {pulled}")
        check(
            json.loads((app_data_b / "bots" / "research.json").read_text(encoding="utf-8"))
            == json.loads((app_data / "bots" / "research.json").read_text(encoding="utf-8")),
            "assistant config synced",
        )
        check((app_data_b / "skills" / "lens" / "SKILL.md").read_text(encoding="utf-8") == (app_data / "skills" / "lens" / "SKILL.md").read_text(encoding="utf-8"), "skill library synced")
        check((app_data_b / "router.json").exists() == (app_data / "router.json").exists(), "settings sync matches")
        check((app_data_b / "transcript" / "sync_index.json").exists(), "transcript index synced")
        for secret in (provider_secret, ref_secret, channel_secret):
            leaked = [
                str(path.relative_to(app_data_b))
                for path in app_data_b.rglob("*")
                if path.is_file() and secret.encode() in path.read_bytes()
            ]
            check(not leaked, f"planted secret {secret} appears nowhere in what synced: {leaked}")
            check(secret not in stored_text, f"planted secret {secret} absent from the accounts store")
        synced_provider = (app_data_b / "providers" / "openrouter.json").read_text(encoding="utf-8")
        check("keychain:hutch/openrouter" in synced_provider, "sync keeps keychain references, never secret values")
        for planted in (
            app_data / "providers" / "openrouter.json",
            app_data / "providers" / "leaky.json",
            app_data / "channels" / "config.json",
        ):
            if planted.exists():
                planted.unlink()
        seed_provider(app_data)

        memory_file = app_data / "memory" / "about-you.md"
        memory_file.parent.mkdir(parents=True, exist_ok=True)
        memory_file.write_text("# About You\n\nLocal memory stays.\n", encoding="utf-8")
        transcript_file = app_data / "transcript" / "events.jsonl"
        ensure_engine(service)
        status, local_run = service.request("POST", "/v1/runs", {"prompt": "Local work before lapse", "bot_id": "default"})
        check(status == 201, f"local run before lapse: {status} {local_run}")
        service.wait_state(local_run["id"], {"completed"})
        local_runs_before = service.request("GET", "/v1/runs")[1]
        memory_before = memory_file.read_bytes()
        transcript_before = transcript_file.read_bytes()

        refund = {
            "id": "evt_refund_1",
            "type": "charge.refunded",
            "data": {"object": {"id": "ch_test_1", "customer": "cus_test_1", "refunded": True, "metadata": {"account_id": account_id}}},
        }
        status, receipt = send_webhook(accounts_port, refund)
        check(status == 200 and receipt["duplicate"] is False, f"signed refund webhook accepted: {status} {receipt}")
        status, duplicate = send_webhook(accounts_port, refund)
        check(status == 200 and duplicate["duplicate"] is True, "refund webhook replay is idempotent")
        status, view = service.request("GET", "/v1/account")
        check(status == 200 and view["entitlement"]["relay_enabled"] is False, f"daemon learned refunded entitlement: {view}")
        check(view["entitlement"]["stop_reason"] == "refunded", "entitlement records refund stop reason")

        status, refused = register_relay_subscription(service, device_id)
        check(status == 403 and refused.get("code") == "subscription_inactive", f"lapsed registration refused: {status} {refused}")
        check("everything local keeps working" in refused.get("message", ""), "refusal is plain language")
        fcm_before = fcm.count(lambda item: item["path"] == sent_path)
        status, proof2 = service.request("POST", "/v1/push/test", {"summary": "Relay proof after refund"})
        check(status == 201, f"proof approval parked after lapse: {status} {proof2}")
        time.sleep(0.8)
        fcm_after = fcm.count(lambda item: item["path"] == sent_path)
        check(fcm_after == fcm_before, f"no relay push after lapse ({fcm_before} -> {fcm_after})")
        status, sync_refused = service.request("POST", "/v1/account/sync/push", {})
        check(status == 403 and sync_refused.get("code") == "subscription_inactive", f"sync refuses while lapsed: {status} {sync_refused}")

        check(memory_file.read_bytes() == memory_before, "memory file untouched by lapse")
        check(transcript_file.read_bytes().startswith(transcript_before), "transcript store untouched by lapse")
        ensure_engine(service)
        status, local_after = service.request("POST", "/v1/runs", {"prompt": "Local work after lapse", "bot_id": "default"})
        check(status == 201, f"local run still starts after lapse: {status} {local_after}")
        service.wait_state(local_after["id"], {"completed"})
        status, local_runs_after = service.request("GET", "/v1/runs")
        check(status == 200 and len(local_runs_after) >= len(local_runs_before) + 1, "transcript store still readable and grows")
        check(memory_file.read_bytes() == memory_before, "local memory unchanged after local run")
        check((app_data / "skills" / "lens" / "SKILL.md").exists(), "local skill library stays on disk")

        stopped_ui = run_selftest(service, app_data, "relay", timeout=180)
        check(stopped_ui.get("passed") is True and stopped_ui.get("exit_code") == 0, f"desktop 19b selftest: {stopped_ui}")
        check(stopped_ui["details"]["state"] == "stopped" and stopped_ui["details"].get("lapsed") is True, "desktop renders Desktop 19b")
        check("Stopped until you renew" in stopped_ui["details"]["stopped"], "19b lists what stops")
        check("Jobs, assistants and approvals at your desk" in stopped_ui["details"]["working"], "19b lists what keeps working")
        check("Nothing is deleted" in stopped_ui["details"]["footnote"], "19b says nothing is deleted")

        student = create_account(accounts_port, "student@example.com")
        student_id, student_token = student["account_id"], student["token"]
        status, student_checkout = accounts_request(
            accounts_port, "POST", f"/v1/accounts/{student_id}/checkout", student_token,
            {"plan": "student_monthly"},
        )
        check(status == 200 and student_checkout["plan"] == "student_monthly", f"student checkout: {status} {student_checkout}")
        student_event = {
            "id": "evt_student_1",
            "type": "checkout.session.completed",
            "data": {"object": {
                "id": student_checkout["session_id"],
                "customer": "cus_student",
                "subscription": "sub_student",
                "metadata": {"account_id": student_id, "plan": "student_monthly"},
                "current_period_end": BASE_NOW + 5 * 365 * 86_400,
            }},
        }
        status, receipt = send_webhook(accounts_port, student_event)
        check(status == 200 and receipt["duplicate"] is False, f"student purchase webhook: {status} {receipt}")
        status, student_linked = service.request(
            "POST", "/v1/account",
            {"base_url": api_base, "account_id": student_id, "account_token": student_token},
        )
        check(status == 200 and student_linked["entitlement"]["relay_enabled"] is True, f"student plan unlocks relay: {status} {student_linked}")
        check(student_linked["entitlement"]["student_verified_until"] == BASE_NOW + 365 * 86_400, "student verification is recorded for one year")
        status, student_sub = register_relay_subscription(service, device_id)
        check(status == 201, f"student relay registration succeeded: {status} {student_sub}")
        clock.write_text(str(BASE_NOW + 365 * 86_400), encoding="utf-8")
        status, student_lapsed = service.request("GET", "/v1/account")
        check(
            student_lapsed["entitlement"]["relay_enabled"] is False
            and student_lapsed["entitlement"]["stop_reason"] == "student_verification_lapsed",
            f"student verification lapse stops the relay: {student_lapsed}",
        )
        status, student_refused = register_relay_subscription(service, device_id)
        check(status == 403 and student_refused.get("code") == "subscription_inactive", f"student relay refused after verification lapse: {status} {student_refused}")
        status, reverified = accounts_request(accounts_port, "POST", f"/v1/accounts/{student_id}/student/reverify", student_token, {})
        check(status == 200 and reverified["entitlement"]["active"] is True, f"student re-verification restores relay: {status} {reverified}")
        status, student_renewed = service.request("GET", "/v1/account")
        check(status == 200 and student_renewed["entitlement"]["relay_enabled"] is True, "daemon learns re-verified student entitlement")
        status, student_sub2 = register_relay_subscription(service, device_id)
        check(status == 201, f"re-verified student relay registration succeeded: {status} {student_sub2}")
        clock.write_text(str(BASE_NOW), encoding="utf-8")

        trial = create_account(accounts_port, "trial@example.com")
        trial_id, trial_token = trial["account_id"], trial["token"]
        stripe_before_trial = stripe.count(lambda _item: True)
        status, started = accounts_request(accounts_port, "POST", f"/v1/accounts/{trial_id}/trial", trial_token, {})
        check(status == 200 and started["entitlement"]["active"] is True, f"trial starts active: {status} {started}")
        status, linked_trial = service.request(
            "POST",
            "/v1/account",
            {"base_url": api_base, "account_id": trial_id, "account_token": trial_token},
        )
        check(status == 200 and linked_trial["entitlement"]["relay_enabled"] is True, f"trial unlocks relay: {status} {linked_trial}")
        status, trial_sub = register_relay_subscription(service, device_id)
        check(status == 201, f"trial relay registration succeeded: {status} {trial_sub}")
        clock.write_text(str(BASE_NOW + 30 * 86_400), encoding="utf-8")
        status, day30 = service.request("GET", "/v1/account")
        check(day30["entitlement"]["relay_enabled"] is False and day30["entitlement"]["stop_reason"] == "trial_ended", f"trial auto-stops at day 30: {day30}")
        status, trial_refused = register_relay_subscription(service, device_id)
        check(status == 403 and trial_refused.get("code") == "subscription_inactive", f"relay refused after trial day 30: {status} {trial_refused}")
        status, refused_sync = service.request("POST", "/v1/account/sync/push", {})
        check(status == 403, f"trial sync stops at day 30: {status} {refused_sync}")
        check(stripe.count(lambda _item: True) == stripe_before_trial, "trial attempted no card charge")
        stored = json.loads(accounts_file.read_text(encoding="utf-8"))
        trial_record = next(account for account in stored["accounts"] if account["id"] == trial_id)
        check(
            trial_record.get("stripe_customer_id") is None and trial_record.get("stripe_subscription_id") is None,
            "trial kept no card and no Stripe customer",
        )

        payload = {
            "date": time.strftime("%Y-%m-%d %H:%M:%S %z"),
            "assertions": ASSERTIONS,
            "purchase": {"account_id": account_id, "checkout_session": checkout["session_id"], "subscription_id": subscription_id},
            "lapse": {"desktop_19": active_ui["details"], "desktop_19b": stopped_ui["details"], "relay_pushes_before_lock": fcm_before, "relay_pushes_after_lock": fcm_after},
            "trial": {"account_id": trial_id, "day_30": day30["entitlement"], "stripe_calls": stripe_before_trial},
            "sync": {"encrypted_blob_hidden": True, "pulled": pulled, "planted_secrets_excluded": [provider_secret, ref_secret, channel_secret]},
            "student": {"account_id": student_id, "verified_until": BASE_NOW + 365 * 86_400, "lapse_reason": "student_verification_lapsed", "reverified": True},
        }
        evidence("relay-subscription.json", payload)
        print(f"{len(ASSERTIONS)} assertions passed")
        print("S4.2 RELAY SUBSCRIPTION CHECKS PASSED")
        return 0
    finally:
        for service in services:
            service.shutdown()
        for process in processes:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
        stripe_server.shutdown()
        fcm_server.shutdown()


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:
        print(f"S4.2 RELAY SUBSCRIPTION CHECKS FAILED: {error}", file=sys.stderr)
        print(json.dumps(ASSERTIONS, indent=2), file=sys.stderr)
        sys.exit(1)
