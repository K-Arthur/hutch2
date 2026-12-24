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
  assert.ok(!html.includes("on its own"), "a routine does not share its pause");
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
