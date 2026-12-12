import { escapeHtml, iconCell, section, scoped } from "./util.js";

function buttons() {
  const kinds = [
    ["primary", "Allow once"],
    ["secondary", "Always allow…"],
    ["ghost", "Deny"],
    ["warn", "Start"],
    ["danger", "Delete"],
  ];
  const md = kinds.map(([kind, label]) => `<hutch-button kind="${kind}" size="md">${label}</hutch-button>`).join("");
  const sm = kinds.map(([kind, label]) => `<hutch-button kind="${kind}" size="sm">${label}</hutch-button>`).join("");
  return `<div class="stack">
    <div class="demo"><span class="demo-label">Kinds · md</span><div class="row">${md}</div></div>
    <div class="demo"><span class="demo-label">Kinds · sm</span><div class="row">${sm}</div></div>
    <div class="demo"><span class="demo-label">States and targets</span><div class="row">
      <hutch-button kind="primary" disabled>Disabled</hutch-button>
      <hutch-button kind="secondary" loading>Loading</hutch-button>
      <hutch-button kind="secondary" icon="plus" aria-label="Add an assistant"></hutch-button>
      <hutch-button kind="primary" touch>44 px phone target</hutch-button>
    </div></div>
  </div>`;
}

function badges() {
  const tones = [
    ["neutral", "Neutral"],
    ["primary", "New"],
    ["success", "Ready"],
    ["warning", "Needs you"],
    ["error", "Failed"],
    ["focus", "Selected"],
  ];
  const states = [
    "needs-you", "running", "failed", "ready", "finished",
    "idle", "working", "waiting", "blocked", "asleep",
  ];
  return `<div class="stack">
    <div class="demo"><span class="demo-label">Tones</span><div class="row">
      ${tones.map(([tone, label]) => `<hutch-badge tone="${tone}">${label}</hutch-badge>`).join("")}
      <hutch-badge pill tone="primary">3</hutch-badge>
    </div></div>
    <div class="demo"><span class="demo-label">States · shape + word, never colour alone</span><div class="row">
      ${states.map((state) => `<hutch-badge state="${state}">${state.replaceAll("-", " ")}</hutch-badge>`).join("")}
    </div></div>
  </div>`;
}

function keyboard() {
  return `<div class="demo"><span class="demo-label">Keycaps</span><div class="row">
    <hutch-kbd>↵</hutch-kbd><hutch-kbd>⌘↵</hutch-kbd><hutch-kbd>esc</hutch-kbd><hutch-kbd>Tab</hutch-kbd>
  </div></div>`;
}

function icons(tokens) {
  return `<div class="demo"><span class="demo-label">Icons · ${Object.keys(tokens.icons).length} at 24 px, one meaning each</span>
    <div class="icon-grid">${Object.keys(tokens.icons).map(iconCell).join("")}</div></div>`;
}

function panels() {
  return `<div class="demo"><span class="demo-label">Panels</span><div class="demo-grid cols-2">
    <hutch-panel tone="panel"><span slot="header">Panel</span>Surface panel, line border, panel radius.</hutch-panel>
    <hutch-panel tone="raised"><span slot="header">Raised</span>The raised surface used by secondary buttons and menus.</hutch-panel>
    <hutch-panel tone="sunken"><span slot="header">Sunken</span>The sunken surface used by inputs and keycaps.</hutch-panel>
    <hutch-panel tone="sidebar" strong><span slot="header">Sidebar</span>The sidebar surface with a stronger edge.</hutch-panel>
    <hutch-panel tone="panel" large><span slot="header">Large radius</span>The 16 px radius used by the approval card and composer.</hutch-panel>
    <hutch-panel tone="panel"><span slot="header">With actions</span>Panel body.
      <span slot="footer"><hutch-button kind="secondary" size="sm">Cancel</hutch-button><hutch-button kind="primary" size="sm">Save</hutch-button></span>
    </hutch-panel>
  </div></div>`;
}

function navigation() {
  return `<div class="demo"><span class="demo-label">Nav item · default, active, count, compact</span><div class="stack" style="max-width:var(--sidebar-width)">
    <hutch-nav-item icon="message">New chat</hutch-nav-item>
    <hutch-nav-item icon="bell" count="2">Activity</hutch-nav-item>
    <hutch-nav-item icon="users" current>Assistants</hutch-nav-item>
    <div class="row"><hutch-nav-item icon="plus" compact label="New chat">New chat</hutch-nav-item>
      <hutch-nav-item icon="bell" compact label="Activity">Activity</hutch-nav-item></div>
  </div></div>`;
}

function modeRoutes() {
  return `<div class="demo"><span class="demo-label">Mode and route</span><div class="row">
    <hutch-mode-route mode="Hybrid" route="Auto"></hutch-mode-route>
    <hutch-mode-route mode="Private" route="This computer" status="waiting"></hutch-mode-route>
    <hutch-mode-route mode="Cloud" route="OpenRouter" status="blocked"></hutch-mode-route>
  </div></div>`;
}

function sidebar() {
  const rows = (compact) => ["New chat", "Feed", "Activity", "Assistants", "Routines", "Files"]
    .map((label, index) => {
      const icons = ["plus", "bell", "activity", "users", "clock", "folder"];
      return `<hutch-nav-item icon="${icons[index]}" ${index === 0 ? "current" : ""} ${
        compact ? `compact label="${escapeHtml(label)}"` : ""
      }>${label}</hutch-nav-item>`;
    })
    .join("");
  return `<div class="demo"><span class="demo-label">Sidebar composition · expanded and collapsed (the shell wiring is S2.2)</span>
    <div class="sidebar-demo">
      <hutch-panel tone="sidebar" flush class="sidebar-panel">
        <div class="sidebar-brand">Hutch</div>
        <nav class="sidebar-list" aria-label="Chats">${rows(false)}</nav>
      </hutch-panel>
      <hutch-panel tone="sidebar" flush class="sidebar-panel collapsed">
        <div class="sidebar-brand" aria-hidden="true">H</div>
        <nav class="sidebar-list" aria-label="Chats">${rows(true)}</nav>
      </hutch-panel>
    </div>
  </div>`;
}

export function renderControls(tokens, mode) {
  const body = `${buttons()}${badges()}${keyboard()}${icons(tokens)}${panels()}${navigation()}${modeRoutes()}${sidebar()}`;
  return section(
    "components-controls",
    "02 Desktop app · components",
    "Controls and surfaces",
    "Buttons, badges, keycaps, icons, panels, navigation and the sidebar composition. " +
      "Every colour, size and radius comes from the generated tokens; the sidebar shell itself is S2.2.",
    scoped(mode, body),
  );
}
