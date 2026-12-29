import { escapeHtml } from "../util.js";

const CATEGORY_FILTERS = [
  ["all", "All"],
  ["models", "Models"],
  ["media", "Media"],
  ["image", "Image"],
  ["video", "Video"],
  ["speech", "Speech"],
  ["music", "Music"],
  ["search", "Search"],
];

const CAPABILITY_FILTERS = [
  ["", "Any capability"],
  ["tools", "Tools"],
  ["vision", "Vision"],
  ["image_generation", "Image generation"],
  ["image_editing", "Image editing"],
  ["video_text_to_video", "Video generation"],
  ["video_image_to_video", "Image to video"],
  ["speech_synthesis", "Speech"],
  ["transcription", "Transcription"],
  ["music_generation", "Music"],
  ["web_search", "Web search"],
];

const CONNECTION_BADGE = {
  connected: ["success", "Connected"],
  unverified: ["warning", "Unverified"],
  disconnected: ["neutral", "Disconnected"],
  ambiguous: ["error", "Choose account"],
};

function badge(tone, label) {
  return `<hutch-badge tone="${tone}" label="${escapeHtml(label)}"></hutch-badge>`;
}

function errorNotice(message, key) {
  if (!message) return "";
  return `<p class="settings-status error" role="alert" data-provider-error="${escapeHtml(key)}">${escapeHtml(message)}</p>`;
}

function capabilityChips(provider) {
  const supported = Array.isArray(provider.supported_capabilities) ? provider.supported_capabilities : [];
  const conditional = Array.isArray(provider.conditional_capabilities) ? provider.conditional_capabilities : [];
  const unverified = Array.isArray(provider.unverified_capabilities) ? provider.unverified_capabilities : [];
  const chips = [];
  supported.forEach((capability) => chips.push(`<span class="provider-chip" data-cap-state="supported">${escapeHtml(capability)}</span>`));
  conditional.forEach((capability) => chips.push(`<span class="provider-chip" data-cap-state="conditional">${escapeHtml(capability)} · model/workflow</span>`));
  if (unverified.length) {
    chips.push(`<span class="provider-chip" data-cap-state="unverified">Not wired: ${escapeHtml(unverified.slice(0, 6).join(", "))}${unverified.length > 6 ? ` +${unverified.length - 6}` : ""}</span>`);
  }
  return `<div class="provider-chips" aria-label="Capabilities">${chips.join("") || '<span class="settings-hint">No capability is wired for this provider yet.</span>'}</div>`;
}

function authRoutes(provider) {
  const routes = Array.isArray(provider.auth_routes) ? provider.auth_routes : [];
  if (!routes.length) return "";
  return `<div class="provider-auth">${routes
    .map(
      (route) => `<div class="provider-auth-row" data-auth-kind="${escapeHtml(route.kind || "")}">
        <span>${escapeHtml(route.label || route.kind || "Route")}</span>
        <span class="settings-hint">${escapeHtml(route.status || "")}${route.billing ? ` · ${escapeHtml(route.billing)}` : ""}${route.note ? ` · ${escapeHtml(route.note)}` : ""}</span>
      </div>`,
    )
    .join("")}</div>`;
}

function modelProviderItem(provider) {
  const models = Array.isArray(provider.models) ? provider.models : [];
  const runtimes = Array.isArray(provider.runtimes) ? provider.runtimes : [];
  const status = provider.connected ? ["success", "Connected"] : provider.configured ? ["warning", "Configured"] : ["neutral", "Not connected"];
  return `<article class="settings-provider provider-item" data-provider-item data-kind="model"
      data-categories="models" data-capabilities="${escapeHtml((provider.declared_capabilities || []).join(" "))}"
      data-name="${escapeHtml(`${provider.id} ${provider.name || ""} ${provider.notes || ""}`.toLowerCase())}">
    <div class="settings-provider-head">
      <div class="settings-provider-title">
        <span class="settings-provider-name">${escapeHtml(provider.name || provider.id)}</span>
        <span class="settings-provider-kind">${escapeHtml(provider.category || "hosted")} · ${escapeHtml(provider.kind || "")} · ${escapeHtml(provider.billing || "billing unknown")}</span>
      </div>
      ${badge(status[0], status[1])}
    </div>
    ${provider.notes ? `<p class="settings-section-copy">${escapeHtml(provider.notes)}</p>` : ""}
    <div class="settings-kv"><span>Provider id</span><span class="mono">${escapeHtml(provider.id)}</span></div>
    <div class="settings-kv"><span>Protocol</span><span>${escapeHtml(provider.protocol || "not recorded")}</span></div>
    <div class="settings-kv"><span>Models</span><span>${models.length ? `${models.length} discovered · ${escapeHtml(models.slice(0, 3).map((model) => model.id || model.name || "").filter(Boolean).join(", "))}` : "No live model metadata yet"}</span></div>
    <div class="settings-kv"><span>Runtimes</span><span class="mono">${escapeHtml(runtimes.join(", ") || "not recorded")}</span></div>
    ${authRoutes(provider)}
    ${provider.accounts?.length ? accountsBlock(provider, "model") : ""}
    <div class="settings-actions">
      <hutch-button kind="secondary" size="sm" data-provider-focus-key="${escapeHtml(provider.id)}">Manage key and sign-in below</hutch-button>
      <a class="settings-hint" href="#/settings/models" data-provider-routing-link>Model routing</a>
    </div>
  </article>`;
}

