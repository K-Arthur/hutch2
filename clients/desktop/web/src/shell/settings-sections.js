import { escapeHtml } from "./util.js";
import {
  BATCHING_STATEMENT,
  BARRED_CLASSES,
  BARRED_STATEMENT,
  INTENT_CHECKER_STATEMENT,
  PERMISSION_TIERS,
  PERMISSIONS_INTRO,
  THREAD_REPLY_STATEMENT,
} from "./permissions-model.js";

const STATUS_LABELS = {
  connected: "Connected — real test call recorded",
  configured_untested: "Configured — no test call recorded",
  key_stored: "Key stored — not configured",
  key_missing: "Key missing from keychain",
  no_key: "No key stored",
};

export function statusLabel(status) {
  return STATUS_LABELS[status] || status || "Unknown";
}

function badgeTone(status) {
  if (status === "connected") return "success";
  if (status === "key_missing") return "error";
  if (status === "configured_untested" || status === "key_stored") return "warning";
  return "neutral";
}

function keyRefLine(provider) {
  if (!provider.key_required) {
    return `<div class="settings-kv"><span>Key</span><span data-key-required="false">Local model — no key in the keychain</span></div>`;
  }
  return `<div class="settings-kv"><span>Key reference</span><span class="mono" data-provider-key-ref>${escapeHtml(
    provider.key_ref || "none",
  )}</span></div>
  <div class="settings-kv"><span>Key present</span><span data-provider-key-present="${provider.key_present ? "true" : "false"}">${
    provider.key_present ? "Yes — in the OS keychain" : "No"
  }</span></div>`;
}

function botKeyLines(provider) {
  const keys = Array.isArray(provider.bot_keys) ? provider.bot_keys : [];
  if (!keys.length) return "";
  return `<div class="settings-subblock">
    <span class="settings-subtitle">Per-bot provisioning keys</span>
    ${keys
      .map(
        (key) => `<div class="settings-kv" data-provider-bot-key data-bot-id="${escapeHtml(key.bot_id)}">
          <span>${escapeHtml(key.bot_id)}</span>
          <span class="mono">${escapeHtml(key.key_ref)} · ${
            key.key_present ? "present" : "missing"
          } · provider limit ${escapeHtml(
            key.provider_spend_limit_usd === null || key.provider_spend_limit_usd === undefined
              ? "not recorded"
              : `$${key.provider_spend_limit_usd}`,
          )}</span>
        </div>`,
      )
      .join("")}
  </div>`;
}

function keyActions(provider, result, busy) {
  if (!provider.key_required) {
    if (!provider.configured) return "";
    return `<div class="settings-actions">
      <hutch-button kind="secondary" size="sm" data-settings-test-key="${escapeHtml(provider.id)}" ${
        busy ? "disabled" : ""
      }>Test call</hutch-button>
    </div>${testOutcome(result)}`;
  }
  const saveLabel = provider.key_present ? "Replace key" : "Add key";
  const removeEnabled = provider.key_present || provider.configured;
  return `<div class="settings-key-form">
    <label class="settings-field">
      <span class="settings-field-label">${provider.key_present ? "Replace key" : "Add key"} for ${escapeHtml(provider.name)}</span>
      <input class="settings-input" type="password" autocomplete="off" spellcheck="false"
        data-settings-key-input="${escapeHtml(provider.id)}"
        placeholder="Paste the key here. It goes to the OS keychain, never a file.">
    </label>
    <label class="settings-field settings-field-inline">
      <span class="settings-field-label">Model</span>
      <input class="settings-input" type="text" spellcheck="false"
        data-settings-model-input="${escapeHtml(provider.id)}"
        value="${escapeHtml(provider.model || provider.default_model || "")}">
    </label>
    <div class="settings-actions">
      <hutch-button kind="primary" size="sm" data-settings-save-key="${escapeHtml(provider.id)}" ${
        busy ? "loading disabled" : ""
      }>${saveLabel}</hutch-button>
      <hutch-button kind="secondary" size="sm" data-settings-test-key="${escapeHtml(provider.id)}" ${
        busy || !provider.key_present || !provider.configured ? "disabled" : ""
      }>Test call</hutch-button>
      <hutch-button kind="danger" size="sm" data-settings-remove-key="${escapeHtml(provider.id)}" ${
        busy || !removeEnabled ? "disabled" : ""
      }>Remove key</hutch-button>
    </div>
    <p class="settings-hint">Adding or replacing stores the key in the OS keychain (${escapeHtml(
      provider.key_ref || "",
    )}), writes the provider record and router choice, and runs a real test call before it says connected. A saved key alone is not a connection.</p>
  </div>${testOutcome(result)}`;
}

