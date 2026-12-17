#!/usr/bin/env python3
"""Render the built mobile shell at 390x844 and capture design evidence."""

from __future__ import annotations

import json
import sys
from pathlib import Path
from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[1]
WEB = ROOT / "web" / "index.html"
OUT = ROOT / "design" / "evidence" / "build"
OUT.mkdir(parents=True, exist_ok=True)

MOCK = r"""
(() => {
  const state = { paired: false, offline: false, handlers: [] };
  const pairedAt = "2026-12-17T09:52:00.000Z";
  const bots = [
    { id: "default", configured: false, name: "Hutch", face: "capsule", job_description: "Talks with you and hands out the right job.", persona: null, tools: [], workspace: null, schedule: { kind: "manual" }, triggers: [], memory: { shared_with: [] }, model: {} },
    { id: "mail", configured: true, name: "Mail", face: "bean", job_description: "Email and calendar", persona: null, tools: ["mail"], workspace: null, schedule: { kind: "manual" }, triggers: [], memory: { shared_with: [] }, model: {} },
    { id: "research", configured: true, name: "Research", face: "drop", job_description: "Finds, reads and compares", persona: null, tools: ["web"], workspace: null, schedule: { kind: "manual" }, triggers: [], memory: { shared_with: [] }, model: {} },
    { id: "code", configured: true, name: "Code", face: "hex", job_description: "Works in your code folders", persona: null, tools: ["shell"], workspace: null, schedule: { kind: "manual" }, triggers: [], memory: { shared_with: [] }, model: {} },
    { id: "money", configured: true, name: "Money", face: "shield", job_description: "Invoices, receipts and bills", persona: null, tools: [], workspace: null, schedule: { kind: "manual" }, triggers: [], memory: { shared_with: [] }, model: {} }
  ];
  const runs = [
    { id: "run-brief", bot_id: "default", state: "completed", terminal: true, prompt: "Morning brief", created_at: "2026-12-17T07:00:00.000Z", started_at: "2026-12-17T07:00:00.000Z", ended_at: "2026-12-17T07:01:00.000Z", event_cursor: 2, cost: { known: true, basis: "hutch_computed", amount_usd: 0.04 }, model: "deepseek-v4.1-flash", provider: "openrouter" },
    { id: "run-plan", bot_id: "default", state: "completed", terminal: true, prompt: "Find me standing desks under $600 and compare their warranties.", created_at: "2026-12-17T09:52:00.000Z", started_at: "2026-12-17T09:52:00.000Z", ended_at: "2026-12-17T09:52:20.000Z", event_cursor: 2, cost: { known: true, basis: "hutch_computed", amount_usd: 0.02 }, model: "deepseek-v4.1-flash", provider: "openrouter" },
    { id: "run-desk", bot_id: "research", state: "running", terminal: false, prompt: "Standing desk comparison", created_at: "2026-12-17T09:52:30.000Z", started_at: "2026-12-17T09:52:30.000Z", event_cursor: 5, cost: { known: true, basis: "hutch_computed", amount_usd: 0.31 }, model: "deepseek-v4.1-flash", provider: "openrouter", pending_approval_id: null },
    { id: "run-mail", bot_id: "mail", state: "waiting_approval", terminal: false, prompt: "Send the venue reply to Dana Okafor", created_at: "2026-12-17T09:41:00.000Z", started_at: "2026-12-17T09:41:00.000Z", event_cursor: 3, cost: { known: true, basis: "hutch_computed", amount_usd: 0.12 }, model: "deepseek-v4.1-flash", provider: "openrouter", pending_approval_id: "hutch-approval-1" },
    { id: "run-code", bot_id: "code", state: "failed", terminal: true, prompt: "Run the test suite in hutch-site", created_at: "2026-12-17T08:30:00.000Z", started_at: "2026-12-17T08:30:00.000Z", ended_at: "2026-12-17T08:31:00.000Z", event_cursor: 3, cost: { known: false, basis: "unknown", amount_usd: null }, model: "deepseek-v4.1-flash", provider: "openrouter" }
  ];
  const nowMs = Date.now();
  const isoAgo = (minutes) => new Date(nowMs - minutes * 60000).toISOString();
  const isoIn = (minutes) => new Date(nowMs + minutes * 60000).toISOString();
  const approvals = {
    "hutch-approval-1": {
      id: "hutch-approval-1", run_id: "run-mail", state: "pending",
      action: { class: "send", tool: "send_email" },
      target: { kind: "recipient", value: "dana@harbourlane.co" },
      command: null,
      summary: "Hi Dana, we would like the Tagus Room on Friday 14 March for 18 people, 9:00 to 17:00. Could you confirm whether the projector is included? Best, Sam",
      summary_truncated: false,
      cost_so_far: { known: true, basis: "hutch_computed", amount_usd: 0 },
      source: { backend: "zeroclaw", source_approval_id: "approval-1", correlated_tool_call_id: "call-9", correlation: "sequence" },
      options: [
        { decision: "approve_once", label: "Approve once" },
        { decision: "approve_class", label: "Always allow this class" },
        { decision: "deny", label: "Deny" }
      ],
      requested_at: isoAgo(4), expires_at: isoIn(3),
      decided_at: null, decided_by: null, decision: null, standing_rule_id: null,
      policy_reason: "park_new_consequential_action", decision_id: "policy-decision-1", intent_flag: null
    }
  };
  function decisionFor(current, decision) {
    const now = new Date().toISOString();
    const result = Object.assign({}, current, {
      state: decision === "deny" ? "denied" : "approved",
      decision, decided_at: now, decided_by: "phone",
      standing_rule_id: decision === "approve_class" ? "standing-rule-practice-1" : null
    });
    approvals[current.id] = result;
    return result;
  }
  const details = {
    "run-brief": { run: runs[0], events: [
      { seq: 1, run_seq: 1, type: "run.started", payload: { prompt: "Morning brief" } },
      { seq: 2, run_seq: 2, type: "run.ended", payload: { content: "Morning, Sam. Two things need your yes today: the reply to Dana Okafor and one code step. Nothing failed overnight." } }
    ], unmapped: [], tool_calls: [], next_cursor: 2, context_accounting: null },
    "run-plan": { run: runs[1], events: [
      { seq: 1, run_seq: 1, type: "run.started", payload: { prompt: runs[1].prompt } },
      { seq: 2, run_seq: 2, type: "run.ended", payload: { content: "I have given this to Research. Open the desk comparison run in Activity to watch it work." } }
    ], unmapped: [], tool_calls: [], next_cursor: 2, context_accounting: null },
    "run-desk": { run: runs[2], events: [
      { seq: 1, run_seq: 1, type: "run.started", payload: { prompt: "Find me standing desks under $600 and compare their warranties." } },
      { seq: 2, run_seq: 2, type: "tool.proposed", payload: { tool_call_id: "call-1", tool_name: "web_search", status: "running" } },
      { seq: 3, run_seq: 3, type: "tool.executed", payload: { tool_call_id: "call-1", tool_name: "web_search", status: "completed", started_at: "2026-12-17T09:52:31.000Z", ended_at: "2026-12-17T09:52:33.100Z" } },
      { seq: 4, run_seq: 4, type: "tool.proposed", payload: { tool_call_id: "call-2", tool_name: "pick_shortlist", status: "running" } },
      { seq: 5, run_seq: 5, type: "tool.executed", payload: { tool_call_id: "call-2", tool_name: "pick_shortlist", status: "completed", started_at: "2026-12-17T09:52:33.200Z", ended_at: "2026-12-17T09:52:33.600Z" } },
      { seq: 6, run_seq: 6, type: "tool.proposed", payload: { tool_call_id: "call-3", tool_name: "read_page", status: "running" } }
    ], unmapped: [], tool_calls: [], next_cursor: 6, context_accounting: null },
    "run-mail": { run: runs[3], events: [
      { seq: 1, run_seq: 1, type: "run.started", payload: { prompt: runs[3].prompt } },
      { seq: 2, run_seq: 2, type: "tool.proposed", payload: { tool_call_id: "call-9", tool_name: "send_email", status: "waiting", approval_id: "hutch-approval-1" } }
    ], unmapped: [], tool_calls: [], next_cursor: 2, context_accounting: null },
    "run-code": { run: runs[4], events: [
      { seq: 1, run_seq: 1, type: "run.started", payload: { prompt: runs[4].prompt } },
      { seq: 2, run_seq: 2, type: "run.ended", payload: { content: "" } }
    ], unmapped: [], tool_calls: [], next_cursor: 2, context_accounting: null }
  };
  const emulate = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  const down = () => { throw new Error("unreachable:cannot connect to 127.0.0.1:8787"); };
  const emit = (payload) => state.handlers.forEach((handler) => handler(payload));
  const bridge = {
    setOffline(value) { state.offline = value; },
    expireApproval(id) { if (approvals[id]) approvals[id].state = "expired"; },
    listen(name, handler) { state.handlers.push(handler); return Promise.resolve(() => { state.handlers = state.handlers.filter((h) => h !== handler); }); },
    async invoke(name, args) {
      await emulate(10);
      if (state.offline && name !== "shell_state" && name !== "registration_state" && name !== "pair_phone") down();
      if (name === "shell_state") return state.paired ? { paired: true, base_url: "http://127.0.0.1:8787", device_id: "dev-02000051ff25274d", device_name: "Android phone", paired_at: pairedAt } : { paired: false };
      if (name === "registration_state") return { registered: true, token_length: 152 };
      if (name === "register_push") return { registered: true, token_length: 152 };
      if (name === "pair_phone") { state.paired = true; return { status: 200, body: { id: "dev-02000051ff25274d", platform: "android", paired: true, name: args.deviceName, paired_at: pairedAt }, configured: true }; }
      if (name === "list_bots") return bots;
      if (name === "list_runs") return runs;
      if (name === "daemon_status") return { state: "running", word: "Running", detail: "engine running", intended: "running", pid: 4821, failure: null, log_path: "", restart_count: 0 };
      if (name === "get_run_detail") return details[args.runId] || down();
      if (name === "watch_run") {
        const run = runs.find((item) => item.id === args.runId);
        if (run) setTimeout(() => emit({ kind: "state", data: { run_id: run.id, state: run.state, terminal: run.terminal, pending_approval_id: run.pending_approval_id || null } }), 40);
        return { watching: true };
      }
      if (name === "unwatch_run") return { watching: false };
      if (name === "send_message") return runs[2];
      if (name === "cancel_run") return Object.assign({}, runs[2], { state: "cancelling", terminal: false });
      if (name === "unpair_phone") { state.paired = false; return { removed: true, token_cleared: true }; }
      if (name === "get_approval") {
        const current = approvals[args.approvalId];
        if (!current) throw new Error("approval_not_found:approval not found");
        return JSON.parse(JSON.stringify(current));
      }
      if (name === "decide_in_app") {
        const current = approvals[args.approvalId];
        if (!current) throw new Error("approval_not_found:approval not found");
        if (current.state === "expired") throw new Error("approval_expired:this approval expired; nothing was applied");
        if (current.state !== "pending") throw new Error("approval_already_decided:this approval was already decided; nothing was changed");
        const chosen = (current.options || []).find((option) => option.decision === args.decision);
        if (!chosen) throw new Error("option_not_offered:that choice is not offered for this approval");
        return decisionFor(current, args.decision);
      }
      if (name === "create_practice_approval") {
        const id = "hutch-approval-practice-" + (Object.keys(approvals).length + 1);
        const practice = {
          id, run_id: "push-proof", state: "pending",
          action: { class: "other", tool: "push.proof" },
          target: { kind: "other", value: "push-proof" }, command: null,
          summary: "Call the venue on Monday at 10:00", summary_truncated: false,
          cost_so_far: { known: false, basis: "unknown", amount_usd: null },
          source: { backend: "zeroclaw", source_approval_id: "push-proof", correlated_tool_call_id: null, correlation: "sequence" },
          options: [
            { decision: "approve_once", label: "Approve once" },
            { decision: "deny", label: "Deny" }
          ],
          requested_at: new Date().toISOString(), expires_at: isoIn(5),
          decided_at: null, decided_by: null, decision: null, standing_rule_id: null,
          policy_reason: "push_proof", decision_id: "policy-decision-practice", intent_flag: null
        };
        approvals[id] = practice;
        return JSON.parse(JSON.stringify(practice));
      }
      if (name === "take_pending_approval") return {};
      throw new Error("unknown_command:" + name);
    }
  };
  window.__HUTCH_HARNESS__ = bridge;
  window.__TAURI__ = {
    core: { invoke: (name, args) => bridge.invoke(name, args) },
    event: { listen: (name, handler) => bridge.listen(name, handler) }
  };
})();
"""

