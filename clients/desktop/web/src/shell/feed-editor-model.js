// Pure helpers for the Feed instructions editor (Figma 18b). Everything here is
// derived from the two texts on screen: the saved document and the draft.

export function gutterText(content) {
  const count = String(content ?? "").split("\n").length;
  return Array.from({ length: count }, (_, index) => index + 1).join("\n");
}

function lineCounts(text) {
  const counts = new Map();
  for (const raw of String(text ?? "").split(/\r?\n/)) {
    const line = raw.trim();
    if (!line) continue;
    counts.set(line, (counts.get(line) || 0) + 1);
  }
  return counts;
}

function surplus(from, against) {
  let total = 0;
  for (const [line, count] of from) total += Math.max(0, count - (against.get(line) || 0));
  return total;
}

function plural(count, word) {
  return `${count} ${word}${count === 1 ? "" : "s"}`;
}

export function lineDiffSummary(saved, current) {
  const before = lineCounts(saved);
  const after = lineCounts(current);
  const added = surplus(after, before);
  const removed = surplus(before, after);
  const parts = [];
  if (added) parts.push(`${plural(added, "line")} added`);
  if (removed) parts.push(`${plural(removed, "line")} removed`);
  return { added, removed, text: parts.length ? parts.join(" · ") : "No changes yet" };
}

export function versionDate(savedAt) {
  if (savedAt === null || savedAt === undefined || savedAt === "") return "";
  const value = typeof savedAt === "number" ? savedAt * 1000 : Date.parse(savedAt);
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return "";
  return date.toLocaleDateString("en-US", { month: "short", day: "numeric" });
}
