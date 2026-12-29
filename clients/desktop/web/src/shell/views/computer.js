// Computer use screens (Figma AG, AH) over C1 1.17.0: this computer's
// readiness and the browsers open now (Settings), one agent's computer
// access (agent page), and a run's browser steps (run page). Level 0 only:
// a Hutch-owned browser. Desktop control is shown as not in this version.
import { escapeHtml as esc } from "../util.js";

const STATE_WORDS = { ok: "Ready", needs: "Needs you", checking: "Checking", unavailable: "Not in this version" };
const STATE_TONE = { ok: "ok", needs: "warn", checking: "quiet", unavailable: "quiet" };

function status(state) {
  return `<span class="computer-status"><span class="routine-dot" data-tone="${esc(STATE_TONE[state] || "quiet")}"></span>${esc(STATE_WORDS[state] || state || "")}</span>`;
}

function size(bytes) {
  const n = Number(bytes) || 0;
  if (n >= 1024 * 1024) return `${(n / (1024 * 1024)).toFixed(1)} MB`;
  if (n >= 1024) return `${Math.round(n / 1024)} KB`;
  return `${n} B`;
}

function sessionRow(session, names) {
  const who = names[session.bot_id] || session.bot_id;
  const doing = session.busy ? "Working on a step" : session.url ? `On ${session.url}` : "Open, no page yet";
  return `<div class="setting-row" data-computer-session="${esc(session.bot_id)}">
    <div class="setting-copy"><span class="setting-name">${esc(who)}’s browser</span>
      <span class="setting-note">${esc(doing)}</span></div>
    <hutch-button kind="secondary" size="sm" data-computer-stop="${esc(session.bot_id)}" aria-label="Stop ${esc(who)}’s browser">Stop</hutch-button>
  </div>`;
}

/** Settings > Computer use (Figma AG01, AG03, AH06). */
export function renderComputerSettings({ diagnostics, sessions, assistants = [], error = "" } = {}) {
  if (error) return `<p class="form-error" role="alert" data-computer-error>Can't read computer use. ${esc(error)}</p>`;
  const rows = (diagnostics?.rows || []).map((row) => `<div class="setting-row" data-computer-row="${esc(row.id)}" data-computer-state="${esc(row.state)}">
      <div class="setting-copy"><span class="setting-name">${esc(row.title || row.id)}</span>
        <span class="setting-note">${esc(row.detail || "")}</span></div>
      ${status(row.state)}
    </div>`).join("");
  const names = Object.fromEntries(assistants.map((a) => [a.id, a.name || a.id]));
  const open = Array.isArray(sessions) ? sessions : [];
  return `<hutch-panel>
      <span slot="header" class="panel-title">This computer</span>
      <hutch-button slot="header" kind="secondary" size="sm" data-computer-refresh>Check again</hutch-button>
      ${rows || '<p class="empty">No checks reported.</p>'}
    </hutch-panel>
    <hutch-panel>
      <span slot="header" class="panel-title">Browsers open now</span>
      ${open.length ? open.map((s) => sessionRow(s, names)).join("") : '<p class="empty">None. An agent’s browser opens when it first needs a page and closes after 5 minutes without use.</p>'}
    </hutch-panel>
    <p class="setting-note">Each agent gets its own browser and profile, never yours. Turn it on for one agent on that agent’s Computer access tab.</p>`;
}

function siteRow(site) {
  const scope = site.include_subdomains ? "and its subdomains" : "exact address";
  const asks = site.auto_allow ? "opens without asking" : "asks you first";
  return `<li class="computer-site"><span class="mono">${esc(site.value)}</span><span class="setting-note">${esc(scope)} · ${esc(asks)}</span></li>`;
}

const LEVELS = [
  [0, "Hutch browser", "A Chrome window with its own profile for this agent. It sees only sites you sign in to inside that window."],
  [1, "Your desktop", "Your real screen and apps. Not in this version."],
  [2, "Private desktop", "A separate screen with its own home folder. Not in this version."],
  [3, "Container", "A sealed computer with its own browser. Not in this version."],
];