function accountsBlock(provider, kind) {
  const accounts = Array.isArray(provider.accounts) ? provider.accounts : [];
  if (!accounts.length) return "";
  const rows = accounts
    .map(
      (account) => `<div class="provider-account" data-provider-account="${escapeHtml(account.id)}" data-selected="${account.selected ? "true" : "false"}">
        <div class="settings-kv"><span>Account</span><span class="mono">${escapeHtml(account.id)} ${account.label ? `· ${escapeHtml(account.label)}` : ""}</span></div>
        <div class="settings-kv"><span>Credential</span><span class="mono">${escapeHtml(account.credential_ref || "")} · ${account.key_present ? "present" : "missing"} · ${account.verified ? "verified" : "unverified"}</span></div>
        <div class="settings-actions">
          <hutch-button kind="secondary" size="sm" data-provider-account-select="${escapeHtml(account.id)}" data-provider-id="${escapeHtml(provider.id)}" data-provider-scope="${kind}" ${account.selected ? "disabled" : ""}>Use account</hutch-button>
          <hutch-button kind="danger" size="sm" data-provider-account-remove="${escapeHtml(account.id)}" data-provider-id="${escapeHtml(provider.id)}" data-provider-scope="${kind}">Remove</hutch-button>
        </div>
      </div>`,
    )
    .join("");
  return `<div class="settings-subblock" data-provider-accounts><span class="settings-subtitle">Accounts (${accounts.length})</span>${rows}</div>`;
}

