import test from "node:test";
import assert from "node:assert/strict";
import { renderRoutines } from "../src/shell/views/routines.js";

const mail = { id: "mail", name: "Mail", resident: "bean" };

const routine = {
  id: "routine-1",
  source: "routine",
  name: "Morning digest",
  assistant_id: "mail",
  schedule: "Weekdays 9:00 AM",
  status: "Active",
  enabled: true,
  toggle_scope: "routine",
};

const assistantSchedule = {
  id: "bot-cron-mail",
  source: "bot",
  name: "Mail schedule",
  assistant_id: "mail",
  assistant_name: "Mail",
  schedule: "0 9 * * 1-5 (UTC)",
  status: "Active",
  enabled: true,
  toggle_scope: "assistant",
};

test("no routine row has a disabled toggle, whatever owns the schedule", () => {
  const html = renderRoutines([routine, assistantSchedule], [mail]);
  assert.equal((html.match(/data-toggle-routine=/g) || []).length, 2);
  assert.ok(!/\sdisabled[\s>=]/.test(html), "a toggle that does nothing is a dead control");
});

test("a routine's toggle says it pauses the routine", () => {
  const html = renderRoutines([routine], [mail]);
  assert.match(html, /title="Pause routine"/);
  assert.match(html, /aria-checked="true"/);
  assert.ok(!html.includes("Pauses everything"), "a routine does not share its pause");
});

test("an assistant's own schedule row says the whole assistant pauses", () => {
  const html = renderRoutines([assistantSchedule], [mail]);
  assert.match(html, /Pauses everything Mail does on its own/);
  assert.match(html, /title="Pause Mail: its schedule and triggers stop together"/);
});

