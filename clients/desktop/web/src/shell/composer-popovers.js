import { escapeHtml, icon } from "./util.js";
import { presenceAvatar, presenceLabel } from "./presence.js";
import { detectMac, formatCombo } from "./shortcuts.js";

export const SLASH_COMMANDS = [
  { cmd: "/private", desc: "Start a private chat. Nothing is kept", shortcut: "Mod+Shift+N" },
  { cmd: "/model", desc: "Change the model for this chat", shortcut: "Mod+Shift+M" },
  { cmd: "/cap", desc: "Set a spend cap for this message", shortcut: "" },
  { cmd: "/attach", desc: "Attach files from your computer", shortcut: "Mod+U" },
  { cmd: "/remember", desc: "Ask Hutch to remember something. It asks first", shortcut: "" },
  { cmd: "/summary", desc: "Sum up this chat so far", shortcut: "" },
  { cmd: "/export markdown", desc: "Export this session as Markdown (.md)", shortcut: "Mod+Shift+E" },
  { cmd: "/export json", desc: "Export this session as JSON (.json)", shortcut: "" },
];

export function detectComposerTrigger(value, cursor) {
  const before = String(value || "").slice(0, cursor);
  if (before.startsWith("/") && !before.includes(" ")) {
    return { kind: "slash", query: before.slice(1).toLowerCase() };
  }
  const atMatch = before.match(/(?:^|\s)@([a-zA-Z0-9_-]*)$/);
  if (atMatch) {
    return { kind: "mention", query: atMatch[1].toLowerCase() };
  }
  return null;
}

export function renderMentionPopover(assistants, query, activeIdx = 0) {
  const items = (assistants || []).filter(
    (a) =>
      !query ||
      a.name.toLowerCase().includes(query) ||
      a.id.toLowerCase().includes(query),
  );
  if (!items.length) return "";
  const idx = Math.max(0, Math.min(activeIdx, items.length - 1));
  const rows = items
    .map((a, i) => {
      const label = presenceLabel(a.id);
      return `<button class="popover-row${i === idx ? " is-selected" : ""}" type="button" data-pick-mention="${escapeHtml(a.id)}">
        ${presenceAvatar(a.id, a.resident || "capsule", "sm", true, a.name)}
        <span class="popover-main">
          <span class="popover-title">${escapeHtml(a.name)}</span>
          <span class="popover-sub">${escapeHtml(a.role || "")}</span>
        </span>
        <span class="popover-status">${escapeHtml(label)}</span>
      </button>`;
    })
    .join("");
  return `<div class="composer-popover" role="listbox" aria-label="Bring in an assistant" data-composer-popover="mention">
    <div class="popover-head"><span>BRING IN AN ASSISTANT</span><span>Type to filter</span></div>
    <div class="popover-list">${rows}</div>
    <div class="popover-foot"><span>↑↓ choose · ↵ add to this chat · Esc close</span><span>It joins with its own rules and asks before anything leaves.</span></div>
  </div>`;
}

export function renderSlashPopover(query, activeIdx = 0) {
  const mac = detectMac();
  const matches = SLASH_COMMANDS.filter((c) => c.cmd.slice(1).startsWith(query));
  const activeList = matches.length ? matches : SLASH_COMMANDS;
  const idx = Math.max(0, Math.min(activeIdx, activeList.length - 1));
  const rows = SLASH_COMMANDS.map((c) => {
    const matched = !query || c.cmd.slice(1).startsWith(query);
    const selected = activeList[idx]?.cmd === c.cmd;
    return `<button class="popover-row${selected ? " is-selected" : ""}${matched ? "" : " is-faded"}" type="button" data-pick-slash="${escapeHtml(c.cmd)}">
      <span class="popover-cmd">${escapeHtml(c.cmd)}</span>
      <span class="popover-sub">${escapeHtml(c.desc)}</span>
      ${c.shortcut ? `<hutch-kbd>${escapeHtml(formatCombo(c.shortcut, mac))}</hutch-kbd>` : ""}
    </button>`;
  }).join("");
  return `<div class="composer-popover" role="listbox" aria-label="Commands" data-composer-popover="slash">
    <div class="popover-head"><span>COMMANDS</span></div>
    <div class="popover-list">${rows}</div>
    <div class="popover-foot"><span>↑↓ choose · ↵ run · Esc close</span><span>Faded ones don't match</span></div>
  </div>`;
}

export function modelSupportsPersistent(catalog, providerId, modelId) {
  if (!modelId) return false;
  const providers = catalog?.providers || [];
  for (const provider of providers) {
    if (providerId && provider.id !== providerId) continue;
    const details = provider.model_details || [];
    const detail = details.find((item) => item.id === modelId);
    if (detail) return detail.persistent === true;
  }
  return false;
}

