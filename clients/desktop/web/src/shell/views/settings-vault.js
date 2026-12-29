import { escapeHtml } from "../util.js";

const KINDS = [
  "provider_key",
  "plan_key",
  "chatgpt_tokens",
  "fcm_credential",
  "channel_credential",
  "platform_tokens",
  "videogen_key",
  "mcp_credential",
  "api_key",
  "oauth_client",
  "oauth_tokens",
  "access_token",
  "refresh_token",
  "integration_credential",
  "service_credential",
  "ssh_key",
  "generic",
];

function statusPanel(status, errors) {
  const present = status?.key_present === true;
  const tone = present ? "success" : "warning";
  const label = present ? "Master key loaded" : "Master key unavailable";
  const errorText = !present && status?.key_error ? `<p class="form-error" role="alert">${escapeHtml(status.key_error)}</p>` : "";
  const recordError = errors?.["/v1/vault/records"]
    ? `<p class="form-error" role="alert" data-vault-records-error>${escapeHtml(errors["/v1/vault/records"])}</p>`
    : "";
  return `<hutch-panel data-vault-status>
    <span slot="header" class="panel-title">Encryption status</span>
    <div class="setting-row">
      <div class="setting-copy">
        <span class="setting-name"><hutch-badge tone="${tone}">${label}</hutch-badge> ${escapeHtml(status?.cipher || "XChaCha20-Poly1305")}</span>
        <span class="setting-note">Key source: ${escapeHtml(status?.key_source || "not configured")} · Active key: ${escapeHtml(status?.active_key_id || "none")} · Records: ${Number(status?.record_count || 0)} · Audit verified: ${status?.audit_verified ? "yes" : "no"}</span>
      </div>
      <div class="setting-actions">
        <hutch-button size="sm" variant="secondary" data-vault-verify>Verify envelopes</hutch-button>
        <hutch-button size="sm" variant="secondary" data-vault-rotate>Rotate key</hutch-button>
      </div>
    </div>
    ${errorText}${recordError}
  </hutch-panel>`;
}

function createPanel(status) {
  const disabled = status?.key_present === true ? "" : " disabled";
  const kinds = KINDS.map((kind) => `<option value="${kind}">${kind}</option>`).join("");
  return `<hutch-panel data-vault-create-panel>
    <span slot="header" class="panel-title">Store a secret</span>
    <form data-vault-create autocomplete="off">
      <div class="setting-row">
        <label class="setting-copy"><span class="setting-name">Record id</span>
          <input class="settings-input" name="id" placeholder="openai" pattern="[a-z0-9][a-z0-9._-]{0,63}" required>
        </label>
        <label class="setting-copy"><span class="setting-name">Kind</span>
          <select class="settings-select" name="kind">${kinds}</select>
        </label>
      </div>
      <div class="setting-row">
        <label class="setting-copy"><span class="setting-name">Label</span>
          <input class="settings-input" name="label" placeholder="OpenAI API key">
        </label>
        <label class="setting-copy"><span class="setting-name">Owner (optional)</span>
          <input class="settings-input" name="owner" placeholder="user or bot:alpha">
        </label>
      </div>
      <div class="setting-row">
        <label class="setting-copy"><span class="setting-name">Secret value</span>
          <input class="settings-input" type="password" name="value" autocomplete="off" spellcheck="false" required>
          <span class="setting-note">Encrypted at rest with XChaCha20-Poly1305. The value is write-only and never shown again.</span>
        </label>
        <div class="setting-actions"><hutch-button size="sm" variant="primary" type="submit"${disabled}>Store secret</hutch-button></div>
      </div>
    </form>
  </hutch-panel>`;
}

