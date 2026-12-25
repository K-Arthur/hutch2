const FORMATS = { 1: "fcpxml", 2: "xmeml", 3: "otio", a: "all", A: "all" };
const INSPECTOR = { "[": "previous", "]": "next", d: "dismiss", D: "dismiss", Enter: "confirm" };

const isField = (tag) => /^(INPUT|TEXTAREA|SELECT)$/.test(tag || "");
const isControl = (tag) => /^(BUTTON|A|HUTCH-BUTTON)$/.test(tag || "");

/**
 * What a key press means in the Video studio, decided without touching the page.
 * `overlay` is "qc", "revise" or "queue" while one is open; the plan shortcuts
 * only apply when focus is inside the plan card and the plan needs the person.
 * Returns null when the key is not ours.
 */
export function keyIntent(event) {
  const { key, tag, overlay, menuOpen, onPlanCard, planPhase, draftFirst } = event;
  if (overlay) {
    if (key === "Tab") return { type: "trap", back: Boolean(event.shift) };
    if (key === "Escape") return { type: "close-overlay", overlay };
    if (overlay === "qc" && !isField(tag) && !isControl(tag) && INSPECTOR[key]) return { type: "inspector", action: INSPECTOR[key] };
    return null;
  }
  if (menuOpen) {
    if (key === "Escape") return { type: "menu-close" };
    if (FORMATS[key]) return { type: "export", format: FORMATS[key] };
    return null;
  }
  if (!onPlanCard || planPhase !== "needs_you" || isField(tag) || isControl(tag)) return null;
  if (key === "Enter" && (event.meta || event.ctrl)) return { type: "plan", action: "approve-render" };
  if (key === "Enter") return { type: "plan", action: draftFirst === false ? "approve-render" : "approve-draft" };
  if (key === "Escape") return { type: "plan", action: "reject" };
  return null;
}
