import { escapeHtml } from "../util.js";
import { renderPermissions } from "../settings-sections.js";
import { BARRED_CLASSES } from "../permissions-model.js";
import { renderAiServiceAdvanced, renderAiServiceNow } from "./settings-ai-service.js";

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

const RULE_TONES = {
  active: "success",
  allow: "success",
  expired: "warning",
  exhausted: "warning",
  revoked: "danger",
};

function ruleRows(list) {
  return list
    .map((r) => {
      const state = String(r.state || r.effect || "active").toLowerCase();
      const tone = RULE_TONES[state] || "accent";
      const uses = r.max_uses
        ? `${Number(r.uses_used || 0)} of ${Number(r.max_uses)} uses`
        : "";
      const scope = r.scope_label || (typeof r.scope === "string" ? r.scope : "") || r.bot_id || "All assistants";
      return `<div class="settings-rule-row" data-rule-id="${escapeHtml(r.id)}" data-rule-state="${escapeHtml(state)}">
        <div class="settings-rule-main">
          <div class="settings-rule-head">
            <hutch-badge tone="${tone}">${escapeHtml(state === "allow" ? "Always allow" : state)}</hutch-badge>
            <strong>${escapeHtml(r.label || r.action_class || r.id)}</strong>
          </div>
          <span class="settings-hint">${escapeHtml(scope)}${uses ? ` · ${escapeHtml(uses)}` : ""}${r.expires_at ? ` · Expires ${escapeHtml(r.expires_at)}` : ""}</span>
        </div>
        <div class="settings-rule-actions">
          <hutch-button size="sm" variant="ghost" data-rule-edit="${escapeHtml(r.id)}">Edit</hutch-button>
          <hutch-button size="sm" variant="ghost" data-rule-revoke="${escapeHtml(r.id)}">Remove</hutch-button>
        </div>
      </div>`;
    })
    .join("");
}

function ruleSection(title, count, body) {
  return `<section class="settings-rule-group" data-rule-group>
    <header class="settings-rule-group-head"><h3>${escapeHtml(title)}</h3><span class="settings-hint">${count}</span></header>
    ${body}
  </section>`;
}

export function renderRulesTab(rules, filter = "all") {
  const list = Array.isArray(rules) ? rules : [];
  const allowed = list.filter((r) => ["active", "allow"].includes(String(r.state || r.effect || "active").toLowerCase()));
  const counts = { all: allowed.length + 2, allow: allowed.length, never: 1, ask: 1 };
  const filtersHtml = RULE_FILTERS.map(
    ([id, label]) => `<button type="button" class="segment" data-rules-filter="${id}" aria-pressed="${filter === id}">${escapeHtml(label)} ${counts[id]}</button>`,
  ).join("");

  const allowBody = allowed.length
    ? ruleRows(allowed)
    : '<p class="empty">No standing rules yet. Approving a class from an approval creates one here.</p>';
  const neverBody = `<div class="settings-rule-row settings-rule-default" data-rule-default="never">
    <div class="settings-rule-main">
      <div class="settings-rule-head"><hutch-badge tone="danger">Never</hutch-badge><strong>Never a standing rule</strong></div>
      <span class="settings-hint">${escapeHtml(BARRED_CLASSES.join(", "))} · Hutch default · can't be removed</span>
    </div>
  </div>`;
  const askBody = `<div class="settings-rule-row settings-rule-default" data-rule-default="ask">
    <div class="settings-rule-main">
      <div class="settings-rule-head"><hutch-badge tone="warning">Ask every time</hutch-badge><strong>Anything that spends money or leaves this computer</strong></div>
      <span class="settings-hint">Hutch default · can't be removed</span>
    </div>
  </div>`;

  const sections = [];
  if (filter === "all" || filter === "allow") sections.push(ruleSection("Always allow", allowed.length, allowBody));
  if (filter === "all" || filter === "never") sections.push(ruleSection("Never", 1, neverBody));
  if (filter === "all" || filter === "ask") sections.push(ruleSection("Ask every time", 1, askBody));
  const rowsHtml = sections.join("");

  return `<hutch-panel>
      <span slot="header" class="panel-title">Standing rules</span>
      <p class="settings-section-copy">Rules created from approvals let assistants repeat specific actions without asking again. Everything else asks each time.</p>
      <div class="segmented" role="group" aria-label="Filter rules">${filtersHtml}</div>
      <div class="settings-rules-list">${rowsHtml || '<p class="empty">No standing rules match this filter.</p>'}</div>
    </hutch-panel>
    ${renderPermissions()}`;
}

function channelHint(enabled, hasCredential, target, targetLabel) {
  if (!enabled) return "Off. Hutch isn't listening here.";
  if (!hasCredential) return "Needs a credential stored in the OS keychain.";
  return target ? `${targetLabel} ${escapeHtml(target)} · credential in the OS keychain` : "Credential in the OS keychain.";
}

