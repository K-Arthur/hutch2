import { escapeHtml } from "../util.js";
import { renderPermissions } from "../settings-sections.js";

const RULE_FILTERS = [
  ["all", "All"],
  ["allow", "Always allow"],
  ["never", "Never"],
  ["ask", "Ask every time"],
];

const RUN_MODES = [
  ["hybrid", "Hybrid"],
  ["local_only", "Local only"],
  ["strict_offline", "Strict offline"],
];

export function renderRulesTab(rules, filter = "all") {
  const list = Array.isArray(rules) ? rules : [];
  const filtered = filter === "all"
    ? list
    : list.filter((r) => String(r.effect || "allow").toLowerCase() === filter);
  const filtersHtml = RULE_FILTERS.map(
    ([id, label]) => `<button type="button" class="segment" data-rules-filter="${id}" aria-pressed="${filter === id}">${label}</button>`,
  ).join("");
  const rowsHtml = filtered.length
    ? filtered.map((r) => `<div class="settings-rule-row" data-rule-id="${escapeHtml(r.id)}">
        <div class="settings-rule-main">
          <div class="settings-rule-head">
            <hutch-badge tone="${r.effect === "never" ? "danger" : r.effect === "ask" ? "warning" : "success"}">${escapeHtml(r.effect || "allow")}</hutch-badge>
            <strong>${escapeHtml(r.label || r.action || r.id)}</strong>
          </div>
          <span class="settings-hint">${escapeHtml(r.scope || r.bot_id || "All assistants")} ${r.expires_at ? `· Expires ${r.expires_at}` : ""}</span>
        </div>
        <div class="settings-rule-actions">
          <hutch-button size="sm" variant="ghost" data-rule-edit="${escapeHtml(r.id)}">Edit</hutch-button>
          <hutch-button size="sm" variant="ghost" data-rule-revoke="${escapeHtml(r.id)}">Remove</hutch-button>
        </div>
      </div>`).join("")
    : '<p class="empty">No standing rules match this filter. Hutch asks before sensitive actions by default.</p>';

  return `<hutch-panel>
      <span slot="header" class="panel-title">Standing rules</span>
      <p class="settings-section-copy">Rules created from approvals let assistants repeat or avoid specific actions without nagging.</p>
      <div class="segmented" role="group" aria-label="Filter rules">${filtersHtml}</div>
      <div class="settings-rules-list">${rowsHtml}</div>
    </hutch-panel>
    ${renderPermissions()}`;
}

export function renderChannelsTab(channels) {
  const tg = channels?.telegram || {};
  const em = channels?.email || {};
  const rules = Array.isArray(channels?.rules) ? channels.rules : [];
  const rulesHtml = rules.map((r) => `<div class="limit-row"><span>${escapeHtml(r.label)}</span><strong>${escapeHtml(r.value)}</strong></div>`).join("");

  return `<hutch-panel>
      <span slot="header" class="panel-title">Remote messaging channels</span>
      <p class="settings-section-copy">Start chats from Telegram or email while keeping approvals and file access locked on this device.</p>
      <div class="settings-provider-list">
        <div class="settings-provider">
          <div class="settings-rule-head">
            <strong>Telegram</strong>
            <hutch-badge tone="${tg.enabled && tg.token_in_keychain ? "success" : "neutral"}">${tg.enabled ? (tg.token_in_keychain ? "Connected" : "Needs bot token") : "Off"}</hutch-badge>
          </div>
          <span class="settings-hint">${tg.bot_username ? `@${escapeHtml(tg.bot_username)} · Token saved in OS keychain` : "Store your Telegram bot token in the OS keychain and allow specific usernames."}</span>
          <div><hutch-button size="sm" variant="secondary" data-channel-open="telegram">${tg.enabled ? "Configure" : "Connect Telegram"}</hutch-button></div>
        </div>
        <div class="settings-provider">
          <div class="settings-rule-head">
            <strong>Email</strong>
            <hutch-badge tone="${em.enabled ? "success" : "neutral"}">${em.enabled ? "Configured" : "Off"}</hutch-badge>
          </div>
          <span class="settings-hint">${em.address ? escapeHtml(em.address) : "Forward messages from approved senders to start workspace runs."}</span>
          <div><hutch-button size="sm" variant="secondary" data-channel-open="email">${em.enabled ? "Configure" : "Configure email"}</hutch-button></div>
        </div>
      </div>
    </hutch-panel>
    <hutch-panel>
      <span slot="header" class="panel-title">Channel safety boundaries</span>
      ${rulesHtml}
    </hutch-panel>`;
}