function testOutcome(result) {
  if (!result) return "";
  if (result.error) {
    return `<p class="settings-status error" role="alert" data-key-test-result="failed">${escapeHtml(
      result.error,
    )}</p>`;
  }
  const test = result.test_run || {};
  return `<p class="settings-status" role="status" data-key-test-result="passed">Test call succeeded${
    test.run_id ? ` — run ${escapeHtml(test.run_id)}` : ""
  }${test.provider ? ` · ${escapeHtml(test.provider)}` : ""}${
    test.model ? ` / ${escapeHtml(test.model)}` : ""
  }. The key reference stayed ${escapeHtml(result.key_ref || "the keychain")}; no key material is shown.</p>`;
}

export function renderProviders(settings, ui) {
  const providers = Array.isArray(settings?.providers) ? settings.providers : [];
  const notice = ui.notices?.providers || "";
  const rows = providers
    .map((provider) => {
      const result = ui.testResults?.[provider.id];
      return `<article class="settings-provider" data-provider-row="${escapeHtml(provider.id)}"
        data-provider-status="${escapeHtml(provider.status)}"
        data-key-present="${provider.key_present ? "true" : "false"}"
        data-key-ref="${escapeHtml(provider.key_ref || "")}"
        data-selected="${provider.selected ? "true" : "false"}">
        <div class="settings-provider-head">
          <div class="settings-provider-title">
            <span class="settings-provider-name">${escapeHtml(provider.name)}</span>
            <span class="settings-provider-kind">${escapeHtml(provider.kind)}${provider.selected ? " · selected for runs" : ""}</span>
          </div>
          <hutch-badge tone="${badgeTone(provider.status)}" label="${escapeHtml(statusLabel(provider.status))}"></hutch-badge>
        </div>
        <div class="settings-kv"><span>Provider id</span><span class="mono">${escapeHtml(provider.id)}</span></div>
        ${keyRefLine(provider)}
        <div class="settings-kv"><span>Model</span><span class="mono">${escapeHtml(
          provider.model || provider.default_model || "not recorded",
        )}</span></div>
        ${
          provider.tested && provider.test_run_id
            ? `<div class="settings-kv"><span>Last recorded test run</span><span class="mono">${escapeHtml(
                provider.test_run_id,
              )}</span></div>`
            : ""
        }
        ${botKeyLines(provider)}
        ${keyActions(provider, result, ui.busy?.provider === provider.id)}
      </article>`;
    })
    .join("");
  return `<hutch-panel data-settings-providers>
    <span slot="header" class="panel-title">Provider keys</span>
    <p class="settings-section-copy">Providers and their keys by reference only — the key material never appears here. Keys live only in the OS keychain; provider records carry the reference.</p>
    ${
      notice
        ? `<div class="settings-notice" role="status" data-settings-providers-notice>${escapeHtml(notice)}</div>`
        : ""
    }
    ${
      settings?.error
        ? `<p class="settings-status error" role="alert">${escapeHtml(settings.error)}</p>`
        : `<div class="settings-provider-list">${rows || `<p class="settings-hint">No providers are configured yet.</p>`}</div>`
    }
    <div class="settings-subscription" data-subscription-honest>
      <div>
        <strong>Subscription connect (Claude / ChatGPT)</strong>
        <span class="settings-hint">Not available in this build. Needs a daemon route. Nothing is shown as connected without a real test call.</span>
      </div>
      <hutch-badge state="idle" label="Needs a daemon route"></hutch-badge>
    </div>
  </hutch-panel>`;
}

export function renderDataLocation(settings) {
  const location = settings?.data_location || {};
  const entries = Array.isArray(location.entries) ? location.entries : [];
  const rows = entries
    .map(
      (entry) => `<div class="settings-kv" data-data-entry="${escapeHtml(entry.key)}" data-exists="${
        entry.exists ? "true" : "false"
      }">
        <span>${escapeHtml(entry.label)}</span>
        <span class="mono">${escapeHtml(entry.path)}</span>
      </div>`,
    )
    .join("");
  return `<hutch-panel data-settings-data-location>
    <span slot="header" class="panel-title">Data location</span>
    <p class="settings-section-copy">This is where Hutch's data lives on this machine. The path is the same folder the daemon reads and writes, and a person can open it directly.</p>
    <div class="settings-path-block">
      <span class="settings-field-label">Hutch data folder</span>
      <code class="settings-path" data-data-location>${escapeHtml(location.app_data || "")}</code>
    </div>
    ${
      location.workspace
        ? `<div class="settings-kv"><span>Workspace folder</span><span class="mono" data-workspace-location>${escapeHtml(
            location.workspace,
          )}</span></div>`
        : ""
    }
    <div class="settings-kv-list">${rows}</div>
  </hutch-panel>`;
}