function mediaProviderItem(provider, ui) {
  const state = provider.connection_state || "disconnected";
  const map = CONNECTION_BADGE[state] || ["neutral", state];
  const local = Boolean(provider.local);
  const result = ui.providerResults?.[provider.id];
  const categories = Array.isArray(provider.categories) ? provider.categories : [];
  const fixed = provider.endpoint_policy === "fixed_https";
  return `<article class="settings-provider provider-item" data-provider-item data-kind="media"
      data-categories="${escapeHtml(["media", ...categories].join(" "))}"
      data-capabilities="${escapeHtml([...(provider.supported_capabilities || []), ...(provider.conditional_capabilities || [])].join(" "))}"
      data-name="${escapeHtml(`${provider.id} ${provider.name || ""} ${provider.notes || ""}`.toLowerCase())}">
    <div class="settings-provider-head">
      <div class="settings-provider-title">
        <span class="settings-provider-name">${escapeHtml(provider.name || provider.id)}</span>
        <span class="settings-provider-kind">${escapeHtml(categories.join(" · "))}${local ? " · local endpoint" : " · cloud provider"} · ${escapeHtml(provider.verification || "verification")}</span>
      </div>
      ${badge(map[0], map[1])}
    </div>
    <p class="settings-section-copy">${escapeHtml(provider.notes || "")}</p>
    <div class="settings-kv"><span>Endpoint</span><span class="mono">${escapeHtml(provider.effective_endpoint || provider.api_base || "")}</span></div>
    ${provider.docs_url ? `<div class="settings-kv"><span>Documentation</span><span class="mono">${escapeHtml(provider.docs_url)}</span></div>` : ""}
    ${capabilityChips(provider)}
    ${authRoutes(provider)}
    ${accountsBlock(provider, "media")}
    ${
      provider.requires_key
        ? `<div class="settings-key-form" data-provider-key-form="${escapeHtml(provider.id)}">
            <label class="settings-field"><span class="settings-field-label">API key for ${escapeHtml(provider.name || provider.id)} (stored in the OS keychain by reference)</span>
              <input class="settings-input" type="password" autocomplete="off" spellcheck="false" data-provider-key-input="${escapeHtml(provider.id)}" placeholder="Paste key; it is never shown again"></label>
            <label class="settings-field settings-field-inline"><span class="settings-field-label">Account id</span>
              <input class="settings-input" type="text" spellcheck="false" data-provider-account-input="${escapeHtml(provider.id)}" placeholder="default"></label>
            <label class="settings-field settings-field-inline"><span class="settings-field-label">Label</span>
              <input class="settings-input" type="text" spellcheck="false" data-provider-label-input="${escapeHtml(provider.id)}" placeholder="Work account"></label>
            <div class="settings-actions">
              <hutch-button kind="primary" size="sm" data-provider-key-save="${escapeHtml(provider.id)}" ${ui.busy?.provider === provider.id ? "loading disabled" : ""}>${provider.accounts?.length ? "Add account" : "Connect key"}</hutch-button>
              <hutch-button kind="secondary" size="sm" data-provider-check="${escapeHtml(provider.id)}" ${ui.busy?.provider === provider.id || provider.connected ? "disabled" : ""}>${provider.connected ? "Verified" : "Test connection"}</hutch-button>
            </div>
          </div>`
        : `<div class="settings-key-form">
            ${!fixed ? `<label class="settings-field"><span class="settings-field-label">Local endpoint (loopback HTTP or public HTTPS, validated before saving)</span>
              <input class="settings-input" type="text" spellcheck="false" data-provider-endpoint-input="${escapeHtml(provider.id)}" value="${escapeHtml(provider.configured_endpoint || "")}" placeholder="${escapeHtml(provider.api_base || "")}"></label>
            <div class="settings-actions">
              <hutch-button kind="primary" size="sm" data-provider-endpoint-save="${escapeHtml(provider.id)}" ${ui.busy?.provider === provider.id ? "loading disabled" : ""}>Save endpoint</hutch-button>
              <hutch-button kind="secondary" size="sm" data-provider-check="${escapeHtml(provider.id)}" ${ui.busy?.provider === provider.id ? "loading disabled" : ""}>${provider.connected ? "Re-check server" : "Check server"}</hutch-button>
            </div>` : ""}
          </div>`
    }
    ${
      result
        ? `<p class="settings-status ${result.error ? "error" : ""}" role="${result.error ? "alert" : "status"}" data-provider-result="${escapeHtml(provider.id)}">${escapeHtml(result.error || `Connection check passed (${result.method || "check"})`)}</p>`
        : ""
    }
  </article>`;
}

function mediaSelectionPanel(media) {
  const providers = Array.isArray(media?.providers) ? media.providers : [];
  const selection = media?.selection || {};
  const roles = [
    ["image", "Image", ["image_generation"]],
    ["video", "Video", ["video_text_to_video", "video_image_to_video", "video_extension", "video_editing"]],
    ["speech", "Speech", ["speech_synthesis"]],
    ["transcription", "Transcription", ["transcription", "speech_recognition"]],
    ["music", "Music", ["music_generation"]],
  ];
  const rows = roles
    .map(([role, label, capabilities]) => {
      const options = providers
        .filter((provider) =>
          capabilities.some(
            (capability) =>
              (provider.supported_capabilities || []).includes(capability) ||
              (provider.conditional_capabilities || []).includes(capability),
          ),
        )
        .map((provider) => `<option value="${escapeHtml(provider.id)}" ${selection[role] === provider.id ? "selected" : ""}>${escapeHtml(provider.name || provider.id)}${provider.connected ? "" : " (not connected)"}</option>`)
        .join("");
      return `<label class="settings-field settings-field-inline"><span class="settings-field-label">${label}</span>
        <select class="settings-select" data-provider-selection="${role}"><option value="">Not selected</option>${options}</select></label>`;
    })
    .join("");
  return `<hutch-panel data-provider-media-selection>
    <span slot="header" class="panel-title">Media provider selection</span>
    <p class="settings-section-copy">Each category is chosen independently. A provider must be connected and verified before a generation job is accepted; unverified providers are never shown as connected.</p>
    ${rows}
    <div class="settings-actions"><hutch-button kind="primary" size="sm" data-provider-selection-save ${media ? "" : "disabled"}>Save selection</hutch-button></div>
  </hutch-panel>`;
}