CHECKS: list[dict] = []
SCROLL_CHECKS: list[dict] = []


def check_layout(page, name: str) -> None:
    result = page.evaluate(
        """() => {
          const vw = window.innerWidth;
          const over = [];
          for (const el of document.querySelectorAll('#app *')) {
            const style = window.getComputedStyle(el);
            if (style.display === 'none' || style.visibility === 'hidden') continue;
            const rect = el.getBoundingClientRect();
            if (rect.width === 0 && rect.height === 0) continue;
            if (rect.right > vw + 1 || rect.left < -1) {
              over.push({ tag: el.tagName, cls: String(el.className).slice(0, 40), left: rect.left, right: rect.right });
            }
          }
          const bodies = [...document.querySelectorAll('.screen-body')].map((el) => el.scrollWidth - el.clientWidth);
          return {
            viewport: vw,
            docScroll: document.documentElement.scrollWidth,
            bodyOverflow: bodies.filter((value) => value > 1),
            over: over.slice(0, 6),
          };
        }"""
    )
    result["name"] = name
    CHECKS.append(result)
    if result["over"] or result["bodyOverflow"] or result["docScroll"] > result["viewport"] + 1:
        raise AssertionError(f"layout problem on {name}: {json.dumps(result)}")


def shot(page, name: str) -> None:
    check_layout(page, name)
    page.screenshot(path=str(OUT / f"{name}.png"))