export function renderExport(settings, ui) {
  const result = ui.exportResult;
  const root = settings?.export_root || "~/Hutch exports";
  return `<hutch-panel data-settings-export>
    <span slot="header" class="panel-title">Export everything</span>
    <p class="settings-section-copy">One action writes a plain folder a person can read without Hutch: transcripts (raw JSON Lines plus readable run summaries), memory files, and bot, policy, provider, router and desktop settings as plain files. Provider keys are never included — only keychain references.</p>
    <div class="settings-actions">
      <hutch-button kind="primary" size="sm" data-action="export-everything" ${
        ui.busy?.export ? "loading disabled" : ""
      }>Export everything</hutch-button>
      <span class="settings-hint">Creates a new folder under <code>${escapeHtml(root)}</code>.</span>
    </div>
    ${
      result
        ? `<div class="settings-result" role="status" data-export-result data-export-path="${escapeHtml(
            result.path || "",
          )}" data-export-count="${Number(result.counts?.files || result.files?.length || 0)}">
          <strong>Export written.</strong>
          <div class="settings-kv"><span>Folder</span><span class="mono" data-export-path-text>${escapeHtml(
            result.path || "",
          )}</span></div>
          <div class="settings-kv"><span>Files</span><span>${Number(
            result.counts?.files || result.files?.length || 0,
          )} plain files · ${Number(result.counts?.transcript_records || 0)} transcript records</span></div>
          ${
            Array.isArray(result.files) && result.files.length
              ? `<p class="settings-hint" data-export-files>${escapeHtml(result.files.join(", "))}</p>`
              : ""
          }
        </div>`
        : ""
    }
    ${
      ui.exportError
        ? `<p class="settings-status error" role="alert" data-export-error>${escapeHtml(
            ui.exportError,
          )}</p>`
        : ""
    }
  </hutch-panel>`;
}

export function renderDelete(settings, ui) {
  const phrase = settings?.delete_confirmation || "DELETE EVERYTHING";
  const result = ui.deleteResult;
  return `<hutch-panel data-settings-delete>
    <span slot="header" class="panel-title">Delete everything</span>
    <p class="settings-section-copy">This is your own direct action in Settings. No bot, standing rule or run can reach it.</p>
    <div class="settings-danger-copy">
      <p><strong>Removes:</strong> provider keys stored by Hutch in the OS keychain; transcripts; memory files; bot configuration; provider configuration; router and policy configuration; onboarding and approval settings; engine state, logs, practice data and engine data.</p>
      <p><strong>Leaves:</strong> your workspace files, exports outside the Hutch data folder, and unrelated OS keychain entries.</p>
    </div>
    <div class="settings-confirm-row">
      <label class="settings-field">
        <span class="settings-field-label">Type <code>${escapeHtml(phrase)}</code> to confirm</span>
        <input class="settings-input" type="text" spellcheck="false" autocomplete="off"
          data-delete-confirm-input placeholder="${escapeHtml(phrase)}">
      </label>
      <hutch-button kind="danger" size="sm" data-action="delete-everything" disabled ${
        ui.busy?.delete ? "loading" : ""
      }>Delete everything</hutch-button>
    </div>
    ${
      ui.deleteError
        ? `<p class="settings-status error" role="alert" data-delete-error>${escapeHtml(
            ui.deleteError,
          )}</p>`
        : ""
    }
    ${
      result
        ? `<div class="settings-result" role="status" data-delete-result>
          <strong>Deleted.</strong>
          <div class="settings-kv"><span>Removed stores</span><span data-delete-removed>${escapeHtml(
            (result.removed || []).join(", ") || "none",
          )}</span></div>
          <div class="settings-kv"><span>Keychain entries removed</span><span class="mono" data-delete-keys>${escapeHtml(
            (result.keys_removed || []).join(", ") || "none",
          )}</span></div>
          <div class="settings-kv"><span>Left untouched</span><span data-delete-left>${escapeHtml(
            result.left?.workspace
              ? `workspace ${result.left.workspace}; exports outside the data folder; unrelated keychain entries`
              : "exports outside the data folder; unrelated keychain entries",
          )}</span></div>
          <div class="settings-kv"><span>Setup after delete</span><span data-delete-setup-state>${escapeHtml(
            result.status?.state || "new",
          )}</span></div>
        </div>`
        : ""
    }
  </hutch-panel>`;
}