/** Agent page > Computer access (Figma AG04, AG05). */
export function renderComputerAccess(access, agent = {}, editable = true) {
  const name = agent.name || access.agent_id;
  const on = Boolean(access.browser);
  const profile = access.profile || {};
  const sites = Array.isArray(access.allowed_sites) ? access.allowed_sites : [];
  const levels = LEVELS.map(([n, title, note]) => `<li class="computer-level"${n === 0 ? ' aria-current="true"' : ' data-unavailable="true"'}>
      <span class="setting-note mono">Level ${n}</span><strong>${esc(title)}</strong><span class="setting-note">${esc(note)}</span></li>`).join("");
  const profileWords = profile.exists
    ? `${size(profile.bytes)} in Hutch’s data folder, never synced${profile.open ? ". The browser is open now." : "."}`
    : "No profile yet. It is made the first time the browser opens.";
  const clear = editable && profile.exists
    ? `<hutch-button kind="secondary" size="sm" data-computer-clear aria-label="Clear ${esc(name)}’s browser profile"${profile.open ? " disabled" : ""}>Clear</hutch-button>`
    : "";
  return `<div class="computer-access" data-computer-access="${esc(access.agent_id)}">
    <div class="setting-row">
      <div class="setting-copy"><span class="setting-name">Browser</span>
        <span class="setting-note">${esc(name)} works in its own Chrome window and profile.</span></div>
      <button type="button" class="toggle" role="switch" aria-checked="${on ? "true" : "false"}" aria-label="Browser for ${esc(name)}" data-computer-browser="${on ? "true" : "false"}"${editable ? "" : " disabled"}></button>
    </div>
    <div class="setting-row">
      <div class="setting-copy"><span class="setting-name">Desktop</span>
        <span class="setting-note">Your real screen and apps. Not in this version.</span></div>
      <button type="button" class="toggle" role="switch" aria-checked="false" aria-label="Desktop for ${esc(name)}" disabled></button>
    </div>
    <h3 class="abc-subhead">Where it works</h3>
    <ol class="computer-levels">${levels}</ol>
    <h3 class="abc-subhead">Browser profile</h3>
    <div class="setting-row"><div class="setting-copy"><span class="setting-name">${esc(name)}’s profile</span>
      <span class="setting-note">${esc(profileWords)}</span></div>${clear}</div>
    <h3 class="abc-subhead">Allowed sites</h3>
    ${access.policy_unavailable
      ? `<p class="form-error" role="alert">Your policy can’t be read, so the browser opens nothing. ${esc(access.policy_unavailable)}</p>`
      : sites.length ? `<ul class="computer-sites">${sites.map(siteRow).join("")}</ul>` : '<p class="abc-note">No sites yet, so the browser can open nothing.</p>'}
    <p class="abc-note">Any other site is refused. The list is your policy’s domain allowlist and applies to every agent. Reading a page goes ahead; sending asks you first; paying, signing and deleting are always refused.</p>
  </div>`;
}

const OUTCOME = {
  done: ["Done", "ok"],
  failed: ["Failed", "bad"],
  refused: ["Refused", "bad"],
  waiting: ["Waiting for you", "warn"],
  running: ["Running", "quiet"],
};
const TOOL_WORDS = {
  computer_open: "Open a page",
  computer_snapshot: "Read the page",
  computer_click: "Click",
  computer_fill: "Type into a field",
  computer_press: "Press a key",
  computer_back: "Go back",
  computer_forward: "Go forward",
  computer_reload: "Reload the page",
  computer_scroll: "Scroll the page",
  computer_select: "Choose in a list",
  computer_wait: "Wait for the page",
  computer_tabs: "Tabs",
  computer_upload: "Upload files",
  computer_download: "Download a file",
};

function time(at) {
  if (!at) return "";
  const d = new Date(at);
  return Number.isNaN(d.getTime()) ? "" : d.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit", second: "2-digit" });
}

function screenRow(row) {
  if (row.kind !== "step") {
    return `<li class="computer-step" data-kind="${esc(row.kind)}"><span class="mono setting-note">${esc(time(row.at))}</span><span class="setting-note">${esc(row.sentence)}</span><span></span></li>`;
  }
  const [words, tone] = OUTCOME[row.outcome] || [row.outcome, "quiet"];
  const klass = row.class ? ` · ${row.class}` : "";
  return `<li class="computer-step" data-kind="step"><span class="mono setting-note">${esc(time(row.at))}</span>
    <span><strong>${esc(TOOL_WORDS[row.tool] || row.tool)}</strong><span class="setting-note">${esc(klass)}</span><br><span class="setting-note">${esc(row.sentence)}</span></span>
    <span class="computer-status"><span class="routine-dot" data-tone="${esc(tone)}"></span>${esc(words)}</span></li>`;
}

/** Run page > Browser steps (Figma AH05), text only at level 0. */
export function renderScreen(screen) {
  const rows = Array.isArray(screen?.rows) ? screen.rows : [];
  const body = screen?.private
    ? '<p class="abc-note">Private run: browser steps are not kept.</p>'
    : rows.length
      ? `<ol class="computer-steps" aria-label="Browser steps">${rows.map(screenRow).join("")}</ol>`
      : '<p class="abc-note">No browser steps in this run.</p>';
  return `<section class="computer-screen" data-computer-screen>
    <h2 class="screen-heading">Browser steps</h2>
    ${body}
    <p class="abc-note">One row per step, in order. No pictures are taken in the Hutch browser.</p>
  </section>`;
}
