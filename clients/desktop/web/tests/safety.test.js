import test from "node:test";
import assert from "node:assert/strict";
import { approveClassOffered } from "../src/shell/approval-options.js";
import { approvalCardHtml } from "../src/shell/approval-view.js";
import { renderEditBox } from "../src/shell/edit-message.js";

const OPTIONS = ["approve_once", "approve_class", "deny"];

function card(overrides = {}) {
  return {
    id: "ap-1",
    state: "pending",
    action_class: "write",
    options: OPTIONS,
    what: { title: "Save the report", text: "Write report.md" },
    why: { text: "You asked for it" },
    consequence: { text: "A file changes" },
    cost: { status: "known", text: "$0.01" },
    requested_at: "2026-12-23T09:00:00Z",
    expires_at: "2026-12-23T09:30:00Z",
    batching: {},
    recommendation: {},
    ...overrides,
  };
}

test("approve class is offered only when the daemon lists it for a non-barred class", () => {
  assert.equal(approveClassOffered(card()), true);
  assert.equal(approveClassOffered(card({ options: ["approve_once", "deny"] })), false);
  assert.equal(approveClassOffered(card({ options: undefined })), false);
  assert.equal(approveClassOffered(null), false);
});

test("approve class is never offered for pay, sign, delete or send actions", () => {
  for (const action_class of ["pay", "sign", "delete", "send"]) {
    assert.equal(approveClassOffered(card({ action_class })), false, action_class);
  }
});

test("approve class accepts decision objects as well as plain strings", () => {
  const options = [{ decision: "approve_once" }, { decision: "approve_class" }, { decision: "deny" }];
  assert.equal(approveClassOffered(card({ options })), true);
});

test("the inbox card only asks for the class button when it is offered", () => {
  assert.match(approvalCardHtml(card()), /\sclass-offered(?:=|\s|>)/);
  assert.doesNotMatch(approvalCardHtml(card({ action_class: "send" })), /class-offered/);
  assert.doesNotMatch(approvalCardHtml(card({ options: ["approve_once", "deny"] })), /class-offered/);
});

test("the edit box never puts message text or the assistant name into markup", () => {
  const hostile = `</textarea><img src=x onerror="alert(1)">`;
  const html = renderEditBox(hostile);
  assert.doesNotMatch(html, /<img/i);
  assert.match(html, /&lt;\/textarea&gt;&lt;img/);
  assert.match(html, /<textarea[^>]*><\/textarea>/);
  assert.match(html, /data-edit-save/);
  assert.match(html, /data-edit-cancel/);
});
