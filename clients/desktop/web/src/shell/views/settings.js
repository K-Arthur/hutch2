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
  renderRulesTab,
} from "./settings-work.js";
import { renderRelayTab } from "./settings-relay.js";
import { renderVoiceTab } from "./settings-voice.js";
import { renderVaultTab } from "./settings-vault.js";
import { renderCreatorTab } from "./settings-creator.js";
import { renderEmailAccountsTab } from "./settings-email.js";
import { renderProviderExperience } from "./settings-providers.js";
import { renderVideoEditorTab } from "./settings-video-editor.js";
import { renderComputerSettings } from "./computer.js";

const SETTINGS_TABS = [
  { id: "general", label: "General", title: "General", subtitle: "How Hutch starts and updates. Nothing here changes what assistants may do." },
  { id: "appearance", label: "Appearance", title: "Appearance", subtitle: "How Hutch looks on this computer. Your phone has its own Appearance setting." },
  { id: "rules", label: "Rules", title: "Standing rules", subtitle: "A rule is made when you choose “Always allow” on an approval. Everything else asks you each time." },
  { id: "computer", label: "Computer use", title: "Computer use", subtitle: "What this computer lets agents do in a browser. Hutch never goes around what your system asks you." },
  { id: "connections", label: "Connections", title: "Connections", subtitle: "What your assistants can reach. Each assistant only uses the ones you give it on its page." },
  { id: "channels", label: "Telegram and email", title: "Telegram and email", subtitle: "Start work from Telegram or email while you're away. A channel can ask for things. It can never approve one." },
  { id: "email", label: "Email accounts", title: "Email accounts", subtitle: "Connect mailboxes and choose your default sender. Secrets stay in the OS keychain; sending always asks first." },
  { id: "models", label: "AI service", title: "AI service", subtitle: "The AI Hutch thinks with: where assistants may run, and which model new chats start with." },
  { id: "voice", label: "Voice", title: "Voice", subtitle: "How Hutch listens and speaks on this computer. Voice never approves an action." },
  { id: "vault", label: "Vault", title: "Vault", subtitle: "Secrets encrypted at rest with a master key outside the store. Values are write-only here." },
  { id: "creator", label: "Creator & Social", title: "Creator & Social", subtitle: "Connect social accounts, check token health, and set publishing safety and encoding defaults." },
  { id: "video-editor", label: "Video editor", title: "Video editor", subtitle: "Your style profile, the things Studio must never do, and how it renders drafts. Studio never posts without you." },
  { id: "phone", label: "Phone", title: "Phone", subtitle: "Paired phones and how they approve." },
  { id: "brief", label: "Brief and updates", title: "Brief and updates", subtitle: "When the morning brief is prepared and what Activity shows." },
  { id: "data", label: "Data and privacy", title: "Data and privacy", subtitle: "Memory, local files, export and delete." },
  { id: "relay", label: "Relay and sharing", title: "Relay and sharing", subtitle: "Your household and what goes through the relay." },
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

// Which failed load each tab depends on, and what to call it in the message.
const LOAD_KEY = { rules: "rules", channels: "channels", phone: "phone", relay: "relay", models: "models", connections: "models" };
const LOAD_WHAT = { rules: "standing rules", channels: "channels", phone: "paired phones", relay: "the Relay account", models: "the model list" };
// These tabs are nothing but the data that failed, so the error replaces them;
// the others also hold settings that still work, so the error sits above them.
const DATA_ONLY = new Set(["rules", "channels", "phone", "relay"]);

function withLoadError(id, body, loadErrors) {
  const key = LOAD_KEY[id];
  const message = loadErrors?.[key];
  if (!message) return body;
  const notice = `<p class="form-error" role="alert" data-load-error="${key}">Can't load ${LOAD_WHAT[key]}. ${escapeHtml(message)}</p>`;
  return DATA_ONLY.has(id) ? notice : `${notice}${body}`;
}

function wrapTab(id, activeTab, body, tab) {
  return `<section class="settings-tab-panel" data-settings-tab="${id}"${activeTab === id ? "" : " hidden"}>
    ${body.startsWith("<header") ? "" : `<header class="settings-tab-head"><h1 class="view-title" tabindex="-1">${escapeHtml(tab.title)}</h1><p class="view-subtitle">${escapeHtml(tab.subtitle)}</p></header>`}
    ${body}
  </section>`;
}

export function renderSettings(info, daemon, choice, settings = null, ui = {}, error = "", extras = {}) {
  const validIds = new Set(SETTINGS_TABS.map((t) => t.id));
  const activeTab = validIds.has(extras.tab) ? extras.tab : "general";
  const prefs = extras.preferences || {};
  const nav = `<nav class="settings-subnav" aria-label="Settings sections">${SETTINGS_TABS.map((t) => {
    const cur = t.id === activeTab ? ' aria-current="page"' : "";
    return `<a class="settings-subnav-link" href="#/settings/${t.id}"${cur}>${escapeHtml(t.label)}</a>`;
  }).join("")}</nav>`;

  const connectionsBody = `${
      extras.providers?.error
        ? `<p class="settings-status error" role="alert" data-provider-error="overview">${escapeHtml(extras.providers.error)}</p>`
        : ""
    }${renderProviderExperience(extras.providers?.overview || null, ui)}${renderProviders(settings, ui, extras.modelsCatalog)}
    <hutch-panel>
      <span slot="header" class="panel-title">Mail · Email accounts</span>
      <p class="settings-hint">Gmail, Microsoft 365/Outlook and custom IMAP/SMTP. Connect, test, reconnect and choose the default sender. The paired inbound Email channel stays under Telegram and email.</p>
      <a class="row-action" href="#/settings/email" data-connections-mail>Manage email accounts</a>
    </hutch-panel>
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

  const tabById = Object.fromEntries(SETTINGS_TABS.map((t) => [t.id, t]));
  const wrap = (id, body) => wrapTab(id, activeTab, withLoadError(id, body, extras.loadErrors), tabById[id]);
  const content = error || !settings
    ? `<div class="empty" data-settings-error><h2>Settings could not be read</h2><p>${escapeHtml(
        error || "The settings store is unavailable.",
      )}</p></div>`
    : `<div class="settings-layout">
        ${nav}
        <div class="settings-content">
          ${wrap("general", renderGeneralTab(prefs, extras.shortcutsCount, info, daemon))}
          ${wrap("appearance", renderAppearanceTab(choice, prefs, extras.screenReader || {}))}
          ${wrap("rules", renderRulesTab(extras.standingRules, ui.rulesFilter || "all"))}
          ${wrap("computer", activeTab === "computer" ? `<div data-computer-settings>${renderComputerSettings({ ...(extras.computer || {}), assistants: extras.assistants || [] })}</div>` : "")}
          ${wrap("connections", connectionsBody)}
          ${wrap("channels", renderChannelsTab(extras.channels))}
          ${wrap("email", renderEmailAccountsTab(extras, ui))}
          ${wrap("models", renderModelsTab(prefs, extras.modelsCatalog, daemon))}
          ${wrap("voice", renderVoiceTab(extras, prefs, ui))}
          ${wrap("vault", activeTab === "vault" ? renderVaultTab(extras.vault, extras.vaultError || "", ui.vaultUi || {}, !extras.vault && !extras.vaultError) : "")}
          ${wrap("creator", renderCreatorTab(extras, prefs, ui))}
          ${wrap("video-editor", activeTab === "video-editor" ? renderVideoEditorTab({ ...(extras.videoEditor || {}), prefs: prefs.creator || {}, loadError: Object.values(extras.videoEditor?.errors || {})[0] || "", runningJobs: extras.videoEditor?.runningJobs || 0 }) : "")}
          ${wrap("phone", renderPhoneTab(extras.pairedPhones, ui))}
          ${wrap("brief", renderBriefTab(prefs))}
          ${wrap("data", dataBody)}
          ${wrap("relay", renderRelayTab(extras.account, { dismissed: Boolean(ui?.relayDismissed) }))}
        </div>
      </div>`;

  return `<div class="settings-view" data-settings-view data-settings-available="${
    error || !settings ? "false" : "true"
  }" data-keychain-service="${escapeHtml(settings?.keychain_service || "")}" data-export-root="${escapeHtml(
    settings?.export_root || "",
  )}" data-delete-confirmation="${escapeHtml(settings?.delete_confirmation || "DELETE EVERYTHING")}">
    ${content}
  </div>`;
}
