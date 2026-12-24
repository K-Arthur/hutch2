#!/usr/bin/env python3
"""T3 live proof: real daemon, seeded store, real TUI, keyboard-only pass."""
from __future__ import annotations

import argparse
import json
import os
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from pty_probe import Session
from t2_live_support import (
    ROOT,
    TUI,
    Serve,
    build,
    executables_alive,
    fresh_dir,
    stop_pids,
    write_source,
)
from t3_live_fixtures import PRIVATE_REPLY, PRIVATE_RUN_ID, PRIVATE_TITLE
from t3_live_support import (
    env_for,
    handoff_bullets,
    independent_handoff,
    independent_presence,
    seed_app_data,
    wait_bot_model,
)

ASSERTIONS: list[dict] = []
FRAMES: dict[str, str] = {}
KEYS: list[str] = []
PRIVATE_LABEL = "Private chat · not saved"
ESC, ENTER, CTRL_G, CTRL_K, CTRL_P = "\x1b", "\r", "\x07", "\x0b", "\x10"

def check(condition: bool, message: str) -> None:
    ASSERTIONS.append({"passed": bool(condition), "message": message})
    if not condition:
        raise AssertionError(message)

def send(session: Session, data: str, label: str) -> None:
    KEYS.append(label)
    session.send(data)
    if data == ESC:
        time.sleep(0.15)

def wait_text(session: Session, needles, timeout: float = 25) -> str:
    if isinstance(needles, str):
        needles = [needles]
    deadline = time.time() + timeout
    while time.time() < deadline:
        session.pump(0.1)
        text = session.term.text()
        if any(needle in text for needle in needles):
            return text
        if session.exit_code is not None:
            break
    return session.term.text()

def frame(out: Path, name: str, session: Session, note: str) -> str:
    text = session.term.text()
    (out / name).write_text(text + ("" if text.endswith("\n") else "\n"), encoding="utf-8")
    (out / (name + ".json")).write_text(
        json.dumps({"file": name, "note": note}, indent=2) + "\n", encoding="utf-8"
    )
    FRAMES[name] = note
    return text

def capture(out: Path, session: Session, prefix: str, marker: str) -> tuple[str, str]:
    wait_text(session, marker, 20)
    time.sleep(0.15)
    session.pump(0.15)
    wide = frame(out, f"{prefix}-120x40.txt", session, f"{prefix} at 120x40")
    check(marker in wide, f"{prefix}: wide frame shows {marker}")
    check("Hutch needs at least 80 by 24 cells" not in wide, f"{prefix}: wide is not min notice")
    session.resize(24, 80)
    time.sleep(0.35)
    session.pump(0.35)
    wait_text(session, marker, 6)
    compact = frame(out, f"{prefix}-80x24.txt", session, f"{prefix} at 80x24")
    check(marker in compact, f"{prefix}: compact frame shows {marker}")
    check("Hutch needs at least 80 by 24 cells" not in compact,
          f"{prefix}: compact frame is the real layout")
    check(all(len(line) <= 80 for line in compact.splitlines()),
          f"{prefix}: compact lines stay within 80 columns")
    session.resize(40, 120)
    time.sleep(0.35)
    session.pump(0.35)
    wait_text(session, marker, 6)
    return wide, compact

def presence_in_frame(text: str, presence: dict[str, str], names: dict[str, str],
                      min_col: int, label: str) -> None:
    lines = text.splitlines()
    for bot_id, expected in presence.items():
        name = names[bot_id]["name"]
        matched = [
            line for line in lines
            if name in line and line.rfind(name) >= min_col and expected in line
        ]
        check(bool(matched), f"{label}: {name} card shows {expected}")