export function renderChannelsTab(channels) {
  const tg = channels?.telegram || {};
  const em = channels?.email || {};
  const rules = Array.isArray(channels?.rules) ? channels.rules : [];
  const rulesHtml = rules
    .map((r) => `<div class="limit-row"><span>${escapeHtml(r.label)}</span><strong>${escapeHtml(r.value)}</strong></div><p class="settings-hint">${escapeHtml(r.note || "")}</p>`)
    .join("");
  const tgReady = tg.enabled && tg.token_in_keychain;
  const emReady = em.enabled && em.password_in_keychain;
  const tgBadge = !tg.enabled
    ? "Off"
    : !tg.token_in_keychain
      ? "Needs token"
      : !tg.chat_id
        ? "Needs chat"
        : "On";

  return `<hutch-panel>
      <span slot="header" class="panel-title">Connected channels</span>
      <p class="settings-section-copy">Start work from Telegram or email. Telegram approval buttons approve one time only in your paired private chat; lasting permissions stay on this computer and your paired phones.</p>
      <div class="settings-provider-list">
        <div class="settings-provider" data-channel="telegram" data-enabled="${tg.enabled ? "true" : "false"}">
          <div class="settings-rule-head">
            <strong>Telegram</strong>
            <hutch-badge tone="${tgReady ? "success" : tg.enabled ? "warning" : "neutral"}">${tgBadge}</hutch-badge>
          </div>
          <span class="settings-hint">${channelHint(tg.enabled, tg.token_in_keychain, tg.paired_user_id, "Paired user ID")}${
            tg.chat_id ? ` · approval buttons ${tg.approval_alerts ? "on" : "off"} for chat ${escapeHtml(tg.chat_id)}` : " · approval buttons need Find me in a private chat"
          }</span>
          <div><hutch-button size="sm" variant="secondary" data-channel-open="telegram">${tg.enabled ? "Manage" : "Connect Telegram"}</hutch-button></div>
        </div>
        <div class="settings-provider" data-channel="email" data-enabled="${em.enabled ? "true" : "false"}">
          <div class="settings-rule-head">
            <strong>Email</strong>
            <hutch-badge tone="${emReady ? "success" : em.enabled ? "warning" : "neutral"}">${emReady ? "On" : em.enabled ? "Needs password" : "Off"}</hutch-badge>
          </div>
          <span class="settings-hint">${channelHint(em.enabled, em.password_in_keychain, em.paired_address, "Paired address")}${em.imap_host ? ` · IMAP ${escapeHtml(em.imap_host)}` : ""}</span>
          <div><hutch-button size="sm" variant="secondary" data-channel-open="email">${em.enabled ? "Manage" : "Configure email"}</hutch-button></div>
        </div>
      </div>
      <p class="settings-hint">Hutch picks up changes here the next time it starts.</p>
    </hutch-panel>
    <hutch-panel>
      <span slot="header" class="panel-title">What a channel can do</span>
      ${rulesHtml}
    </hutch-panel>`;
}