def check_scroll(page, name: str) -> None:
    result = page.evaluate(
        """() => {
          const composer = document.querySelector('.composer');
          const body = document.querySelector('.chat-screen .screen-body');
          const tabbar = document.querySelector('.tabbar');
          if (!composer || !body || !tabbar) return { skipped: true };
          let spacer = null;
          if (body.scrollHeight <= body.clientHeight + 1) {
            spacer = document.createElement('div');
            spacer.style.height = '1200px';
            body.appendChild(spacer);
          }
          const before = composer.getBoundingClientRect();
          body.scrollTop = body.scrollHeight;
          const after = composer.getBoundingClientRect();
          const tabTop = tabbar.getBoundingClientRect().top;
          const result = {
            composerFixed: Math.abs(before.top - after.top) < 0.5 && Math.abs(before.bottom - after.bottom) < 0.5,
            composerAboveTabbar: after.bottom <= tabTop + 1,
            composerOutsideScroll: !body.contains(composer),
            bodyScrolls: body.scrollHeight > body.clientHeight + 1 && body.scrollTop > 0,
            bodyScrollTop: body.scrollTop,
            bodyOverflow: window.getComputedStyle(body).overflowY,
            htmlOverflow: window.getComputedStyle(document.documentElement).overflowY
          };
          if (spacer) spacer.remove();
          body.scrollTop = 0;
          return result;
        }"""
    )
    result["name"] = name
    SCROLL_CHECKS.append(result)
    if not result.get("skipped"):
        assert result["composerFixed"], f"composer moved while thread scrolled: {result}"
        assert result["composerAboveTabbar"], f"composer overlaps tab bar: {result}"
        assert result["composerOutsideScroll"], f"composer is inside the scroll area: {result}"
        assert result["bodyOverflow"] == "auto", f"thread is not the scroll container: {result}"
        assert result["bodyScrolls"], f"thread did not scroll: {result}"
        assert result["htmlOverflow"] == "hidden", f"page itself scrolls: {result}"