def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--evidence", required=True)
    parser.add_argument("--skip-build", action="store_true")
    args = parser.parse_args()
    if not args.skip_build:
        build()
    out = Path(args.evidence)
    out.mkdir(parents=True, exist_ok=True)
    app_data = fresh_dir("hutch-t3-live")
    source = write_source(fresh_dir("hutch-t3-source"))
    facts = seed_app_data(app_data)
    events_path = Path(facts["events"])
    presence = independent_presence(events_path)
    names = facts["bots"]
    check(
        all(presence.get(bot_id) == word for bot_id, word in facts["five_states"].items()),
        "independent store read gives the five presence states",
    )
    payload: dict[str, object] = {
        "app_data": str(app_data),
        "events_path": str(events_path),
        "independent_presence": presence,
        "five_states": facts["five_states"],
        "public_chat_count": facts["public_chat_count"],
        "search_receipts": facts["search_receipts"],
        "handoff": facts["handoff"],
        "private": facts["private"],
        "provider_models": facts["provider_models"],
        "model_selection": {"before": facts["current_model_before"], "target": facts["target_model"]},
    }
    service = Serve(app_data, source)
    pids = service.pids()
    session: Session | None = None
    try:
        session = Session(
            [str(TUI), "--app-data", str(app_data)],
            env_for(service.port, service.token, app_data),
            rows=40,
            cols=120,
        )
        pids.append(session.proc.pid)
        text = wait_text(session, ["your assistant", "FIRST RUN"], 25)
        check("your assistant" in text or "FIRST RUN" in text,
              "TUI first paint rendered against the real daemon")

        send(session, CTRL_K, "ctrl+k")
        wait_text(session, "Go to: Assistants")
        palette_wide, palette_compact = capture(out, session, "t3-00-palette", "Go to: Assistants")
        for label in ["Main chat", "Go to: Assistants", "Go to: All bots", "Go to: Chat history",
                      "Go to: Search", "Model selection", "New chat", "Help", "Quit"]:
            check(label in palette_wide, f"palette lists {label}")
        for forbidden in [PRIVATE_TITLE, PRIVATE_RUN_ID, PRIVATE_REPLY, PRIVATE_LABEL]:
            check(forbidden not in palette_wide and forbidden not in palette_compact,
                  "palette never shows a private chat")
        send(session, "main chat", "type:main chat")
        send(session, ENTER, "enter")
        wait_text(session, "Main chat")
        check("Ask Hutch" in session.term.text(), "palette Main chat lands in the main chat")

        send(session, CTRL_G, "ctrl+g")
        send(session, "3", "3")
        wait_text(session, "Assistants")
        roster_wide, roster_compact = capture(out, session, "t3-11-roster", "Assistants")
        check("Assistants · 7 bots" in roster_wide, "roster counts the configured bots")
        for bot_id, meta in names.items():
            check(meta["name"] in roster_wide, f"roster lists {meta['name']}")
        presence_in_frame(roster_wide, presence, names, 31, "roster")
        send(session, ENTER, "enter")
        text = wait_text(session, "new chat with Hutch", 15)
        check("new chat with Hutch" in text, "roster Enter opens a chat with the focused bot")
        wait_text(session, "Ask Hutch")

        send(session, CTRL_G, "ctrl+g")
        send(session, "4", "4")
        wait_text(session, "Colony")
        colony_wide, colony_compact = capture(out, session, "t3-13-all-bots", "Colony")
        presence_in_frame(colony_wide, presence, names, 31, "all bots wide")
        presence_in_frame(colony_compact, presence, names, 6, "all bots compact")
        send(session, "a", "a")
        wait_text(session, "Record · approval approval-waiting")
        time.sleep(0.1)
        session.pump(0.1)
        record = frame(out, "t3-13-approval-record-120x40.txt", session, "approval record from all bots")
        check("approval-waiting" in record and "write_file" in record, "a opens the parked approval")
        send(session, ESC, "esc")
        wait_text(session, "Colony")
        send(session, ENTER, "enter")
        wait_text(session, "Run waiting")
        check("waiting on you" in session.term.text(), "all bots Enter opens the focused run detail")
        send(session, ESC, "esc")
        wait_text(session, "Colony")
        send(session, ESC, "esc")
        wait_text(session, "Ask Hutch")

        send(session, CTRL_K, "ctrl+k")
        wait_text(session, "Go to: Assistants")
        send(session, "model selection", "type:model selection")
        send(session, ENTER, "enter")
        wait_text(session, "Models & Router")
        models_wide, models_compact = capture(out, session, "t3-16-models", "Models & Router")
        for model_id in facts["provider_models"]:
            check(model_id in models_wide and model_id in models_compact,
                  f"model selection shows live provider model {model_id}")
        check("NOW SERVING · deepseek-v4-flash" in models_wide, "model selection shows the current model")
        check("DIFFICULTY ROUTER" in models_wide and "✓" in models_wide,
              "model selection shows router rules and the current marker")
        send(session, "k", "k")
        send(session, ENTER, "enter")
        text = wait_text(session, "model set to claude-haiku-4.5", 20)
        check("model set to claude-haiku-4.5" in text, "model selection writes through the channel")
        bot_after = wait_bot_model(service, facts["target_model"])
        router_after = json.loads((app_data / "router.json").read_text(encoding="utf-8"))
        check(((bot_after.get("model") or {}).get("model") == facts["target_model"]),
              "/v1/bots/default reads back the selected model")
        check(router_after["bots"]["default"]["model"] == facts["target_model"],
              "router.json on disk carries the selected model")
        frame(out, "t3-16-model-written-120x40.txt", session, "model written through the channel")
        payload["model_write"] = {
            "bot_after": bot_after.get("model"),
            "router_default": router_after["bots"]["default"],
        }
        send(session, ESC, "esc")
        wait_text(session, "Ask Hutch")

        send(session, CTRL_K, "ctrl+k")
        wait_text(session, "Go to: Assistants")
        send(session, "runs in this chat", "type:runs in this chat")
        send(session, ENTER, "enter")
        wait_text(session, "Runs in this chat")
        runs_wide, runs_compact = capture(out, session, "t3-12-runs", "Runs in this chat")
        check("Runs in this chat · 1" in runs_wide, "runs list shows the current chat's run")
        check("cost unknown" in runs_wide and "$0.0000" not in runs_wide,
              "runs list keeps unknown cost unknown")
        check("completed" in runs_wide, "runs list shows the store state")
        send(session, ENTER, "enter")
        wait_text(session, "Run main")
        detail_frame = frame(out, "t3-12-run-detail-120x40.txt", session, "T2 run detail from the run list")
        check("read from the store, not from memory" in detail_frame, "run list opens T2 run detail")
        send(session, ESC, "esc")
        wait_text(session, "Runs in this chat")
        send(session, ESC, "esc")
        wait_text(session, "Ask Hutch")

        send(session, CTRL_P, "ctrl+p")
        wait_text(session, PRIVATE_LABEL)
        switcher_wide, switcher_compact = capture(out, session, "t3-09-switcher", PRIVATE_LABEL)
        check("no preview" in switcher_wide and "Job · receipts cleanup" in switcher_wide,
              "switcher lists public job chats and the redacted private row")
        for forbidden in [PRIVATE_TITLE, PRIVATE_RUN_ID, "sess-private", PRIVATE_REPLY]:
            check(forbidden not in switcher_wide and forbidden not in switcher_compact,
                  "switcher never leaks a private chat's title, id or content")
        send(session, "private", "type:private")
        time.sleep(0.1)
        session.pump(0.1)
        send(session, ENTER, "enter")
        time.sleep(0.2)
        session.pump(0.2)
        private_frame = frame(out, "t3-09-private-redacted-120x40.txt", session, "private row selected")
        check(PRIVATE_LABEL in private_frame and "Main chat" in private_frame,
              "selecting the private row stays redacted and keeps the current chat")
        for forbidden in [PRIVATE_TITLE, PRIVATE_RUN_ID, "sess-private", PRIVATE_REPLY]:
            check(forbidden not in private_frame, "private selection never leaks private content")
        send(session, CTRL_P, "ctrl+p")
        wait_text(session, PRIVATE_LABEL)
        send(session, "receipts", "type:receipts")
        wait_text(session, "Job · receipts cleanup")
        send(session, ENTER, "enter")
        wait_text(session, "HANDED OFF FROM MAIN CHAT")
        handoff_wide, handoff_compact = capture(out, session, "t3-10-job-handoff", "HANDED OFF FROM MAIN CHAT")
        raw = independent_handoff(events_path, facts["handoff"]["run_id"])
        declared = [item["label"] for item in raw["items"]]
        check(handoff_bullets(handoff_wide) == declared, "handoff card lists the record's items in order")
        check(handoff_bullets(handoff_compact) == declared, "compact handoff card lists the same items")
        check("only what is listed was passed" in handoff_wide, "handoff card states the declared-only rule")
        check("Nothing else from the main chat came with it." in handoff_wide, "handoff card footer names the source")
        for item in raw["items"]:
            check(item["content"] not in handoff_wide, "handoff card shows declared labels only")
        send(session, ESC, "esc stream")
        send(session, "v", "v")
        wait_text(session, "Hand-off items")
        time.sleep(0.1)
        session.pump(0.1)
        items_frame = frame(out, "t3-10-handoff-items-120x40.txt", session, "expanded handoff record items")
        for item in raw["items"]:
            check(item["id"] in items_frame and item["label"] in items_frame
                  and item["content"] in items_frame, "handoff overlay shows every declared item")
        check("3 item(s) declared" in items_frame, "handoff overlay counts exactly the declared items")
        send(session, ESC, "esc")
        send(session, ESC, "esc")

        send(session, CTRL_G, "ctrl+g")
        send(session, "5", "5")
        wait_text(session, "History")
        history_wide, history_compact = capture(out, session, "t3-17-history", "History")
        check(f"{facts['public_chat_count']} saved chats · private chats are never listed" in history_wide,
              "history counts public chats only")
        for forbidden in [PRIVATE_TITLE, PRIVATE_RUN_ID, PRIVATE_REPLY, PRIVATE_LABEL]:
            check(forbidden not in history_wide and forbidden not in history_compact,
                  "history never shows a private chat")
        check("Main chat" in history_wide and "Scout · receipts cleanup" in history_wide,
              "history lists public chats")
        send(session, "j", "j")
        send(session, ENTER, "enter")
        text = wait_text(session, "Job chat · waiting work", 15)
        check("Job chat · waiting work" in text, "history Enter opens the selected chat")

        send(session, CTRL_G, "ctrl+g")
        send(session, "6", "6")
        wait_text(session, "Search everything")
        send(session, "receipts", "type:receipts")
        wait_text(session, "CHATS (2)")
        search_wide, search_compact = capture(out, session, "t3-18-search", "CHATS (2)")
        for wildcard, count in [("CHATS", 2), ("BOTS", 1), ("RUNS", 2), ("MEMORY", 2)]:
            marker = f"{wildcard} ({count})"
            check(marker in search_wide and marker in search_compact,
                  f"search renders {marker} from public records")
        for forbidden in [PRIVATE_TITLE, PRIVATE_RUN_ID, PRIVATE_REPLY, PRIVATE_LABEL]:
            check(forbidden not in search_wide and forbidden not in search_compact,
                  "search never shows a private chat in any form")
        send(session, ENTER, "enter")
        text = wait_text(session, "Job chat · receipts cleanup", 15)
        check("Job chat · receipts cleanup" in text, "search Enter opens the selected chat")
        send(session, CTRL_G, "ctrl+g")
        send(session, "6", "6")
        wait_text(session, "Search everything")
        send(session, "salary", "type:salary")
        wait_text(session, "No matches")
        time.sleep(0.1)
        session.pump(0.1)
        private_search = frame(out, "t3-18-search-private-120x40.txt", session, "search query matching private title")
        check("No matches" in private_search and "salary" in private_search,
              "private title words return no matches and no count")
        for forbidden in [PRIVATE_TITLE, PRIVATE_RUN_ID, PRIVATE_REPLY, PRIVATE_LABEL]:
            check(forbidden not in private_search, "search for private words leaks nothing")
        send(session, ESC, "esc clear")
        send(session, "?", "?")
        wait_text(session, "Keyboard")
        help_wide, help_compact = capture(out, session, "t3-18-help", "Keyboard")
        for label in ["type in search", "open the result in place", "ctrl+k", "ctrl+m"]:
            check(label in help_wide, f"help overlay shows implemented key {label}")
        check("Stream and runs" not in help_wide,
              "help overlay shows current context only and no chat-only keys in Search")
        check("type in search" in help_compact, "compact help overlay shows the Search context")
        send(session, ESC, "esc")
        wait_text(session, "Search")
        send(session, ESC, "esc")
        wait_text(session, "Job chat · receipts cleanup")
        payload["keys_sent"] = KEYS
        payload["mouse_input_sent"] = False
    finally:
        if session is not None:
            session.close()
        try:
            pids.extend(service.pids())
        except Exception:
            pass
        service.shutdown()
        time.sleep(0.4)
        survivors = executables_alive(sorted(set(pids)))
        if survivors:
            stop_pids(survivors)
            survivors = executables_alive(survivors)
        check(not survivors, "no daemon, engine or TUI process is left running")
        payload["assertions"] = ASSERTIONS
        payload["frames"] = FRAMES
        payload["survivors"] = survivors
        (out / "t3-live-proof.json").write_text(
            json.dumps(payload, indent=2) + "\n", encoding="utf-8"
        )
    print(f"{len(ASSERTIONS)} assertions passed")
    print("T3 LIVE PROOF PASSED")
    return 0

if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:
        print(f"T3 LIVE PROOF FAILED: {error}", file=sys.stderr)
        print(json.dumps(ASSERTIONS, indent=2), file=sys.stderr)
        sys.exit(1)