export function renderModelsTab(prefs, catalog, daemon = null) {
  const m = prefs?.models || {};
  const mode = m.run_mode || "hybrid";
  const modeBtns = RUN_MODES.map(
    ([id, label]) => `<button type="button" class="segment" data-pref-choice="models.run_mode" data-pref-value="${id}" aria-pressed="${mode === id}">${label}</button>`,
  ).join("");
  const providers = Array.isArray(catalog?.providers) ? catalog.providers : [];
  const local = catalog?.local || {};
  const localModels = [
    ...((local.ollama?.models || []).map((item) => ({ ...item, provider: "Ollama" }))),
    ...((local.lmstudio?.models || []).map((item) => ({ ...item, provider: "LM Studio" }))),
  ];

  const modelOpts = [];
  for (const p of providers) {
    const models = Array.isArray(p.models) && p.models.length
      ? p.models
      : (p.default_model ? [p.default_model] : []);
    for (const id of models) modelOpts.push({ id, label: `${id} (${p.name || p.id})` });
  }
  for (const lm of localModels) {
    const id = lm.id || lm.name;
    if (id) modelOpts.push({ id, label: `${id} (${lm.provider})` });
  }
  const makeSelect = (key, current) => {
    const opts = ['<option value="">Let Hutch choose</option>']
      .concat(modelOpts.map((o) => `<option value="${escapeHtml(o.id)}"${current === o.id ? " selected" : ""}>${escapeHtml(o.label)}</option>`));
    return `<select class="settings-select" data-pref-input="${escapeHtml(key)}">${opts.join("")}</select>`;
  };

  const localListHtml = localModels.length
    ? localModels.map((lm) => `<div class="limit-row" data-local-model-row="${escapeHtml(lm.id || "")}"><span class="mono">${escapeHtml(lm.id || lm.name)}</span><span>${escapeHtml(`${lm.provider} · ${lm.size || "size unknown"}`)}</span></div>`).join("")
    : `<p class="settings-hint">No local models are answering right now. Ollama and LM Studio are checked on their default ports.</p>`;

  return `${renderAiServiceNow(catalog)}
    <hutch-panel>
      <span slot="header" class="panel-title">Where assistants may run</span>
      <div class="setting-row">
        <div class="setting-copy"><span class="setting-name">Run mode</span><span class="setting-note">Hybrid uses connected cloud services or local models. Local only keeps every job on this computer. Strict offline also stops web pages and update checks.</span></div>
        <div class="segmented" role="group" aria-label="Run mode">${modeBtns}</div>
      </div>
    </hutch-panel>
    <hutch-panel>
      <span slot="header" class="panel-title">New chats</span>
      <div class="setting-row">
        <div class="setting-copy"><span class="setting-name">Start with</span><span class="setting-note">The AI new chats start with.</span></div>
        ${makeSelect("models.default_model", m.default_model || "")}
      </div>
      <div class="setting-row">
        <div class="setting-copy"><span class="setting-name">If it's unavailable</span><span class="setting-note">What Hutch uses when that one doesn't answer.</span></div>
        ${makeSelect("models.fallback_model", m.fallback_model || "")}
      </div>
    </hutch-panel>
    <hutch-panel>
      <span slot="header" class="panel-title">On this computer</span>
      ${localListHtml}
      <div class="setting-row">
        <div class="setting-copy"><span class="setting-name">Download another model</span><span class="setting-note">The size is read from the Ollama registry before anything downloads.</span></div>
        <a class="row-action" href="#/onboarding">Open model setup</a>
      </div>
      <p class="view-note">In any chat, the model list only offers what your run mode allows.</p>
    </hutch-panel>
    ${renderAiServiceAdvanced(daemon)}`;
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

export function renderPhoneTab(phones, ui = {}) {
  const paired = Array.isArray(phones) ? phones : [];
  const rows = paired
    .map((phone) => {
      const name = phone.name || phone.id;
      const removing = ui.phoneRemoveId === phone.id;
      const confirm = removing
        ? `<div class="settings-notice" data-phone-remove-confirm-panel="${escapeHtml(phone.id)}">
            <strong>Remove ${escapeHtml(name)}?</strong>
            <p>Its device key is revoked in the daemon at once. Its signed decisions are refused immediately and it receives no further push alerts. Existing decisions stay in the transcript.</p>
            <div class="settings-rule-actions">
              <hutch-button size="sm" variant="danger" data-phone-remove-confirm="${escapeHtml(phone.id)}">Remove phone</hutch-button>
              <hutch-button size="sm" variant="ghost" data-phone-remove-cancel>Keep it paired</hutch-button>
            </div>
          </div>`
        : `<div class="settings-rule-actions">
            <hutch-button size="sm" variant="ghost" data-phone-remove="${escapeHtml(phone.id)}">Remove</hutch-button>
          </div>`;
      return `<div class="settings-rule-row" data-paired-phone="${escapeHtml(phone.id)}">
        <div class="settings-rule-main">
          <div class="settings-rule-head">
            <hutch-badge tone="success">Paired</hutch-badge>
            <strong>${escapeHtml(name)}</strong>
          </div>
          <span class="settings-hint">${escapeHtml(phone.platform || "phone")} · signed approvals · paired ${escapeHtml(phone.paired_at || "recently")}</span>
          ${confirm}
        </div>
      </div>`;
    })
    .join("");
  const session = ui.pairingSession;
  const pairing = session
    ? `<div class="settings-notice" data-pairing-session>
        <strong>Pairing code ${escapeHtml(session.code || "")}</strong>
        <p>Expires ${escapeHtml(session.expires_at || "")}. Single use. Scan the QR or paste this payload into the phone's Pairing field:</p>
        ${session.qr_svg ? `<div class="settings-pairing-qr" data-pairing-qr>${session.qr_svg}</div>` : ""}
        <code data-pairing-payload>${escapeHtml(session.qr || "")}</code>
      </div>`
    : "";
  const empty = paired.length
    ? rows
    : '<div class="settings-notice" data-no-paired-phones>No phones are paired on this computer yet. Desktop handles approvals locally until you pair one.</div>';
  return `<hutch-panel>
    <span slot="header" class="panel-title">Paired phones</span>
    <p class="settings-section-copy">Paired phones approve with a signed decision using a device key held on the phone and receive push alerts. Hutch stores only the phone's public key. Removing a phone revokes its key in the daemon at once.</p>
    <div class="settings-rule-actions">
      <hutch-button size="sm" variant="secondary" data-phone-pair>Pair a phone</hutch-button>
    </div>
    ${pairing}
    ${empty}
  </hutch-panel>
  <hutch-panel>
    <span slot="header" class="panel-title">How a paired phone approves</span>
    <div class="limit-row"><span>Decision</span><strong>Signed device key</strong></div>
    <p class="settings-hint">A header alone is refused. The daemon verifies the signature against the paired public key and records the decision as phone-originated only on success.</p>
    <div class="limit-row"><span>Remove a phone</span><strong>Stops at once</strong></div>
    <p class="settings-hint">Removal revokes the device key and push registration; the removed phone can no longer decide anything or receive pushes.</p>
  </hutch-panel>`;
}