function searchPanel(websearch) {
  const providers = Array.isArray(websearch?.providers) ? websearch.providers : [];
  const config = websearch?.config || {};
  const rows = providers
    .map((provider) => {
      const selected = config.provider === provider.id;
      return `<div class="settings-provider" data-search-provider="${escapeHtml(provider.id)}" data-selected="${selected ? "true" : "false"}">
        <div class="settings-provider-head">
          <div class="settings-provider-title"><span class="settings-provider-name">${escapeHtml(provider.name || provider.id)}</span>
          <span class="settings-provider-kind">${escapeHtml(provider.host || "")} · ${escapeHtml(provider.auth_header || "")}</span></div>
          <div class="settings-actions">${badge(selected ? "success" : "neutral", selected ? "Selected" : "Available")}${badge(provider.key_present ? "success" : "neutral", provider.key_present ? "Key stored" : "No key")}</div>
        </div>
        <p class="settings-section-copy">${escapeHtml(provider.notes || "")}</p>
        <div class="settings-kv"><span>Credential reference</span><span class="mono">${escapeHtml(provider.credential_ref || "")}</span></div>
        <div class="settings-kv"><span>Controls</span><span>freshness ${provider.supports_freshness ? "yes" : "no"} · depth ${provider.supports_depth ? "yes" : "no"} · publication dates ${provider.supports_timestamps ? "yes" : "no"} · max ${provider.max_results_limit}</span></div>
        <div class="settings-key-form">
          <label class="settings-field"><span class="settings-field-label">Search API key (stored by reference)</span>
            <input class="settings-input" type="password" autocomplete="off" spellcheck="false" data-search-key-input="${escapeHtml(provider.id)}" placeholder="Paste key"></label>
          <div class="settings-actions">
            <hutch-button kind="secondary" size="sm" data-search-key-save="${escapeHtml(provider.id)}">Store key</hutch-button>
            <hutch-button kind="danger" size="sm" data-search-key-remove="${escapeHtml(provider.id)}" ${provider.key_present ? "" : "disabled"}>Remove key</hutch-button>
          </div>
        </div>
      </div>`;
    })
    .join("");
  const providerOptions = providers
    .map((provider) => `<option value="${escapeHtml(provider.id)}" ${config.provider === provider.id ? "selected" : ""}>${escapeHtml(provider.name || provider.id)}</option>`)
    .join("");
  return `<hutch-panel data-provider-search-panel>
    <span slot="header" class="panel-title">Search provider</span>
    <p class="settings-section-copy">Search stays a Hutch tool behind the skill gate, approvals, spend limits and provenance. Every provider here is a third party outside Zero Data Retention routing; a query leaves this computer through the selected provider host only.</p>
    ${rows || '<p class="settings-hint">Search providers could not be read from the daemon.</p>'}
    <div class="settings-key-form">
      <label class="settings-field settings-field-inline"><span class="settings-field-label">Provider</span><select class="settings-select" data-search-config="provider">${providerOptions}</select></label>
      <label class="settings-field settings-field-inline"><span class="settings-field-label">Freshness default</span><select class="settings-select" data-search-config="freshness"><option value="">Provider default</option><option value="pd" ${config.freshness === "pd" ? "selected" : ""}>Past day</option><option value="pw" ${config.freshness === "pw" ? "selected" : ""}>Past week</option><option value="pm" ${config.freshness === "pm" ? "selected" : ""}>Past month</option><option value="py" ${config.freshness === "py" ? "selected" : ""}>Past year</option></select></label>
      <label class="settings-field settings-field-inline"><span class="settings-field-label">Depth default</span><select class="settings-select" data-search-config="depth"><option value="">Provider default</option><option value="fast" ${config.depth === "fast" ? "selected" : ""}>Fast</option><option value="balanced" ${config.depth === "balanced" ? "selected" : ""}>Balanced</option><option value="deep" ${config.depth === "deep" ? "selected" : ""}>Deep</option></select></label>
      <div class="settings-actions"><hutch-button kind="primary" size="sm" data-search-config-save>Save search provider</hutch-button></div>
    </div>
  </hutch-panel>`;
}