export function renderPermissions() {
  const tiers = PERMISSION_TIERS.map(
    (tier) => `<div class="settings-permission-tier" data-permission-tier="${escapeHtml(
      tier.id,
    )}" data-term="${escapeHtml(tier.term)}" data-detail="${escapeHtml(tier.detail)}">
      <dt class="settings-permission-term">${escapeHtml(tier.term)}</dt>
      <dd class="settings-permission-detail">${escapeHtml(tier.detail)}</dd>
    </div>`,
  ).join("");
  return `<hutch-panel data-settings-permissions>
    <span slot="header" class="panel-title">The permission list</span>
    <p class="settings-section-copy" data-permissions-intro>${escapeHtml(PERMISSIONS_INTRO)}</p>
    <dl class="settings-permission-list">${tiers}</dl>
    <div class="settings-permission-prose">
      <p data-permission-barred data-barred-classes="${escapeHtml(BARRED_CLASSES.join(","))}">${escapeHtml(
        BARRED_STATEMENT,
      )}</p>
      <p data-permission-thread-reply>${escapeHtml(THREAD_REPLY_STATEMENT)}</p>
      <p data-permission-intent-checker>${escapeHtml(INTENT_CHECKER_STATEMENT)}</p>
      <p data-permission-batching>${escapeHtml(BATCHING_STATEMENT)}</p>
    </div>
  </hutch-panel>`;
}

export function renderMemory(settings) {
  const memory = settings?.memory;
  if (!memory || memory.available === false) {
    return `<hutch-panel data-settings-memory data-memory-available="false">
      <span slot="header" class="panel-title">Memory</span>
      <p class="settings-status error" role="alert">The memory files could not be read: ${escapeHtml(
        memory?.reason || "unknown error",
      )}</p>
    </hutch-panel>`;
  }
  const about = memory.about_you || {};
  const bots = Array.isArray(memory.bots) ? memory.bots : [];
  const botRows = bots
    .map((bot) => {
      const shared = Array.isArray(bot.shared_with) ? bot.shared_with : [];
      const readers = Array.isArray(bot.readers) ? bot.readers : [];
      const others = readers.filter((reader) => reader !== bot.bot_id);
      const readersText = others.length
        ? `Read by this assistant and ${others.join(", ")}`
        : "Read by only this assistant (default; no shared_with grants)";
      const grantsText = shared.length ? shared.join(", ") : "none";
      return `<article class="settings-memory-bot" data-memory-bot="${escapeHtml(
        bot.bot_id,
      )}" data-bot-name="${escapeHtml(bot.bot_name || bot.bot_id)}" data-configured="${
        bot.configured ? "true" : "false"
      }" data-memory-path="${escapeHtml(bot.relative || "")}" data-memory-exists="${
        bot.exists ? "true" : "false"
      }" data-shared-with="${escapeHtml(JSON.stringify(shared))}" data-readers="${escapeHtml(
        JSON.stringify(readers),
      )}">
        <div class="settings-memory-head">
          <span class="settings-provider-name">${escapeHtml(bot.bot_name || bot.bot_id)}</span>
          <span class="settings-provider-kind mono">${escapeHtml(bot.bot_id)}</span>
          <hutch-badge tone="${bot.exists ? "success" : "neutral"}" label="${
            bot.exists ? "Memory file present" : "No memory file yet"
          }"></hutch-badge>
        </div>
        <div class="settings-kv"><span>Own memory file</span><span class="mono">${escapeHtml(
          bot.relative || "",
        )}</span></div>
        <div class="settings-kv"><span>Who may read it</span><span>${escapeHtml(readersText)}</span></div>
        <div class="settings-kv"><span>shared_with grants</span><span>${escapeHtml(grantsText)}</span></div>
      </article>`;
    })
    .join("");
  const privateChat = memory.private_chat || {};
  return `<hutch-panel data-settings-memory data-memory-available="true">
    <span slot="header" class="panel-title">Memory</span>
    <p class="settings-section-copy">The memory split is a privacy rule, not a filing preference: per-assistant memory is unread by other assistants unless you grant it. These are local files you can open and edit.</p>
    <div class="settings-memory-about" data-about-you data-relative="${escapeHtml(
      about.relative || "memory/about-you.md",
    )}" data-exists="${about.exists ? "true" : "false"}" data-path="${escapeHtml(about.path || "")}">
      <div class="settings-memory-head">
        <span class="settings-provider-name">About You</span>
        <hutch-badge tone="${about.exists ? "success" : "neutral"}" label="${
          about.exists ? "Present" : "No file yet"
        }"></hutch-badge>
      </div>
      <p class="settings-hint">One shared file every assistant reads. <code>${escapeHtml(
        about.path || "",
      )}</code></p>
    </div>
    <div class="settings-memory-bots" data-memory-bots>${botRows}</div>
    <div class="settings-private-chat" data-private-chat data-private-chat-rule="${escapeHtml(
      privateChat.rule || "Private chats keep cost only, no content.",
    )}">
      <strong>${escapeHtml(privateChat.rule || "Private chats keep cost only, no content.")}</strong>
      <p class="settings-hint">${escapeHtml(
        privateChat.availability ||
          "The private chat surface is open from the Private switch on New chat. Its content is live only; closing it or reloading leaves only the cost record, with no content.",
      )}</p>
    </div>
  </hutch-panel>`;
}
