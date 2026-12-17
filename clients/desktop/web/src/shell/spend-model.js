export const ACTION_CLASSES = [
  "read",
  "write",
  "send",
  "pay",
  "sign",
  "delete",
  "network",
  "execute",
  "install",
  "configure",
  "other",
];

export function usd(value) {
  if (value === null || value === undefined || !Number.isFinite(Number(value))) return "Unknown";
  return `$${Number(value).toFixed(8)}`;
}

export function shortUsd(value) {
  if (value === null || value === undefined || !Number.isFinite(Number(value))) return "Unknown";
  const amount = Number(value);
  if (amount === 0) return "$0.00";
  return amount >= 0.01 ? `$${amount.toFixed(2)}` : `$${amount.toFixed(4)}`;
}

export function signedUsd(value) {
  if (value === null || value === undefined || !Number.isFinite(Number(value))) return "Unknown";
  const amount = Number(value);
  if (amount === 0) return usd(0);
  return `${amount > 0 ? "+" : "-"}${usd(Math.abs(amount))}`;
}

export function rollupKind(group) {
  if (!group || Number(group.cost_records || 0) === 0) return "empty";
  if (group.pricing_available === true && group.spent_usd !== null && group.spent_usd !== undefined) {
    return "known";
  }
  return "unknown";
}

export function knownSubtotal(group) {
  const value = group?.known_subtotal_usd;
  if (value === null || value === undefined) return null;
  const number = Number(value);
  return Number.isFinite(number) ? number : null;
}

export function rollupText(group) {
  const kind = rollupKind(group);
  if (kind === "empty") return "No cost records";
  if (kind === "known") return usd(group.spent_usd);
  const parts = ["Unknown"];
  const subtotal = knownSubtotal(group);
  if (subtotal !== null) parts.push(`known subtotal ${usd(subtotal)}`);
  const count = Number(group.unpriced_records || 0);
  const tokens = Number(group.unpriced_tokens || 0);
  if (count > 0) {
    parts.push(`${count} unpriced record${count === 1 ? "" : "s"} (${tokens} unpriced token${tokens === 1 ? "" : "s"})`);
  }
  return parts.join(" · ");
}

export function rollupNote(group) {
  const kind = rollupKind(group);
  if (kind === "empty") return "No cost records in this grouping.";
  if (kind === "unknown") return "Unknown cost is never zero. The known subtotal counts priced records only; unpriced records are counted beside it.";
  return `Computed by Hutch from ${Number(group.cost_records || 0)} cost record${Number(group.cost_records || 0) === 1 ? "" : "s"}.`;
}

export function capGoverned(spend) {
  const runs = (spend?.runs || []).filter((group) => Number(group.cost_records || 0) > 0);
  let perRun = "No run spend recorded";
  if (runs.length > 0) {
    const priced = runs.filter((group) => rollupKind(group) === "known");
    const unknown = runs.length - priced.length;
    if (priced.length > 0) {
      const highest = priced.reduce((best, item) =>
        item.spent_usd > best.spent_usd ? item : best,
      );
      perRun = `Highest run: ${usd(highest.spent_usd)}`;
      if (unknown > 0) perRun += ` · ${unknown} run${unknown === 1 ? "" : "s"} with unpriced records (unknown)`;
    } else {
      perRun = `Unknown · ${unknown} run${unknown === 1 ? "" : "s"} with unpriced records`;
    }
  }
  const days = (spend?.days || [])
    .filter((group) => Number(group.cost_records || 0) > 0)
    .slice()
    .sort((left, right) => String(left.scope_id).localeCompare(String(right.scope_id)));
  const latest = days[days.length - 1];
  const perDay = latest ? `${latest.scope_id}: ${rollupText(latest)}` : "No day spend recorded";
  const actionClasses = {};
  for (const actionClass of ACTION_CLASSES) {
    const group = spend?.action_classes?.[actionClass];
    actionClasses[actionClass] =
      !group || Number(group.cost_records || 0) === 0
        ? "No spend recorded"
        : rollupText(group);
  }
  return { per_run: perRun, per_day: perDay, action_classes: actionClasses };
}

export function formatCapInput(value) {
  if (value === null || value === undefined) return "";
  return String(value);
}

export function parseCapInput(text) {
  const value = String(text ?? "").trim();
  if (value === "") return { ok: true, value: null };
  if (!/^(?:\d+\.?\d*|\.\d+)$/.test(value)) {
    return { ok: false, message: "Enter a non-negative number in USD, or leave blank for no cap." };
  }
  const parsed = Number(value);
  if (!Number.isFinite(parsed) || parsed < 0) {
    return { ok: false, message: "Enter a non-negative number in USD, or leave blank for no cap." };
  }
  return { ok: true, value: parsed };
}

export function buildCapsBody(parsed) {
  const classes = {};
  for (const [name, value] of Object.entries(parsed.classes || {})) {
    if (value !== null) classes[name] = value;
  }
  return {
    per_run_usd: parsed.per_run,
    per_day_usd: parsed.per_day,
    per_action_class_usd: classes,
  };
}

export function todaySummary(spend, today) {
  if (!spend) return { text: "…", capText: "", ratio: 0, kind: "loading" };
  if (spend.available !== true) return { text: "Unavailable", capText: "", ratio: 0, kind: "unavailable" };
  const day = (spend.days || []).find((group) => group.scope_id === today);
  const cap = spend.caps?.available === true ? spend.caps.caps?.per_day_usd : null;
  const capText = cap === null || cap === undefined ? "" : ` / ${shortUsd(cap)}`;
  if (!day || Number(day.cost_records || 0) === 0) {
    return { text: "No spend today", capText, ratio: 0, kind: "empty" };
  }
  const kind = rollupKind(day);
  const text = kind === "known" ? shortUsd(day.spent_usd) : "Unknown";
  const ratio =
    kind === "known" && cap !== null && cap !== undefined && Number(cap) > 0
      ? Math.max(0, Math.min(1, Number(day.spent_usd) / Number(cap)))
      : 0;
  return { text, capText, ratio, kind };
}