function runtimesPanel(runtimes) {
  const list = Array.isArray(runtimes?.runtimes) ? runtimes.runtimes : [];
  const selection = runtimes?.selection || {};
  if (!list.length) {
    return `<hutch-panel data-provider-runtimes><span slot="header" class="panel-title">Execution runtimes</span><p class="settings-hint">Runtime definitions could not be read from the daemon.</p></hutch-panel>`;
  }
  const options = list
    .filter((runtime) => runtime.available)
    .map((runtime) => `<option value="${escapeHtml(runtime.id)}" ${selection.default === runtime.id ? "selected" : ""}>${escapeHtml(runtime.display_name || runtime.id)}</option>`)
    .join("");
  const rows = list
    .map(
      (runtime) => `<div class="settings-kv" data-runtime="${escapeHtml(runtime.id)}">
        <span class="mono">${escapeHtml(runtime.id)}</span>
        <span>${escapeHtml(runtime.display_name || "")} · ${runtime.available ? "available" : "architecture only"}${runtime.supports_cancellation ? " · cancels" : ""}</span>
      </div>`,
    )
    .join("");
  return `<hutch-panel data-provider-runtimes>
    <span slot="header" class="panel-title">Execution runtimes</span>
    <p class="settings-section-copy">A runtime executes a turn and stays independent from the provider account and model selection. Unavailable runtimes are never offered as selectable.</p>
    <div class="settings-key-form">
      <label class="settings-field settings-field-inline"><span class="settings-field-label">Default runtime</span><select class="settings-select" data-provider-runtime-select>${options}</select></label>
      <div class="settings-actions"><hutch-button kind="primary" size="sm" data-provider-runtime-save>Save default runtime</hutch-button><a class="settings-hint" href="#/settings/models">Per-assistant model and runtime</a></div>
    </div>
    <div class="settings-kv-list">${rows}</div>
  </hutch-panel>`;
}

function generationJobsPanel(jobs) {
  const list = Array.isArray(jobs?.jobs) ? jobs.jobs : [];
  if (!jobs) return "";
  const rows = list
    .slice(0, 8)
    .map((job) => {
      const state = String(job.state || "unknown");
      const tone = state === "completed" ? "success" : state === "failed" ? "danger" : state === "cancelled" ? "neutral" : "warning";
      const error = job.error?.message
        ? ` · ${job.error.code ? `${job.error.code}: ` : ""}${job.error.message}`
        : "";
      const artifact = job.output?.artifact;
      return `<div class="settings-kv" data-generation-job="${escapeHtml(job.job_id || "")}" data-generation-state="${escapeHtml(state)}">
        <span class="mono">${escapeHtml(job.provider || "")} · ${escapeHtml(job.operation || "")}</span>
        <span>${badge(tone, state)}${job.progress !== null && job.progress !== undefined ? ` ${Math.round(job.progress)}%` : ""}${escapeHtml(error)}${artifact ? ` · ${escapeHtml(artifact.mime || "")} ${escapeHtml(String(artifact.bytes || ""))} bytes` : ""}</span>
      </div>`;
    })
    .join("");
  return `<hutch-panel data-provider-generation-jobs>
    <span slot="header" class="panel-title">Recent media jobs</span>
    <p class="settings-section-copy">Generation jobs are driven by the daemon's media service; failed or cancelled jobs never expose a partial artifact as completed.</p>
    <div class="settings-kv-list">${rows || '<p class="settings-hint">No media generation jobs yet.</p>'}</div>
    ${jobs.running !== undefined ? `<p class="settings-hint">Running ${Number(jobs.running || 0)} · in flight ${Number(jobs.in_flight || 0)}</p>` : ""}
  </hutch-panel>`;
}

function sectionMatches(predicate, provider) {
  if (!predicate) return true;
  return predicate(provider);
}

