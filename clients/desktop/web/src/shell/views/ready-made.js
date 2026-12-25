// Ready-made assistants (Studio, Planner): the list in Add an assistant and the
// first-use skill review that follows adding one. Loaded only when the Add an
// assistant dialog opens, so it costs nothing at warm start.
//
// Adding writes the assistant and its skills and allows nothing. Each skill is
// read here, by the person, and allowed one at a time through the same gate the
// Add-ons page uses.
import { avatar, escapeHtml as esc } from "../util.js";

const DIGEST_SHOWN = 16;

export function readyMadeListHtml(items, loadError = "") {
  if (loadError) {
    return `<p class="form-error" role="alert" data-load-error="ready-made">Can't load the ready-made list. ${esc(loadError)}</p>`;
  }
  const rows = (Array.isArray(items) ? items : []).map(rowHtml).join("");
  if (!rows) return "";
  return `<section class="ready-made" aria-labelledby="ready-made-heading">
    <h3 class="ready-made-heading" id="ready-made-heading">Or start from a ready-made one</h3>
    <ul class="ready-made-list" role="list">${rows}</ul>
  </section>`;
}

// The daemon's face ids for ready-made assistants (triangle, pebble) are resident names.
function rowHtml(item) {
  const action = item.added
    ? '<hutch-badge tone="neutral">Added</hutch-badge>'
    : `<hutch-button kind="secondary" size="sm" data-ready-made-add="${esc(item.id)}" aria-label="Add ${esc(item.name)}">Add</hutch-button>`;
  return `<li class="ready-made-row">
    ${avatar(item.face, "idle", "md", true, item.name)}
    <div class="ready-made-text">
      <strong>${esc(item.name)}</strong>
      <span>${esc(item.summary)}</span>
    </div>
    ${action}
  </li>`;
}

function contentsLine(skill) {
  const files = Array.isArray(skill.contents) ? skill.contents : [];
  if (!files.length) return "";
  const scripts = Array.isArray(skill.scripts) ? skill.scripts.length : 0;
  const names = files.map((file) => file.path || file.name || "file").join(", ");
  return `<p class="settings-hint">Folder contents (${files.length}): ${esc(names)} · ${scripts ? `${scripts} script${scripts === 1 ? "" : "s"}` : "no scripts"}</p>`;
}

export function reviewDialogHtml({ assistant, title, skill, index, total }) {
  const digest = skill.digest || "";
  const tools = Array.isArray(skill.declared_tools) ? skill.declared_tools : [];
  const toolsLine = tools.length
    ? `<p class="settings-hint">Names these tools: ${esc(tools.join(", "))}</p>`
    : "";
  return `<div class="modal-card modal-card--wide" role="dialog" aria-modal="true" aria-labelledby="ready-made-review-title">
    <div class="modal-head">
      <div>
        <h2 class="modal-title" id="ready-made-review-title">${esc(assistant)} · ${esc(title)} · skill ${index + 1} of ${total}</h2>
        <p class="settings-hint">${esc(skill.path || "SKILL.md")}</p>
      </div>
      <button type="button" class="modal-close" data-review-skip aria-label="Close, not now">×</button>
    </div>
    <div class="modal-body">
      <div class="skill-gate-banner">
        <strong>First-use review required</strong>
        <p>Review these instructions before allowing ${esc(assistant)} to use this skill. Hutch remembers the fingerprint below. If the file changes, you are asked again.</p>
      </div>
      <pre class="skill-md-pre" tabindex="0" aria-label="Skill instructions">${esc(skill.instructions || "No instructions were loaded.")}</pre>
      ${toolsLine}
      ${contentsLine(skill)}
      <p class="settings-hint">Digest: ${esc(digest.slice(0, DIGEST_SHOWN) || "none")}</p>
    </div>
    <div class="modal-foot modal-foot--split">
      <span></span>
      <div class="modal-foot-actions">
        <hutch-button kind="ghost" size="sm" data-review-skip>Not now</hutch-button>
        <hutch-button kind="primary" size="sm" data-review-allow="${esc(skill.id)}" data-skill-digest="${esc(digest)}">Allow this skill</hutch-button>
      </div>
    </div>
  </div>`;
}

// hutch-button keeps its real <button> in a shadow root, so focusing the element
// itself does nothing and focus would fall back to the page behind the dialog.
export function focusAllow(host) {
  const inner = host.querySelector("[data-review-allow]")?.shadowRoot?.querySelector("button");
  if (!inner) return false;
  inner.focus();
  return true;
}

export function reviewQueue(added) {
  const skills = Array.isArray(added?.skills) ? added.skills : [];
  return skills.filter((skill) => skill.needs_review);
}

// Adds the assistant, then reads every skill that still needs the person's
// review. It never calls the gate: allowing is the person's click.
export async function addAndReview(api, id) {
  const added = await api.readyMadeAdd(id);
  const reviews = [];
  for (const entry of reviewQueue(added)) {
    const skill = await api.skillGet(entry.id);
    reviews.push({ title: entry.title, skill });
  }
  return { botId: added.bot_id, name: added.name, reviews };
}

// Shows the reviews one at a time in `host` and resolves with the ids the
// person allowed. A gate error is shown in the dialog and the person can retry.
export function runReviews(host, { name, reviews, api }) {
  return new Promise((resolve) => {
    const allowed = [];
    let index = 0;
    // One decision at a time: a second click or key press while the first is
    // being saved must not move the review past a skill nobody has read.
    let busy = false;
    const show = (error = "") => {
      const review = reviews[index];
      host.innerHTML = reviewDialogHtml({ assistant: name, title: review.title, skill: review.skill, index, total: reviews.length });
      if (error) host.querySelector(".modal-body")?.insertAdjacentHTML("beforeend", `<p class="form-error" role="alert">${esc(error)}</p>`);
      focusAllow(host);
    };
    const next = () => {
      index += 1;
      if (index >= reviews.length) {
        host.removeEventListener("click", onClick);
        host.removeEventListener("keydown", onKey);
        resolve(allowed);
        return;
      }
      show();
    };
    const onKey = (event) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      if (!busy) next();
    };
    const onClick = async (event) => {
      if (busy) return;
      const path = event.composedPath();
      if (path.find((node) => node?.dataset?.reviewSkip !== undefined)) {
        next();
        return;
      }
      const allow = path.find((node) => node?.dataset?.reviewAllow);
      if (!allow) return;
      busy = true;
      try {
        await api.skillPassGate(allow.dataset.reviewAllow, allow.dataset.skillDigest || "");
        allowed.push(allow.dataset.reviewAllow);
        next();
      } catch (error) {
        show(error?.message || String(error));
      } finally {
        busy = false;
      }
    };
    host.addEventListener("click", onClick);
    host.addEventListener("keydown", onKey);
    show();
  });
}
