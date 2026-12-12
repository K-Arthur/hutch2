import { escapeHtml, section, scoped } from "./util.js";

export function renderAvatarGrid(tokens) {
  const states = ["idle", "working", "waiting", "blocked", "asleep"];
  const head = `<div class="avatar-grid-head"></div>${states
    .map((state) => `<div class="avatar-grid-head">${escapeHtml(tokens.avatar.states[state].label)}</div>`)
    .join("")}`;
  const rows = tokens.avatar.residents
    .map((resident) => `<div class="avatar-grid-name">${escapeHtml(resident.name)}</div>${states
      .map((state) => `<div class="avatar-cell">
        <hutch-avatar resident="${resident.key}" state="${state}" size="lg" compact></hutch-avatar>
        <span class="state-word">${escapeHtml(tokens.avatar.states[state].label)}</span>
      </div>`)
      .join("")}`)
    .join("");
  return `<div class="avatar-grid">${head}${rows}</div>`;
}

function stateTable(tokens) {
  const rows = Object.entries(tokens.avatar.states)
    .map(([state, data]) => `<tr>
      <td><hutch-badge state="${state}">${escapeHtml(data.label)}</hutch-badge></td>
      <td class="mono">${escapeHtml(data.ring)}</td>
      <td>${escapeHtml(data.expression)}</td>
      <td class="mono">${escapeHtml(data.ring_token || "none")}</td>
    </tr>`)
    .join("");
  return `<table class="table">
    <thead><tr><th>State</th><th>Ring</th><th>Expression</th><th>Token</th></tr></thead>
    <tbody>${rows}</tbody>
  </table>`;
}

export function renderAvatars(tokens, mode) {
  const body = `<div class="stack">
    <div class="demo">
      <span class="demo-label">The Colony · ${tokens.avatar.residents.length} residents × ${Object.keys(tokens.avatar.states).length} states</span>
      ${renderAvatarGrid(tokens)}
      <p class="section-note">Identity colour names the resident; it never encodes state. The face and the ring carry state together. Idle has no ring; every non-idle state has a ring and a word.</p>
    </div>
    <div class="demo">
      <span class="demo-label">Full label form</span>
      <div class="row">
        <hutch-avatar resident="orb" state="waiting" size="xl"></hutch-avatar>
        <hutch-avatar resident="capsule" state="working" size="xl"></hutch-avatar>
        <hutch-avatar resident="hex" state="asleep" size="xl"></hutch-avatar>
      </div>
    </div>
    <div class="demo">
      <span class="demo-label">Status legend · never colour alone</span>
      <hutch-status-legend></hutch-status-legend>
    </div>
    <div class="demo">
      <span class="demo-label">Avatar states and rings</span>
      ${stateTable(tokens)}
    </div>
  </div>`;
  return section(
    "avatars",
    "05 Mascot · the Hutch Colony",
    "Avatars and status rings",
    "All 40 resident/state combinations in both modes, plus the Accessibility page's five-status legend. " +
      "The ring is 2 px at a 2 px offset, comes only from the state token, and is always paired with a word.",
    scoped(mode, body),
  );
}
