import test from "node:test";
import assert from "node:assert/strict";
import { fieldsFrom, scheduleFrom, formFrom, nextTimesWords, renderEditor } from "../src/shell/views/routine-editor.js";

const research = [{ id: "research", name: "Research" }, { id: "mail", name: "Mail" }];

test("a new routine starts on weekdays at 09:00 for the first assistant, off", () => {
  const f = fieldsFrom(null, "research");
  assert.equal(f.agent, "research");
  assert.equal(f.when, "schedule");
  assert.equal(f.preset, "weekdays");
  assert.deepEqual(scheduleFrom(f).expression, "0 9 * * 1-5");
  const form = formFrom({ ...f, name: " Order page check ", instruction: " Check it " });
  assert.equal(form.name, "Order page check");
  assert.equal(form.instruction, "Check it");
  assert.equal(form.turn_on, false);
  assert.equal(form.routine_id, null);
  assert.equal(form.stagger_seconds, 0);
});

test("schedule presets become cron in the chosen time zone", () => {
  const base = { ...fieldsFrom(null, "research"), timezone: "America/Cambridge_Bay", time: "08:30" };
  assert.deepEqual(scheduleFrom({ ...base, preset: "daily" }), { kind: "cron", expression: "30 8 * * *", timezone: "America/Cambridge_Bay" });
  assert.equal(scheduleFrom({ ...base, preset: "weekly", weekday: "5" }).expression, "30 8 * * 5");
  assert.equal(scheduleFrom({ ...base, preset: "custom", cron: " */5 * * * * " }).expression, "*/5 * * * *");
});

test("every, once and manual become the daemon's kinds", () => {
  const base = fieldsFrom(null, "research");
  assert.deepEqual(scheduleFrom({ ...base, when: "every", every_count: "2", every_unit: "hours" }), { kind: "every", seconds: 7200 });
  assert.throws(() => scheduleFrom({ ...base, when: "every", every_count: "0" }), /whole number/);
  assert.deepEqual(scheduleFrom({ ...base, when: "manual" }), { kind: "manual" });
  const once = scheduleFrom({ ...base, when: "once", once_at: "2027-01-01T16:00" });
  assert.equal(once.kind, "at");
  assert.match(once.at, /^2027-01-0[12]T\d\d:\d\d:00Z$/);
  assert.throws(() => scheduleFrom({ ...base, when: "once", once_at: "" }), /date and time/);
});

test("a saved routine fills the editor, and its schedule reads back the same", () => {
  const saved = { id: "grant-digest", name: "Grant calls digest", agent: "research", enabled: true, stagger_seconds: 300,
    schedule: { kind: "cron", expression: "0 16 * * 5", timezone: "America/Cambridge_Bay" },
    steps: [{ kind: "agent_turn", instruction: "Digest grant calls" }] };
  const f = fieldsFrom(saved);
  assert.equal(f.preset, "weekly");
  assert.equal(f.weekday, "5");
  assert.equal(f.time, "16:00");
  assert.equal(f.stagger, true);
  assert.equal(f.enabled, true);
  assert.deepEqual(scheduleFrom(f), saved.schedule);
  assert.equal(formFrom(f).routine_id, "grant-digest");
  assert.equal(formFrom(f).stagger_seconds, 300);
  const every = fieldsFrom({ ...saved, schedule: { kind: "every", seconds: 900 } });
  assert.deepEqual([every.when, every.every_count, every.every_unit], ["every", "15", "minutes"]);
  const odd = fieldsFrom({ ...saved, schedule: { kind: "cron", expression: "*/10 9-17 * * 1-5", timezone: "UTC" } });
  assert.deepEqual([odd.preset, odd.cron], ["custom", "*/10 9-17 * * 1-5"]);
});

test("the next three runs read in the routine's own time zone", () => {
  const lines = nextTimesWords(["2026-12-29T16:00:00Z", "2026-12-30T16:00:00Z", "2026-12-31T16:00:00Z", "x"], "America/Cambridge_Bay");
  assert.equal(lines.length, 3);
  assert.match(lines[0], /^Tue 29 Dec 09:00 (MST|GMT-7)$/);
});

test("the editor offers Turn on only while the routine is off, and escapes what it shows", () => {
  const off = renderEditor({ ...fieldsFrom(null, "research"), name: "<b>x</b>" }, research);
  assert.match(off, /data-turn-on-routine/);
  assert.match(off, /Draft · not on/);
  assert.ok(!off.includes("<b>x</b>"));
  const on = renderEditor({ ...fieldsFrom(null, "research"), enabled: true }, research);
  assert.ok(!on.includes("data-turn-on-routine"));
  assert.match(on, /data-save-routine/);
  const failed = renderEditor(fieldsFrom(null, "research"), research, { lines: [], error: "<i>bad cron</i>" });
  assert.match(failed, /&lt;i&gt;bad cron/);
});

