// Action classes no standing rule may authorise (daemon refuses them with
// `denied_barred_class` / `denied_send_not_reply`). The card must never offer
// a control the daemon will refuse. Mirrors the TUI rule in
// clients/tui/src/work/approval.rs `approve_class_offered`.
const BARRED_CLASSES = new Set(["pay", "sign", "delete", "send"]);

function listsDecision(options, decision) {
  if (!Array.isArray(options)) return false;
  return options.some((option) => option === decision || option?.decision === decision);
}

export function approveClassOffered(card) {
  if (!card) return false;
  if (BARRED_CLASSES.has(String(card.action_class || ""))) return false;
  return listsDecision(card.options, "approve_class");
}
