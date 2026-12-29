import test from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
require("../web/approval-models.js");
const AM = require("../web/approval-refusals.js");

const NOW = Date.parse("2026-12-17T10:04:30.000Z");

function sample(overrides = {}) {
  return Object.assign({
    id: "hutch-approval-1",
    run_id: "run-mail",
    state: "pending",
    action: { class: "send", tool: "send_email" },
    target: { kind: "recipient", value: "dana@harbourlane.co" },
    command: null,
    summary: "Send the venue reply to Dana Okafor",
    summary_truncated: false,
    cost_so_far: { known: true, amount_usd: 0.12, basis: "hutch_computed" },
    options: [
      { decision: "approve_once", label: "Approve once" },
      { decision: "approve_class", label: "Always allow this class" },
      { decision: "deny", label: "Deny" },
    ],
    requested_at: "2026-12-17T10:00:00.000Z",
    expires_at: "2026-12-17T10:05:00.000Z",
    policy_reason: "park_new_consequential_action",
    intent_flag: null,
  }, overrides);
}

test("options come from the daemon list and keep its labels and order", () => {
  const three = AM.optionLayout(sample());
  assert.equal(three.primary.decision, "approve_once");
  assert.deepEqual(three.pair.map((item) => item.decision), ["approve_class", "deny"]);
  assert.equal(three.pair[0].label, "Always allow this class");

  const two = AM.optionLayout(sample({
    options: [
      { decision: "deny", label: "No thanks" },
      { decision: "approve_once", label: "Yes once" },
    ],
  }));
  assert.equal(two.primary, null);
  assert.deepEqual(two.pair.map((item) => item.decision), ["deny", "approve_once"]);
  assert.equal(two.pair[0].label, "No thanks");

  const one = AM.optionLayout(sample({ options: [{ decision: "deny", label: "Deny" }] }));
  assert.equal(one.primary.decision, "deny");
  assert.deepEqual(one.pair, []);
  assert.deepEqual(AM.optionLayout(sample({ options: [] })), { primary: null, pair: [] });
  assert.equal(AM.optionOffered(sample(), "approve_class"), true);
  assert.equal(AM.optionOffered(sample(), "approve_once"), true);
  assert.equal(AM.optionOffered(sample({ options: [{ decision: "deny", label: "Deny" }] }), "approve_once"), false);
});

test("sheet copy stays truthful for run context and practice", () => {
  const item = sample();
  assert.equal(AM.actionPhrase(item), "send an email");
  assert.equal(AM.approvalTitle(item, "Mail"), "Mail wants to send an email");
  assert.equal(AM.approvalSubtitle(item, { prompt: "In Lisbon workshop venue" }, NOW),
    "In Lisbon workshop venue · waiting 4 min");
  assert.equal(AM.expiryLabel(item.expires_at, NOW), "expires in 1 min");
  assert.equal(AM.expiryLabel(item.expires_at, Date.parse("2026-12-17T10:06:00Z")), "expired");
  assert.equal(AM.costText(item.cost_so_far), "$0.12 spent on this run so far");
  assert.equal(AM.costText({ known: true, amount_usd: 0 }), "No cost");
  assert.equal(AM.costText({ known: false }), "Cost unknown");
  const practice = sample({
    id: "hutch-approval-9", run_id: "push-proof", action: { class: "other", tool: "push.proof" },
    policy_reason: "push_proof", options: [{ decision: "approve_once", label: "Approve once" }, { decision: "deny", label: "Deny" }],
  });
  assert.equal(AM.isPractice(practice), true);
  assert.equal(AM.approvalTitle(practice, "Hutch"), "Hutch wants to add a reminder");
  assert.equal(AM.approvalSubtitle(practice, null, NOW), "Practice · nothing will happen");
  assert.equal(AM.receiptNote(practice, { decision: "approve_once" }), "Practice complete. No run was changed.");
});

test("policy and intent-checker outcomes are visible in plain language", () => {
  const notes = AM.policyNotes(sample({ intent_flag: "goal mismatch near deadline" }));
  assert.equal(notes.length, 2);
  assert.ok(notes[0].text.includes("asking first"));
  assert.equal(notes[1].tone, "warning");
  assert.ok(notes[1].text.includes("goal mismatch near deadline"));
  assert.ok(notes[1].text.includes("override the flag"));
  assert.equal(AM.policyReasonText("park_cost_unknown"), "The cost is unknown, so Hutch is asking first.");
  assert.equal(AM.policyReasonText("something_new"), "Hutch is waiting for your decision before it continues.");
});