export function renderModelsTab(prefs, catalog) {
  const m = prefs?.models || {};
  const mode = m.run_mode || "hybrid";
  const modeBtns = RUN_MODES.map(
    ([id, label]) => `<button type="button" class="segment" data-pref-choice="models.run_mode" data-pref-value="${id}" aria-pressed="${mode === id}">${label}</button>`,
  ).join("");
  const providers = Array.isArray(catalog?.providers) ? catalog.providers : [];
  const local = catalog?.local || {};
  const localModels = Array.isArray(local.models) ? local.models : [];

  const modelOpts = [];
  for (const p of providers) {
    if (p.configured && p.default_model) modelOpts.push({ id: p.default_model, label: `${p.default_model} (${p.name || p.id})` });
  }
  for (const lm of localModels) {
    const id = lm.name || lm.id;
    if (id) modelOpts.push({ id, label: `${id} (Local)` });
  }
  const makeSelect = (key, current) => {
    const opts = ['<option value="">Workspace auto-route</option>']
      .concat(modelOpts.map((o) => `<option value="${escapeHtml(o.id)}"${current === o.id ? " selected" : ""}>${escapeHtml(o.label)}</option>`));
    return `<select class="settings-select" data-pref-input="${escapeHtml(key)}">${opts.join("")}</select>`;
  };

  const localListHtml = localModels.length
    ? localModels.map((lm) => `<div class="limit-row"><span class="mono">${escapeHtml(lm.name || lm.id)}</span><span>${escapeHtml(lm.size_label || "Ready")}</span></div>`).join("")
    : `<p class="settings-hint">${local.available ? "No local weights downloaded yet." : "Local engine runtime not detected on PATH."}</p>`;

  return `<hutch-panel>
      <span slot="header" class="panel-title">Model routing</span>
      <div class="setting-row">
        <div class="setting-copy"><span class="setting-name">Run mode</span><span class="setting-note">Hybrid picks the best configured model; Strict offline blocks cloud providers cleanly.</span></div>
        <div class="segmented" role="group" aria-label="Run mode">${modeBtns}</div>
      </div>
      <div class="setting-row">
        <div class="setting-copy"><span class="setting-name">Default model</span><span class="setting-note">Used for new chats unless overridden per assistant.</span></div>
        ${makeSelect("models.default_model", m.default_model || "")}
      </div>
      <div class="setting-row">
        <div class="setting-copy"><span class="setting-name">Fallback model</span><span class="setting-note">Used if the primary provider is unavailable or offline.</span></div>
        ${makeSelect("models.fallback_model", m.fallback_model || "")}
      </div>
    </hutch-panel>
    <hutch-panel>
      <span slot="header" class="panel-title">Local models on this computer</span>
      ${localListHtml}
      <div class="setting-row">
        <div class="setting-copy"><span class="setting-name">Download starter local model</span><span class="setting-note">Runs private chats and offline tasks without network access.</span></div>
        <hutch-button size="sm" variant="secondary" data-action="download-local-model">Check / download</hutch-button>
      </div>
    </hutch-panel>`;
}

export function renderBriefTab(prefs) {
  const b = prefs?.brief || {};
  const sw = (path, label, note, val) => `<div class="setting-row">
    <div class="setting-copy"><span class="setting-name">${escapeHtml(label)}</span><span class="setting-note">${escapeHtml(note)}</span></div>
    <button type="button" class="toggle" role="switch" aria-checked="${val ? "true" : "false"}" data-pref-toggle="${escapeHtml(path)}"></button>
  </div>`;
  return `<hutch-panel>
    <span slot="header" class="panel-title">Morning Brief & Activity</span>
    <div class="setting-row">
      <div class="setting-copy"><span class="setting-name">Weekday delivery</span><span class="setting-note">Local wall-clock time to compile the Morning Brief.</span></div>
      <input type="time" class="settings-time-input" value="${escapeHtml(b.weekday_time || "07:30")}" data-pref-input="brief.weekday_time">
    </div>
    <div class="setting-row">
      <div class="setting-copy"><span class="setting-name">Weekend delivery</span><span class="setting-note">Local wall-clock time on Saturdays and Sundays.</span></div>
      <input type="time" class="settings-time-input" value="${escapeHtml(b.weekend_time || "09:00")}" data-pref-input="brief.weekend_time">
    </div>
    ${sw("brief.show_finished_work", "Show finished work in Activity", "Include completed background runs in the Updates stream.", b.show_finished_work !== false)}
    ${sw("brief.show_watcher_changes", "Show watcher changes", "Surface file and repo watcher events.", b.show_watcher_changes !== false)}
    ${sw("brief.show_spend_limits", "Spend limit notices", "Alert when daily or per-run budgets approach threshold.", b.show_spend_limits !== false)}
    ${sw("brief.show_housekeeping", "Housekeeping notices", "Surface routine maintenance and feed digest updates.", b.show_housekeeping !== false)}
  </hutch-panel>`;
}

export function renderPhoneTab() {
  return `<hutch-panel>
    <span slot="header" class="panel-title">Phone companion</span>
    <p class="settings-section-copy">Phone pairing and push approvals arrive with the companion mobile build.</p>
    <div class="settings-notice">No phones are paired on this computer yet. Desktop handles all approvals locally.</div>
  </hutch-panel>`;
}

export function renderRelayTab() {
  return `<hutch-panel>
    <span slot="header" class="panel-title">Relay & sharing</span>
    <p class="settings-section-copy">Encrypted off-device relay is disabled until end-to-end relay keys are configured.</p>
    <div class="settings-notice">All workspace data, transcripts, and keys remain strictly on this machine.</div>
  </hutch-panel>`;
}