test("the preview slot shows a note until there is enough to preview", async () => {
  const { previewHtml } = await import("../src/shell/views/routine-editor.js");
  assert.match(previewHtml({ lines: [], error: "", note: "Fill in the name" }), /modal-note">Fill in the name/);
  assert.match(previewHtml({ lines: ["Tue 29 Dec 09:00 MST"], error: "" }), /NEXT THREE RUNS\nTue 29 Dec 09:00 MST/);
});

test("multi-step Ask, Wait, condition and Notify serialize to the schema (Figma AQ09)", () => {
  const f = {
    ...fieldsFrom(null, "research"), name: "Order page check",
    steps: [
      { kind: "agent_turn", instruction: "Open the order page" },
      { kind: "wait", count: "10", unit: "minutes" },
      { kind: "condition", url: "https://example.test/orders" },
      { kind: "notify", text: "" },
    ],
  };
  const form = formFrom({ ...f, instruction: "Open the order page" });
  assert.deepEqual(form.steps, [
    { kind: "agent_turn", instruction: "Open the order page" },
    { kind: "wait", seconds: 600 },
    { kind: "condition", check: "page_changed", url: "https://example.test/orders" },
    { kind: "notify" },
  ]);
  assert.deepEqual(form.delivery, { conversation: true, feed: true, phone: "off", webhook: "off" });
  assert.deepEqual(form.failure_alert, { after_failures: 3, cooldown_seconds: 21600 });
  assert.deepEqual(form.triggers, []);
  assert.equal(form.retry.max_attempts, 3);
  assert.deepEqual(form.missed, { policy: "run_latest", late_limit_seconds: 3600 });
});

test("a webhook trigger and delivery feed choice serialize and survive a reload", () => {
  const saved = {
    id: "orders", name: "Orders", agent: "research", enabled: true,
    schedule: { kind: "manual" },
    triggers: [{ kind: "webhook", path: "/build" }, { kind: "watcher", source_id: "inbox" }],
    steps: [{ kind: "agent_turn", instruction: "Check" }],
    delivery: { conversation: true, feed: false, phone: "off", webhook: "off" },
    failure_alert: { after_failures: 2, cooldown_seconds: 3600 },
    retry: { max_attempts: 2, backoff_seconds: [30] },
    overlap: "skip",
    missed: { policy: "skip", late_limit_seconds: 1200 },
  };
  const f = fieldsFrom(saved);
  assert.equal(f.webhook_path, "/build");
  assert.equal(f.watcher_source, "inbox");
  assert.equal(f.delivery_feed, false);
  const form = formFrom(f);
  assert.deepEqual(form.triggers, [{ kind: "webhook", path: "/build" }, { kind: "watcher", source_id: "inbox" }]);
  assert.equal(form.delivery.feed, false);
  assert.deepEqual(form.failure_alert, { after_failures: 2, cooldown_seconds: 3600 });
  assert.equal(form.overlap, "skip");
});

test("conversation delivery is a checkbox on the editor and serializes both ways (Figma AI04)", () => {
  const html = renderEditor(fieldsFrom(null, "research"), research);
  assert.match(html, /name="delivery_conversation" checked/);
  const saved = { id: "orders", name: "Orders", agent: "research", schedule: { kind: "manual" },
    steps: [{ kind: "agent_turn", instruction: "Check" }],
    delivery: { conversation: false, feed: true, phone: "off", webhook: "off" } };
  const f = fieldsFrom(saved);
  assert.equal(f.delivery_conversation, false);
  assert.equal(formFrom(f).delivery.conversation, false);
  assert.match(renderEditor(f, research), /name="delivery_conversation"> Off/);
  assert.equal(formFrom({ ...f, delivery_conversation: true }).delivery.conversation, true);
});

test("a condition with no page shows Fix one thing first with Go to condition", async () => {
  const { problemsFrom } = await import("../src/shell/views/routine-steps.js");
  const f = {
    ...fieldsFrom(null, "research"), name: "Order page check",
    steps: [{ kind: "agent_turn", instruction: "Open" }, { kind: "condition", url: "" }, { kind: "notify" }],
  };
  const problems = problemsFrom(f);
  assert.equal(problems[0].code, "condition_needs_page");
  assert.equal(problems[0].step, 1);
  const html = renderEditor(f, research, { lines: [], error: "" }, problems);
  assert.match(html, /Fix one thing first/);
  assert.match(html, /needs a page to compare with/i);
  assert.match(html, /Go to condition/);
  assert.match(html, /1 thing to fix/);
  assert.match(html, /Phone<\/span><span class="routine-muted">Not in this version/);
});