def wait(page, selector: str, timeout: int = 5000) -> None:
    page.wait_for_selector(selector, timeout=timeout)


def capture_paired_flow(page) -> None:
    wait(page, ".welcome-screen")
    shot(page, "built-11-welcome")
    page.click('[data-action="go-pair"]')
    wait(page, ".pair-screen")
    shot(page, "built-11b-pair")
    page.fill("#pair-payload", "hutch-pairing-v1|http://127.0.0.1:8787|0123456789abcdef|CODE123456")
    page.fill("#pair-token", "demo-channel-token")
    page.click(".pair-form button[type=submit]")
    wait(page, ".confirm-screen")
    shot(page, "built-12-confirm-face")
    page.click('[data-action="confirm-save"]')
    wait(page, ".paired-screen")
    wait(page, ".practice-gate .practice-btn.allow")
    shot(page, "built-14-all-set")
    page.click('.practice-btn.allow')
    wait(page, ".approval-receipt")
    shot(page, "built-receipt-practice")
    page.click('[data-action="close-approval"]')
    wait(page, ".paired-screen")
    page.click('[data-action="go-shell"]')
    wait(page, ".tabbar")
    shot(page, "built-feed-empty")


def capture_shell_screens(page) -> None:
    page.click('[data-action="tab"][data-tab="chat"]')
    wait(page, ".chat-turn")
    wait(page, ".handoff-card")
    page.wait_for_timeout(120)
    shot(page, "built-15-chat")
    check_scroll(page, "built-15-chat")
    page.click('[data-action="tab"][data-tab="activity"]')
    wait(page, ".task-group")
    shot(page, "built-06-tasks")
    page.click('[data-action="tab"][data-tab="chat"]')
    wait(page, ".chat-turn")
    page.click('[data-action="tab"][data-tab="activity"]')
    wait(page, '.task-group button[data-run="run-desk"]')
    page.click('.task-group button[data-run="run-desk"]')
    wait(page, ".job-screen .steps-panel")
    page.wait_for_timeout(120)
    shot(page, "built-07-job-running")
    page.click('[data-action="back-job"]')
    wait(page, ".tabbar")
    page.click('[data-action="tab"][data-tab="activity"]')
    wait(page, '.task-group button[data-run="run-mail"]')
    page.click('.task-group button[data-run="run-mail"]')
    wait(page, ".needs-card")
    page.wait_for_timeout(120)
    shot(page, "built-07-job-needs-you")
    page.click('[data-action="back-job"]')
    wait(page, ".tabbar")
    wait(page, '.task-group button[data-action="open-approval"][data-approval="hutch-approval-1"]')
    page.click('.task-group button[data-action="open-approval"][data-approval="hutch-approval-1"]')
    wait(page, ".approval-sheet #approval-title")
    wait(page, ".approval-opt")
    shot(page, "built-02-approval")
    page.click('.approval-opt.primary')
    wait(page, ".approval-receipt")
    shot(page, "built-receipt-approved")
    page.click('[data-action="close-approval"]')
    wait(page, ".tabbar")
    page.evaluate("window.__HUTCH_HARNESS__.expireApproval('hutch-approval-1')")
    wait(page, '.task-group button[data-action="open-approval"][data-approval="hutch-approval-1"]')
    page.click('.task-group button[data-action="open-approval"][data-approval="hutch-approval-1"]')
    wait(page, ".approval-refusal")
    shot(page, "built-refusal-expired")
    page.click('[data-action="close-approval"]')
    wait(page, ".tabbar")
    page.click('[data-action="tab"][data-tab="computer"]')
    wait(page, ".computer-panel")
    shot(page, "built-09-computer")
    page.click('[data-action="open-assistants"]')
    wait(page, ".bot-row")
    shot(page, "built-16-assistants")
    page.click('[data-action="back-computer"]')
    wait(page, ".computer-panel")
    page.click('[data-action="open-settings"]')
    wait(page, ".list-panel")
    shot(page, "built-18-settings")
    page.click('[data-action="back-computer"]')
    page.evaluate("window.__HUTCH_HARNESS__.setOffline(true)")
    page.click('[data-action="tab"][data-tab="computer"]')
    wait(page, ".offline-banner")
    shot(page, "built-09-computer-offline")


def main() -> int:
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(headless=True, executable_path="/usr/bin/chromium")
        page = browser.new_page(viewport={"width": 390, "height": 844}, device_scale_factor=1)
        page.emulate_media(color_scheme="dark")
        page.add_init_script(MOCK)
        page.goto(WEB.as_uri())
        capture_paired_flow(page)
        capture_shell_screens(page)
        browser.close()
    (ROOT / "design" / "evidence" / "ui-checks.json").write_text(
        json.dumps(CHECKS, indent=2) + "\n", encoding="utf-8"
    )
    (ROOT / "design" / "evidence" / "ui-scroll-checks.json").write_text(
        json.dumps(SCROLL_CHECKS, indent=2) + "\n", encoding="utf-8"
    )
    print(f"captured {len(CHECKS)} screens, no overflow; {len(SCROLL_CHECKS)} scroll checks passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