function recordRows(records) {
  if (!records?.length) {
    return '<p class="empty">No vault records yet. Store a secret above, then reference it as vault:user/&lt;id&gt; or vault:bot/&lt;bot&gt;/&lt;id&gt;.</p>';
  }
  return records
    .map((record) => {
      const id = escapeHtml(record.id || "");
      const revoked = record.revoked === true;
      const grants = Array.isArray(record.grants) && record.grants.length ? ` · shares: ${escapeHtml(record.grants.join(", "))}` : "";
      return `<div class="settings-rule-row" data-vault-record="${id}">
        <div class="settings-rule-main">
          <div class="settings-rule-head">
            <hutch-badge tone="${revoked ? "danger" : "success"}">${revoked ? "revoked" : "active"}</hutch-badge>
            <strong>${escapeHtml(record.label || record.id || "")}</strong>
            <span class="settings-hint">${escapeHtml(record.kind || "")} · rev ${Number(record.revision || 1)}</span>
          </div>
          <span class="settings-hint">${escapeHtml(record.reference || "")} · owner ${escapeHtml(record.owner || "user")}${grants}</span>
          <div class="settings-rule-actions">
            <input class="settings-input" type="password" autocomplete="off" data-vault-value-input placeholder="New value" aria-label="New value for ${id}">
            <hutch-button size="sm" variant="ghost" data-vault-replace="${id}">Replace value</hutch-button>
            ${revoked ? "" : `<hutch-button size="sm" variant="ghost" data-vault-revoke="${id}">Revoke</hutch-button>`}
            <hutch-button size="sm" variant="ghost" data-vault-delete="${id}">Delete</hutch-button>
          </div>
        </div>
      </div>`;
    })
    .join("");
}

function auditList(entries) {
  if (!entries?.length) return '<p class="empty">No audit entries yet.</p>';
  return entries
    .slice(-12)
    .reverse()
    .map((entry) => `<li><code>${escapeHtml(entry.action || "")}</code> · ${escapeHtml(entry.actor || "")} · ${escapeHtml(entry.record || "")} · ${escapeHtml(entry.outcome || "")}${entry.detail ? ` · ${escapeHtml(entry.detail)}` : ""}</li>`)
    .join("");
}

function capabilityList(capabilities) {
  if (!capabilities?.length) return '<p class="empty">No live capability handles.</p>';
  return capabilities
    .map((capability) => {
      const id = escapeHtml(capability.id || "");
      return `<div class="settings-rule-row" data-vault-capability="${id}">
        <div class="settings-rule-main">
          <strong>${id}</strong>
          <span class="settings-hint">${escapeHtml(capability.principal || "")} · ${escapeHtml((capability.allowed_refs || []).join(", "))} · expires ${Number(capability.expires_at || 0)}</span>
        </div>
        <hutch-button size="sm" variant="ghost" data-vault-cap-revoke="${id}">Revoke</hutch-button>
      </div>`;
    })
    .join("");
}

export function renderVaultTab(vault, error, ui = {}, loading = false) {
  const banner = error
    ? `<p class="form-error" role="alert" data-vault-error>Could not load the Vault. ${escapeHtml(error)}</p>`
    : ui?.error
      ? `<p class="form-error" role="alert" data-vault-error>${escapeHtml(ui.error)}</p>`
      : ui?.notice
        ? `<p class="setting-note" role="status" data-vault-notice>${escapeHtml(ui.notice)}</p>`
        : "";
  if (!vault?.available) {
    const reason = loading ? "Loading the vault…" : `The Vault is unavailable: ${vault?.reason || error || "daemon not connected"}`;
    return `<div data-vault-settings data-vault-available="false"><hutch-panel><span slot="header" class="panel-title">Vault</span><p class="form-error" role="alert">${escapeHtml(reason)}</p></hutch-panel></div>`;
  }
  return `<div data-vault-settings data-vault-available="true">
    ${banner}
    ${statusPanel(vault.status || {}, vault.errors || {})}
    ${createPanel(vault.status || {})}
    <hutch-panel data-vault-records>
      <span slot="header" class="panel-title">Secrets</span>
      ${recordRows(vault.records || [])}
    </hutch-panel>
    <hutch-panel data-vault-capabilities>
      <span slot="header" class="panel-title">Bot capability handles</span>
      ${capabilityList(vault.capabilities || [])}
    </hutch-panel>
    <hutch-panel data-vault-audit>
      <span slot="header" class="panel-title">Audit history</span>
      <ul class="vault-audit-list">${auditList(vault.audit || [])}</ul>
    </hutch-panel>
  </div>`;
}