export function renderProviderExperience(overview, ui = {}) {
  const filters = ui.providerFilters || { category: "all", capability: "", search: "" };
  const errors = overview?.errors || {};
  const model = overview?.model_providers;
  const media = overview?.media_providers;
  const websearch = overview?.websearch;
  const runtimes = overview?.runtimes;
  const models = Array.isArray(model?.providers) ? model.providers : [];
  const mediaProviders = Array.isArray(media?.providers) ? media.providers : [];
  const categoryButtons = CATEGORY_FILTERS.map(
    ([id, label]) =>
      `<button type="button" class="segment" data-provider-category="${id}" aria-pressed="${filters.category === id}">${escapeHtml(label)}</button>`,
  ).join("");
  const capabilityOptions = CAPABILITY_FILTERS.map(
    ([id, label]) => `<option value="${id}" ${filters.capability === id ? "selected" : ""}>${escapeHtml(label)}</option>`,
  ).join("");
  return `<hutch-panel data-provider-experience>
    <span slot="header" class="panel-title">Provider directory</span>
    <p class="settings-section-copy">Live state from the Hutch daemon: connected accounts, capability matrices, runtimes and media/search selection. Nothing here is cached or synthesized in the app.</p>
    <div class="provider-filter-bar" data-provider-filter-bar>
      <label class="settings-field"><span class="settings-field-label">Search providers</span>
        <input class="settings-input" type="search" data-provider-search value="${escapeHtml(filters.search || "")}" placeholder="Search by name, id, category or note"></label>
      <div class="segmented" role="group" aria-label="Provider categories">${categoryButtons}</div>
      <label class="settings-field settings-field-inline"><span class="settings-field-label">Capability</span>
        <select class="settings-select" data-provider-capability>${capabilityOptions}</select></label>
    </div>
    ${errorNotice(errors.model_providers, "model_providers")}
    ${errorNotice(errors.media_providers, "media_providers")}
    ${errorNotice(errors.websearch, "websearch")}
    ${errorNotice(errors.runtimes, "runtimes")}
    ${errorNotice(errors.generation_jobs, "generation_jobs")}
    <div class="settings-provider-list" data-provider-results>
      ${models.map((provider) => modelProviderItem(provider)).join("")}
      ${mediaProviders.map((provider) => mediaProviderItem(provider, ui)).join("")}
      ${websearch?.providers?.map((provider) => `<article class="settings-provider provider-item" data-provider-item data-kind="search" data-categories="search" data-capabilities="web_search" data-name="${escapeHtml(`${provider.id} ${provider.name || ""} ${provider.notes || ""}`.toLowerCase())}">
        <div class="settings-provider-head"><div class="settings-provider-title"><span class="settings-provider-name">${escapeHtml(provider.name || provider.id)}</span><span class="settings-provider-kind">search · ${escapeHtml(provider.host || "")}</span></div>${badge(websearch.config?.provider === provider.id ? "success" : "neutral", websearch.config?.provider === provider.id ? "Selected search provider" : provider.key_present ? "Key stored" : "No key")}</div>
        <p class="settings-section-copy">${escapeHtml(provider.notes || "")}</p>
        <div class="settings-kv"><span>Credential reference</span><span class="mono">${escapeHtml(provider.credential_ref || "")}</span></div>
      </article>`).join("")}
      ${!models.length && !mediaProviders.length && !(websearch?.providers || []).length && !errors.model_providers && !errors.media_providers ? '<p class="settings-hint" data-provider-empty>No providers match the current filters.</p>' : ""}
    </div>
    <p class="settings-hint" data-provider-filter-empty hidden>No provider rows match this search and capability.</p>
  </hutch-panel>
  ${mediaSelectionPanel(media)}
  ${searchPanel(websearch)}
  ${runtimesPanel(runtimes)}
  ${generationJobsPanel(overview?.generation_jobs)}`;
}

export function providerMatchesFilters(item, filters) {
  if (!item) return false;
  const category = filters.category || "all";
  const categories = String(item.dataset.categories || "").split(/\s+/);
  if (category !== "all" && !categories.includes(category)) return false;
  const capability = filters.capability || "";
  if (capability) {
    const caps = String(item.dataset.capabilities || "").split(/\s+/);
    if (!caps.includes(capability)) return false;
  }
  const search = String(filters.search || "").trim().toLowerCase();
  if (search && !String(item.dataset.name || "").includes(search)) return false;
  return true;
}

export function applyProviderFilters(root, filters) {
  if (!root) return;
  const items = Array.from(root.querySelectorAll("[data-provider-item]"));
  let visible = 0;
  items.forEach((item) => {
    const show = providerMatchesFilters(item, filters);
    item.hidden = !show;
    if (show) visible += 1;
  });
  const empty = root.querySelector("[data-provider-filter-empty]");
  if (empty) empty.hidden = visible > 0 || items.length === 0;
  return visible;
}
