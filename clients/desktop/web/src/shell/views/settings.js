import { escapeHtml } from "../util.js";
import {
  renderDataLocation,
  renderDelete,
  renderExport,
  renderMemory,
  renderProviders,
} from "../settings-sections.js";
import { renderAppearanceTab, renderGeneralTab } from "./settings-general.js";
import {
  renderBriefTab,
  renderChannelsTab,
  renderModelsTab,
  renderPhoneTab,
  renderRelayTab,
  renderRulesTab,
} from "./settings-work.js";

const SETTINGS_TABS = [
  { id: "general", label: "General" },
  { id: "appearance", label: "Appearance" },
  { id: "rules", label: "Rules" },
  { id: "connections", label: "Connections" },
  { id: "channels", label: "Channels" },
  { id: "models", label: "Models" },
  { id: "phone", label: "Phone" },
  { id: "brief", label: "Brief and updates" },
  { id: "data", label: "Data and privacy" },
  { id: "relay", label: "Relay and sharing" },
];

function botMemorySharingPanel(assistants, prefs) {
  const bots = Array.isArray(assistants) ? assistants : [];
  const brief = prefs?.brief || {};
  const rows = bots.map((bot) => {
    const shared = Array.isArray(bot.memory?.shared_with) ? bot.memory.shared_with : [];
    const othersCanRead = shared.length > 0;
    return `<div class="setting-row">
      <div class="setting-copy">
        <span class="setting-name">${escapeHtml(bot.name || bot.id)} memory</span>
        <span class="setting-note">Others can read it: ${othersCanRead ? "Yes (shared with team)" : "Private to this assistant"}</span>
      </div>
      <button type="button" class="toggle" role="switch" aria-checked="${othersCanRead ? "true" : "false"}"
        data-bot-memory-share="${escapeHtml(bot.id)}" data-shared="${othersCanRead ? "true" : "false"}"></button>
    </div>`;
  }).join("");

  return `<hutch-panel>
    <span slot="header" class="panel-title">Memory sharing & privacy controls</span>
    ${rows || '<p class="empty">No assistants configured.</p>'}
    <div class="setting-row">
      <div class="setting-copy">
        <span class="setting-name">Allow private chats</span>
        <span class="setting-note">Hold unlogged, in-memory conversations that never write to disk or search.</span>
      </div>
      <button type="button" class="toggle" role="switch" aria-checked="${brief.private_chats_enabled !== false ? "true" : "false"}"
        data-pref-toggle="brief.private_chats_enabled"></button>
    </div>
    <div class="setting-row">
      <div class="setting-copy">
        <span class="setting-name">Chat transcript retention</span>
        <span class="setting-note">Choose how long finished workspace transcripts stay indexed locally.</span>
      </div>
      <select class="settings-select" data-pref-input="brief.chat_retention">
        <option value="always"${(brief.chat_retention || "always") === "always" ? " selected" : ""}>Keep forever</option>
        <option value="1y"${brief.chat_retention === "1y" ? " selected" : ""}>1 year</option>
        <option value="90d"${brief.chat_retention === "90d" ? " selected" : ""}>90 days</option>
        <option value="30d"${brief.chat_retention === "30d" ? " selected" : ""}>30 days</option>
      </select>
    </div>
  </hutch-panel>`;
}

function wrapTab(id, activeTab, body) {
  return `<section class="settings-tab-panel" data-settings-tab="${id}"${activeTab === id ? "" : " hidden"}>${body}</section>`;
}

export function renderSettings(info, daemon, choice, settings = null, ui = {}, error = "", extras = {}) {
  const validIds = new Set(SETTINGS_TABS.map((t) => t.id));
  const activeTab = validIds.has(extras.tab) ? extras.tab : "general";
  const prefs = extras.preferences || {};
  const nav = `<nav class="settings-subnav" aria-label="Settings sections">${SETTINGS_TABS.map((t) => {
    const cur = t.id === activeTab ? ' aria-current="page"' : "";
    return `<a class="settings-subnav-link" href="#/settings/${t.id}"${cur}>${escapeHtml(t.label)}</a>`;
  }).join("")}</nav>`;

  const connectionsBody = `${renderProviders(settings, ui)}
    <hutch-panel>
      <span slot="header" class="panel-title">Tools, skills & specialist servers</span>
      <div class="setting-row">
        <div class="setting-copy"><span class="setting-name">Installed skills & MCP servers</span><span class="setting-note">Review SKILL.md files and specialist tools available to your assistants.</span></div>
        <a class="row-action" href="#/addons">Manage add-ons</a>
      </div>
    </hutch-panel>`;

  const dataBody = `${renderMemory(settings)}
    ${botMemorySharingPanel(extras.assistants, prefs)}
    ${renderDataLocation(settings)}
    ${renderExport(settings, ui)}
    ${renderDelete(settings, ui)}`;

  const content = error || !settings
    ? `<div class="empty" data-settings-error><h2>Settings could not be read</h2><p>${escapeHtml(
        error || "The settings store is unavailable.",
      )}</p></div>`
    : `<div class="settings-layout">
        ${nav}
        <div class="settings-content">
          ${wrapTab("general", activeTab, renderGeneralTab(prefs, extras.shortcutsCount, info, daemon))}
          ${wrapTab("appearance", activeTab, renderAppearanceTab(choice, prefs))}
          ${wrapTab("rules", activeTab, renderRulesTab(extras.standingRules, ui.rulesFilter || "all"))}
          ${wrapTab("connections", activeTab, connectionsBody)}
          ${wrapTab("channels", activeTab, renderChannelsTab(extras.channels))}
          ${wrapTab("models", activeTab, renderModelsTab(prefs, extras.modelsCatalog))}
          ${wrapTab("phone", activeTab, renderPhoneTab())}
          ${wrapTab("brief", activeTab, renderBriefTab(prefs))}
          ${wrapTab("data", activeTab, dataBody)}
          ${wrapTab("relay", activeTab, renderRelayTab())}
        </div>
      </div>`;

  return `<div class="settings-view" data-settings-view data-settings-available="${
    error || !settings ? "false" : "true"
  }" data-keychain-service="${escapeHtml(settings?.keychain_service || "")}" data-export-root="${escapeHtml(
    settings?.export_root || "",
  )}" data-delete-confirmation="${escapeHtml(settings?.delete_confirmation || "DELETE EVERYTHING")}">
    <h1 class="view-title" tabindex="-1">Settings</h1>
    <p class="view-subtitle">Preferences, rules, connected AI services, channels, local models, and your workspace data on this computer.</p>
    ${content}
  </div>`;
}
