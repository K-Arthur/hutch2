/* Plain-language daemon and confirmation refusals for mobile approvals. */
(function (root) {
  "use strict";

  const AM = root.HutchApprovalModels || {};
  const refusal = function (code, title, message) {
    return { kind: "refusal", code: code, title: title, message: message };
  };

  function refusalFrom(parsed) {
    const code = String((parsed && parsed.code) || "unknown");
    const message = String((parsed && parsed.message) || "");
    const lower = message.toLowerCase();
    const direct = {
      approval_not_found: ["This approval is no longer available",
        "It may have been withdrawn or decided on another device. Nothing was applied."],
      unreachable: ["Your computer is unreachable", "Nothing was sent. Try again when it is back."],
      unpaired: ["This phone is not paired", "Pair this phone again to decide approvals."],
      unauthorized: ["This phone needs pairing again", "The channel token is no longer accepted."],
      phone_signature_required: ["This phone could not verify the decision",
        "Nothing was applied. Try again; if it keeps happening, pair this phone again."],
      phone_signature_invalid: ["This phone could not verify the decision",
        "Nothing was applied. Try again; if it keeps happening, pair this phone again."],
      phone_device_not_paired: ["This phone is no longer paired",
        "Pair it with your computer again to decide approvals."],
      decision_replayed: ["This decision was already sent",
        "Hutch did not apply it twice. Check the run for the recorded outcome."],
      approval_expired: ["This approval expired",
        "Nothing was applied. The run is still parked on your computer."],
      approval_withdrawn: ["This approval was withdrawn",
        "The run ended or your computer withdrew it. Nothing was applied."],
      approval_already_decided: ["This approval was already decided",
        "A decision from another device was recorded first. Nothing was changed here."],
      approval_not_pending: ["This approval is not waiting", "Nothing was applied."],
      option_not_offered: ["That choice is not offered",
        "Refresh the approval and pick one of the options shown."],
      invalid_decision: ["That choice is not offered",
        "Refresh the approval and pick one of the options shown."],
      private_approval_not_available: ["Private run",
        "Private runs stay on your computer and are not decided from this phone."],
      private_approval_class_not_supported: ["Always allow is not available",
        "A private run cannot create a lasting rule. Allow once or deny."],
      proof_requires_once: ["Practice approvals allow once or deny",
        "A practice approval cannot create a lasting rule."],
      proposal_requires_once: ["This proposal allows once or deny",
        "It cannot create a lasting rule."],
      denied_barred_class: ["Always allow is not available",
        "This kind of step can never be always allowed. Allow once or deny."],
      denied_send_not_reply: ["Always allow is not available",
        "A new send cannot be always allowed. Allow once or deny."],
      denied_attachment_in_reply: ["Always allow is not available",
        "This reply has an attachment, so Always allow cannot be used here. Allow once or deny."],
      invalid_standing_rule: ["Always allow was refused",
        "That lasting rule was not accepted. Nothing was applied."],
      decision_bridge_unavailable: ["That did not go through", "Nothing was applied. Try again."],
    };
    if (direct[code]) return refusal(code, direct[code][0], direct[code][1]);
    if (code === "approval_decision_failed") return fromDecisionFailure(message, lower);
    return refusal(code, "That did not go through", "Nothing was applied. Try again.");
  }

  function fromDecisionFailure(message, lower) {
    if (lower.includes("expired")) {
      return refusal("approval_expired", "This approval expired",
        "Nothing was applied. The run is still parked on your computer.");
    }
    if (lower.includes("withdrawn")) {
      return refusal("approval_withdrawn", "This approval was withdrawn",
        "The run ended or your computer withdrew it. Nothing was applied.");
    }
    if (lower.includes("already ")) {
      return refusal("approval_already_decided", "This approval was already decided",
        "A decision from another device was recorded first. Nothing was changed here.");
    }
    if (lower.includes("unknown approval")) {
      return refusal("approval_not_found", "This approval is no longer available",
        "It may have been withdrawn or decided on another device. Nothing was applied.");
    }
    return refusal("approval_decision_failed", "Your computer refused this decision",
      "Nothing was applied. Check the run on your computer.");
  }

  function refusalForState(approval) {
    if (approval && approval.state === "expired") {
      return refusal("approval_expired", "This approval expired",
        "Nothing was applied. The run is still parked on your computer.");
    }
    if (approval && approval.state === "withdrawn") {
      return refusal("approval_withdrawn", "This approval was withdrawn",
        "The run ended or your computer withdrew it. Nothing was applied.");
    }
    return refusal("approval_not_pending", "This approval is not waiting", "Nothing was applied.");
  }

  function isConfirmationStop(code) {
    return ["confirmation_cancelled", "confirmation_failed", "confirmation_unavailable",
      "confirmation_busy"].includes(code);
  }

  function confirmationNotice(parsed) {
    const code = parsed && parsed.code;
    const message = parsed && parsed.message ? String(parsed.message).trim() : "";
    if (code === "confirmation_cancelled") return "Confirmation was cancelled. Nothing was sent.";
    if (code === "confirmation_failed") return "That did not match. Nothing was sent. Try again.";
    if (code === "confirmation_busy") return "A confirmation is already open. Finish it first.";
    if (code === "confirmation_unavailable") {
      return message || "Confirmation is unavailable on this phone; nothing was sent.";
    }
    return message || "Nothing was sent.";
  }

  Object.assign(AM, {
    refusal,
    refusalFrom,
    refusalForState,
    isConfirmationStop,
    confirmationNotice,
  });
  root.HutchApprovalModels = AM;
  if (typeof module !== "undefined" && module.exports) module.exports = AM;
})(typeof window !== "undefined" ? window : globalThis);