function persistentToggleHtml(catalog, selectedModel, selectedProvider, persistent) {
  if (!selectedModel) return "";
  if (!modelSupportsPersistent(catalog, selectedProvider, selectedModel)) {
    return `<div class="popover-mode-bar" data-persistent-unavailable>
      <span class="popover-mode-label">Execution</span>
      <span class="popover-sub">This model does not support Persistent mode</span>
    </div>`;
  }
  const buttons = [
    ["false", "Standard"],
    ["true", "Persistent"],
  ]
    .map(
      ([id, label]) =>
        `<button class="segment" type="button" data-pick-persistent="${id}" aria-pressed="${String(persistent) === id}">${label}</button>`,
    )
    .join("");
  return `<div class="popover-mode-bar" data-persistent-toggle>
    <span class="popover-mode-label">Execution</span>
    <div class="segmented" role="group" aria-label="Execution mode">${buttons}</div>
  </div>`;
}

export function renderModelPopover(catalog, { selectedModel = "", selectedProvider = "", persistent = false, runMode = "hybrid", query = "" } = {}) {
  const q = query.trim().toLowerCase();
  const localGroups = [];
  const ollama = catalog?.local?.ollama?.models || [];
  const lms = catalog?.local?.lmstudio?.models || [];
  for (const m of ollama) localGroups.push({ provider: "ollama", providerName: "Ollama", model: m.id, meta: m.size || "On this computer" });
  for (const m of lms) localGroups.push({ provider: "lmstudio", providerName: "LM Studio", model: m.id, meta: m.size || "On this computer" });
  const filteredLocal = localGroups.filter((m) => !q || m.model.toLowerCase().includes(q));
  const providers = (catalog?.providers || []).filter((p) => !["ollama", "lmstudio"].includes(p.id));
  const cloudHtml = providers
    .filter((p) => p.configured || !q || p.name.toLowerCase().includes(q) || (p.model || "").toLowerCase().includes(q))
    .slice(0, 12)
    .map((p) => {
      if (!p.configured) {
        return `<div class="popover-row is-dim">
          <span class="popover-main"><span class="popover-title">${escapeHtml(p.name)}</span><span class="popover-sub">Not connected</span></span>
          <a class="row-action" href="#/settings/connections">Connect</a>
        </div>`;
      }
      const models = (p.models?.length ? p.models : [p.model || p.default_model].filter(Boolean))
        .filter((m) => !q || m.toLowerCase().includes(q) || p.name.toLowerCase().includes(q))
        .slice(0, 6);
      if (!models.length) return "";
      return `<div class="popover-group-head"><span>${escapeHtml(p.name)}</span><span>Leaves this computer</span></div>` +
        models.map((m) => {
          const capable = modelSupportsPersistent(catalog, p.id, m);
          return `<button class="popover-row${selectedModel === m ? " is-selected" : ""}" type="button" data-pick-model="${escapeHtml(m)}" data-pick-provider="${escapeHtml(p.id)}" data-persistent-supported="${capable}">
          <span class="popover-main"><span class="popover-title">${escapeHtml(m)}</span><span class="popover-sub">${p.selected ? "Default" : "Ready"}${capable ? " · Persistent available" : ""}</span></span>
          ${capable ? `<span class="popover-badge" data-persistent-badge>Persistent</span>` : ""}
          ${selectedModel === m ? icon("check", "xs") : ""}
        </button>`;
        }).join("");
    })
    .join("");
  const localHtml = filteredLocal.length
    ? `<div class="popover-group-head"><span>ON THIS COMPUTER</span><span>Stays on this computer</span></div>` +
      filteredLocal.map((m) => `<button class="popover-row${selectedModel === m.model ? " is-selected" : ""}" type="button" data-pick-model="${escapeHtml(m.model)}" data-pick-provider="${escapeHtml(m.provider)}" data-persistent-supported="false">
        <span class="popover-main"><span class="popover-title">${escapeHtml(m.model)}</span><span class="popover-sub">${escapeHtml(m.providerName)} · ${escapeHtml(m.meta)}</span></span>
        ${selectedModel === m.model ? icon("check", "xs") : ""}
      </button>`).join("")
    : "";
  const persistentHtml = persistentToggleHtml(catalog, selectedModel, selectedProvider, persistent);
  const modeButtons = [
    ["hybrid", "Hybrid"],
    ["local_only", "Local only"],
    ["strict_offline", "Strict offline"],
  ].map(([id, label]) => `<button class="segment" type="button" data-pick-run-mode="${id}" aria-pressed="${runMode === id}">${label}</button>`).join("");
  return `<div class="composer-popover composer-popover-wide" role="dialog" aria-label="Choose model" data-composer-popover="model">
    <label class="popover-search">${icon("search", "sm")}<input type="search" value="${escapeHtml(query)}" placeholder="Search models" data-model-search></label>
    <div class="popover-list">${localHtml}${cloudHtml || `<p class="popover-empty">No connected cloud providers yet.</p>`}</div>
    ${persistentHtml}
    <div class="popover-mode-bar">
      <span class="popover-mode-label">Where assistants may run</span>
      <div class="segmented" role="group" aria-label="Run mode">${modeButtons}</div>
    </div>
    <div class="popover-foot"><a class="text-link" href="#/settings/models">Manage models in Settings</a></div>
  </div>`;
}