test("a paused row reads as paused and offers to resume", () => {
  const paused = { ...assistantSchedule, status: "Paused", enabled: false };
  const html = renderRoutines([paused], [mail]);
  assert.match(html, /routine-status">Paused</);
  assert.match(html, /aria-checked="false"/);
  assert.match(html, /title="Resume Mail: its schedule and triggers start together"/);
  assert.match(html, /data-enabled="false"/);
});

test("the assistant's name in the note is escaped", () => {
  const nasty = { ...assistantSchedule, assistant_id: "x", assistant_name: '<img src=x onerror=alert(1)>' };
  const html = renderRoutines([nasty], []);
  assert.ok(!html.includes("<img"), html);
});

const file = {
  id: "file:morning-brief",
  routine_id: "morning-brief",
  source: "routine_file",
  name: "Morning brief",
  assistant_id: "mail",
  assistant_name: "Mail",
  schedule: "Every day at 08:00",
  next_fire_at: "2026-12-29T15:00:00Z",
  last_result: { run: "Ran", result: "Succeeded", tone: "ok", at: "2026-12-28T15:00:00Z", manual: false, detail: null },
  status: "Active",
  enabled: true,
  toggle_scope: "routine",
  can_change: true,
};

test("a routine file shows when, next run, last result, Run now and its toggle (Figma AQ08)", () => {
  const now = new Date("2026-12-28T20:00:00Z");
  const html = renderRoutines([{ ...file, steps_count: 4, when: "Every day at 08:00", last_firing_id: "f1" }], [mail], now);
  assert.match(html, /routine-when" role="cell">Every day at 08:00</);
  assert.match(html, /routine-next" role="cell">Tomorrow \d\d:\d\d</);
  assert.match(html, /data-tone="ok"><\/span>Succeeded/);
  assert.match(html, /4 steps/);
  assert.match(html, /data-open-routine-run="morning-brief"[\s\S]*?data-firing="f1"/);
  assert.match(html, /data-run-routine="file:morning-brief"/);
  assert.match(html, /data-toggle-routine="file:morning-brief"/);
  assert.match(html, /role="columnheader">Last result</);
});

test("the list adds Running and Waiting for you filters and a search field (Figma AQ08)", () => {
  const running = { ...file, id: "file:run", last_result: { run: "Running", result: null, tone: "warn", at: null, detail: "Ask" } };
  const waiting = { ...file, id: "file:wait", waiting_for_you: true, last_result: { run: "Waiting for you", result: null, tone: "warn", at: null, detail: "approval parked" } };
  const html = renderRoutines([file, running, waiting], [mail]);
  assert.match(html, /data-routine-filter="running"[^>]*>Running <span class="routine-filter-count">1</);
  assert.match(html, /data-routine-filter="waiting"[^>]*>Waiting for you <span class="routine-filter-count">1</);
  assert.match(html, /data-routine-search/);
  assert.match(html, /data-routine-id="file:run"[\s\S]*?data-running="true"/);
  assert.match(html, /data-routine-id="file:wait"[\s\S]*?data-waiting="true"/);
  assert.match(html, /3 routines: 3 on, 1 running, 0 failing, 1 waiting for you, 0 paused/);
});

test("filters count all, on, failing and paused rows", () => {
  const failed = { ...file, id: "file:digest", last_result: { run: "Failed", result: null, tone: "bad", at: null, detail: "attempt 3" } };
  const paused = { ...file, id: "file:off", enabled: false, status: "Paused", last_result: null };
  const html = renderRoutines([file, failed, paused, assistantSchedule], [mail]);
  assert.match(html, /data-routine-filter="all"[^>]*>All <span class="routine-filter-count">4</);
  assert.match(html, /data-routine-filter="on"[^>]*>On <span class="routine-filter-count">3</);
  assert.match(html, /data-routine-filter="failing"[^>]*>Failing <span class="routine-filter-count">1</);
  assert.match(html, /data-routine-filter="paused"[^>]*>Paused <span class="routine-filter-count">1</);
  assert.match(html, /data-routine-id="file:digest"[\s\S]*?data-on="true" data-failing="true"/);
  assert.match(html, /routine-failing-icon" data-tone="bad" role="img" aria-label="Last run failed"/);
  assert.match(html, /data-routine-id="file:off"[\s\S]*?routine-next" role="cell">Paused</);
});

test("with Hutch stopped a routine file reads but offers nothing to change (Figma AJ01)", () => {
  const html = renderRoutines([{ ...file, can_change: false, next_fire_at: null, last_result: null }], [mail]);
  assert.match(html, /Hutch is not running/);
  assert.ok(!html.includes("data-run-routine"), "Run now with no engine");
  assert.ok(!html.includes('data-toggle-routine="file:'), "a toggle that cannot work");
  assert.match(html, /Read only/);
  assert.match(html, /Shown when Hutch is running/);
  assert.ok(!html.includes("Not run yet"), "the runs are not known while Hutch is stopped");
});

test("a routine file's name and detail are escaped", () => {
  const nasty = { ...file, name: "<script>x</script>", last_result: { ...file.last_result, detail: "<b>" } };
  const html = renderRoutines([nasty], [mail]);
  assert.ok(!html.includes("<script>"), html);
  assert.ok(!html.includes("<b>"), html);
});

test("next run reads as today, tomorrow or a date", async () => {
  const { nextRunWords } = await import("../src/shell/views/routines.js");
  const now = new Date(2026, 11, 28, 10, 0);
  assert.match(nextRunWords(new Date(2026, 11, 28, 18, 30).toISOString(), now), /^Today 18:30$/);
  assert.match(nextRunWords(new Date(2026, 11, 29, 8, 0).toISOString(), now), /^Tomorrow 08:00$/);
  assert.match(nextRunWords(new Date(2027, 0, 1, 16, 0).toISOString(), now), /16:00$/);
  assert.equal(nextRunWords("", now), "");
  assert.equal(nextRunWords("not a time", now), "");
});

test("a retrying routine says when it will try again, in this computer's time", () => {
  const now = new Date(2026, 11, 28, 10, 0);
  const retrying = { ...file, last_result: { run: "Retrying", result: null, tone: "warn", at: new Date(2026, 11, 28, 9, 55).toISOString(),
    manual: true, detail: "attempt 2", retry_at: new Date(2026, 11, 28, 10, 15).toISOString() } };
  const html = renderRoutines([retrying], [mail], now);
  assert.match(html, /Today 09:55 · run now · attempt 2 · retry at 10:15/);
  assert.ok(!/retry at 20\d\d-/.test(html), "a raw timestamp");
});

test("with Hutch stopped an assistant's schedule row offers no toggle either", () => {
  const html = renderRoutines([{ ...assistantSchedule, can_change: false }], [mail]);
  assert.ok(!html.includes("data-toggle-routine"), html);
  assert.match(html, /Hutch is not running/);
});
