const MAX_TEXT = 4000;

export function usd(value) {
  if (value === null || value === undefined || Number.isNaN(Number(value))) return "Unknown";
  return `$${Number(value).toFixed(8)}`;
}

export function moneyText(money) {
  if (!money) return "Not recorded";
  if (money.known === true && money.amount_usd !== null && money.amount_usd !== undefined) {
    return usd(money.amount_usd);
  }
  return "Unknown";
}

export function stateLabel(state) {
  switch (state) {
    case "completed":
      return "Finished";
    case "cancelled":
      return "Cancelled";
    case "interrupted":
      return "Interrupted";
    case "failed":
      return "Failed";
    case "waiting_approval":
      return "Waiting on you";
    case "running":
      return "Running";
    case "starting":
      return "Starting";
    default:
      return state || "Unknown";
  }
}

export function short(text, limit = MAX_TEXT) {
  const value = String(text ?? "");
  return value.length > limit ? `${value.slice(0, limit)}…` : value;
}