export function renderAssistantPopover(assistants, currentId) {
  const rows = (assistants || []).map((a) => `<button class="popover-row${a.id === currentId ? " is-selected" : ""}" type="button" data-pick-assistant="${escapeHtml(a.id)}">
    ${presenceAvatar(a.id, a.resident || "capsule", "sm", true, a.name)}
    <span class="popover-main"><span class="popover-title">${escapeHtml(a.name)}</span><span class="popover-sub">${escapeHtml(a.role || "")}</span></span>
    ${a.id === currentId ? icon("check", "xs") : ""}
  </button>`).join("");
  return `<div class="composer-popover" role="menu" aria-label="Choose assistant" data-composer-popover="assistant">
    <div class="popover-head"><span>ASSISTANT</span></div>
    <div class="popover-list">${rows}</div>
  </div>`;
}

export function renderModePopover(currentMode) {
  const modes = [
    ["hybrid", "Hybrid", "Uses connected cloud services or local models."],
    ["local_only", "Local only", "Keeps every job on this computer."],
    ["strict_offline", "Strict offline", "No network requests, web pages, or update checks."],
  ];
  const rows = modes.map(([id, title, sub]) => `<button class="popover-row${currentMode === id ? " is-selected" : ""}" type="button" data-pick-run-mode="${id}">
    <span class="popover-main"><span class="popover-title">${escapeHtml(title)}</span><span class="popover-sub">${escapeHtml(sub)}</span></span>
    ${currentMode === id ? icon("check", "xs") : ""}
  </button>`).join("");
  return `<div class="composer-popover" role="menu" aria-label="Where assistants may run" data-composer-popover="mode">
    <div class="popover-head"><span>RUN MODE</span></div>
    <div class="popover-list">${rows}</div>
  </div>`;
}

export function renderCapPopover(currentCap, available = true) {
  const presets = ["0.10", "0.25", "0.50", "1.00", "2.00"];
  const current = currentCap === null || currentCap === undefined ? "" : String(currentCap);
  const disabled = available ? "" : " disabled";
  return `<div class="composer-popover" role="dialog" aria-label="Set spend cap" data-composer-popover="cap">
    <div class="popover-head"><span>PER-RUN SPEND CAP</span></div>
    <div class="popover-cap-presets">${presets.map((p) => `<button class="chip" type="button" data-pick-cap="${p}" aria-pressed="${Number(current) === Number(p)}"${disabled}>$${p}</button>`).join("")}</div>
    <div class="popover-cap-custom">
      <label class="popover-cap-label" for="composer-cap-custom">Custom cap (USD, blank for no cap)</label>
      <div class="popover-cap-row">
        <input class="popover-cap-input" id="composer-cap-custom" type="text" inputmode="decimal" autocomplete="off" value="${escapeHtml(current)}" data-cap-custom${disabled}>
        <button class="row-action" type="button" data-cap-apply${disabled}>Set cap</button>
      </div>
      ${available ? "" : `<p class="popover-empty">Policy caps could not be read, so changes are disabled.</p>`}
    </div>
    <div class="popover-foot"><span>Applies via policy caps, preserving day and class caps</span><a class="text-link" href="#/spend">Open Spend</a></div>
  </div>`;
}

export function renderSteerChoicePopover(assistantName) {
  const mac = detectMac();
  return `<div class="composer-popover" role="menu" aria-label="Message while working" data-composer-popover="steer">
    <div class="popover-head"><span>${escapeHtml(assistantName)} is still working. Send this</span></div>
    <div class="popover-list">
      <button class="popover-row is-selected" type="button" data-steer-choice="queue">
        <span class="popover-main"><span class="popover-title">After this step</span><span class="popover-sub">${escapeHtml(assistantName)} finishes the current step, then reads it.</span></span>
        <hutch-kbd>↵</hutch-kbd>
      </button>
      <button class="popover-row" type="button" data-steer-choice="now">
        <span class="popover-main"><span class="popover-title">Now, to steer</span><span class="popover-sub">${escapeHtml(assistantName)} stops at the next safe point and reads it first.</span></span>
        <hutch-kbd>${escapeHtml(formatCombo("Alt+Enter", mac))}</hutch-kbd>
      </button>
    </div>
    <div class="popover-foot"><span>Steering never approves anything. Sends still wait for your yes.</span></div>
  </div>`;
}