test("every daemon refusal maps to a plain message", () => {
  const cases = {
    approval_not_found: "no longer available",
    unreachable: "unreachable",
    unpaired: "not paired",
    unauthorized: "pairing again",
    phone_signature_required: "could not verify",
    phone_signature_invalid: "could not verify",
    phone_device_not_paired: "no longer paired",
    decision_replayed: "already sent",
    approval_expired: "expired",
    private_approval_class_not_supported: "allow once or deny",
    proof_requires_once: "Practice approvals",
    proposal_requires_once: "lasting rule",
    denied_barred_class: "never be always allowed",
    denied_send_not_reply: "new send",
    invalid_standing_rule: "not accepted",
  };
  for (const [code, phrase] of Object.entries(cases)) {
    const mapped = AM.refusalFrom({ code, message: "" });
    const hay = `${mapped.title} ${mapped.message}`.toLowerCase();
    assert.ok(hay.includes(phrase.toLowerCase()), `${code} -> ${mapped.title} / ${mapped.message}`);
    assert.equal(mapped.kind, "refusal");
  }
  const expiredMessage = AM.refusalFrom({
    code: "approval_decision_failed",
    message: "approval hutch-approval-1 expired; it fails closed",
  });
  assert.equal(expiredMessage.code, "approval_expired");
  assert.equal(expiredMessage.title, "This approval expired");
  assert.ok(expiredMessage.message.includes("Nothing was applied"));

  const already = AM.refusalFrom({
    code: "approval_decision_failed",
    message: "approval hutch-approval-1 is already approved",
  });
  assert.equal(already.code, "approval_already_decided");

  const privateClass = AM.refusalFrom({ code: "private_approval_class_not_supported", message: "" });
  assert.equal(privateClass.title, "Always allow is not available");
  assert.ok(privateClass.message.includes("private run"));

  assert.equal(AM.refusalForState({ state: "expired" }).code, "approval_expired");
  assert.equal(AM.refusalForState({ state: "withdrawn" }).code, "approval_withdrawn");
  assert.equal(AM.isPrivateApproval({ id: "private-approval-1", run_id: "private-1" }), true);
});

test("confirmation policy and cancel, failure and unavailable notices", () => {
  assert.equal(AM.confirmationRequired("every", "write"), true);
  assert.equal(AM.confirmationRequired("every", "send"), true);
  assert.equal(AM.confirmationRequired("sending_payments", "write"), false);
  assert.equal(AM.confirmationRequired("sending_payments", "send"), true);
  assert.equal(AM.confirmationRequired("sending_payments", "pay"), true);
  assert.equal(AM.isConfirmationStop("confirmation_cancelled"), true);
  assert.equal(AM.isConfirmationStop("approval_expired"), false);
  assert.ok(AM.confirmationNotice({ code: "confirmation_cancelled" }).includes("Nothing was sent"));
  assert.ok(AM.confirmationNotice({ code: "confirmation_failed" }).includes("Nothing was sent"));
  assert.ok(AM.confirmationNotice({ code: "confirmation_unavailable", message: "Set a screen lock" }).includes("screen lock"));
});

test("queued decisions show a truthful waiting receipt", () => {
  const queued = { state: "queued", queued: true, decision: "approve_once" };
  assert.equal(AM.isQueued(queued), true);
  assert.equal(AM.receiptTitle(queued), "Waiting to send");
  assert.equal(AM.receiptOrigin(queued), "Decided on this phone");
  assert.ok(AM.receiptNote(sample(), queued).includes("sent once"));
  assert.equal(AM.isQueued({ state: "approved" }), false);
});

test("receipts name the decision and the device that made it", () => {
  const result = {
    state: "approved", decision: "approve_once", decided_by: "phone",
    decided_at: "2026-12-17T10:04:40.000Z", standing_rule_id: null,
  };
  assert.equal(AM.receiptTitle(result), "Allowed once");
  assert.equal(AM.receiptOrigin(result), "Decided on this phone");
  assert.equal(AM.receiptOrigin({ decided_by: "client" }), "Decided on another device");
  assert.equal(AM.receiptTitle({ state: "denied", decision: "deny" }), "Denied");
  assert.equal(AM.receiptTitle({ decision: "approve_class" }), "Allowed for this class");
  const ruled = { decision: "approve_class", standing_rule_id: "rule-1" };
  assert.ok(AM.receiptNote(sample(), ruled).includes("Always allow is now on"));
  for (const text of [
    AM.consequence(sample({ action: { class: "sign" } })),
    AM.actionPhrase(sample({ action: { class: "sign" } })),
    AM.refusalFrom({ code: "phone_signature_invalid" }).message,
  ]) {
    assert.equal(/\bsign(ed|ing)?\b/i.test(text), false, text);
  }
});


test("a computer approval keeps the picture and hides allow_run on the phone", () => {
  const item = sample({
    kind: "computer",
    action: { class: "network", tool: "hutch.computer_click" },
    options: [
      { decision: "approve_once", label: "Allow once" },
      { decision: "allow_run", label: "Allow on this site for this run" },
      { decision: "deny", label: "Deny" },
    ],
    computer: {
      sentence: "Click “Add to cart” on shop.example.com",
      class: "network",
      actor: "Research",
      intent: "check the oak desk",
      target: { role: "button", name: "Add to cart", url: "https://shop.example.com/item/42" },
      screenshot: null,
    },
  });
  assert.equal(AM.isComputer(item), true);
  assert.equal(AM.approvalTitle(item, "Research"), "Research wants to click");
  assert.equal(AM.computerAlt(item), "Screenshot of https://shop.example.com/item/42 with the Add to cart button outlined");
  const layout = AM.optionLayout(item);
  assert.equal(layout.primary.decision, "approve_once");
  assert.equal(layout.primary.label, "Allow once");
  assert.deepEqual(layout.pair.map((option) => option.decision), ["deny"]);
  assert.equal(AM.optionOffered(item, "allow_run"), true);
  assert.equal(AM.optionLayout(sample({ options: [{ decision: "allow_run", label: "x" }] })).primary, null);
});
