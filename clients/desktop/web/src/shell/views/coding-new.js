import { escapeHtml, icon } from "../util.js";
import { shortPath } from "../coding-format.js";
import { card, emptyState, engineStatus, pageHead, policyNotes, trustLabel, workspaceMeta } from "./coding-html.js";

function optionList(items, selected) {
  return items.map((item) => {
    const value = typeof item === "string" ? item : item.value;
    const label = typeof item === "string" ? item : (item.name || item.value);
    return `<option value="${escapeHtml(value)}"${value === selected ? " selected" : ""}>${escapeHtml(label)}</option>`;
  }).join("");
}

function selectField(name, label, options, selected, note = "") {
  return `<label class="code-field"><span>${escapeHtml(label)}</span>
    <select data-coding-select="${escapeHtml(name)}">${optionList(options, selected)}</select>
    ${note ? `<small>${escapeHtml(note)}</small>` : ""}
  </label>`;
}

function engineChooser(engines, selected) {
  return engines.map((engine) => {
    const active = engine.id === selected;
    const meta = engine.id === "opencode"
      ? "Native ACP · session load, resume, fork · plan mode · native model catalog"
      : "Native ACP · modes · General, Explore and Plan agents · native sessions";
    return `<button type="button" class="code-engine-choice${active ? " is-selected" : ""}" data-coding-engine="${escapeHtml(engine.id)}" ${engine.installed ? "" : "disabled"} aria-pressed="${active}">
      <span class="code-engine-icon" aria-hidden="true">${icon("terminal", "sm")}</span>
      <span class="code-row-main"><strong>${escapeHtml(engine.display_name)}</strong><span class="mono code-dim">${escapeHtml(engine.version || "not installed")} · ACP protocol 1</span><span class="code-row-meta">${escapeHtml(meta)}</span></span>
      ${engineStatus(engine)}
    </button>`;
  }).join("");
}

function modeOptions(engine, options) {
  const native = (options.modes || []).map((mode) => (typeof mode === "string" ? mode : mode.id)).filter(Boolean);
  if (!native.length) return ["build"];
  const supported = new Set();
  for (const id of native) {
    if (engine?.id === "command_code" && id === "default") supported.add("build");
    if (id === "build" || id === "plan") supported.add(id);
  }
  return ["build", "plan"].filter((id) => supported.has(id));
}

function selectedWorkspace(data) {
  const workspace = data.workspace || data.workspaces?.[0];
  if (!workspace) return emptyState("No workspace yet", "Add a folder to start a coding session.", `<button class="row-action" type="button" data-action="coding-choose-folder">Add a folder</button>`);
  return `<div class="code-selected-workspace">
    <span class="code-folder" aria-hidden="true">${icon("folder", "sm")}</span>
    <div class="code-row-main"><strong>${escapeHtml(workspace.name)}</strong><span class="mono code-dim">${escapeHtml(workspace.path)}</span><span class="code-row-meta">${escapeHtml(workspaceMeta(workspace))}</span></div>
    <div class="code-row-side">${trustLabel(workspace)}<button class="row-action" type="button" data-action="coding-toggle-trust" data-workspace-id="${escapeHtml(workspace.id)}" data-trusted="${workspace.trusted ? "true" : "false"}">${workspace.trusted ? "Untrust" : "Trust workspace"}</button></div>
  </div>`;
}

export function renderNewSession(data) {
  if (data.error) {
    return `${pageHead("Start a coding session", "Choose where it runs, which engine drives it and how much reasoning it uses. Engine, provider and model stay separate choices.")}<div class="code-state-code" data-tone="error" role="alert"><strong>Cannot prepare the session</strong><p>${escapeHtml(data.error)}</p></div>`;
  }
  const engine = data.selectedEngine;
  const workspace = data.workspace;
  const options = data.sessionOptions || {};
  const modelOption = (options.config_options || []).find((item) => item.id === "model");
  const effortOption = (options.config_options || []).find((item) => item.id === "effort");
  const models = modelOption?.options || [];
  const efforts = effortOption?.options || [];
  const modes = modeOptions(engine, options);
  const selectedMode = modes.includes(data.mode) ? data.mode : modes[0] || "build";
  const authModes = (engine?.auth_modes || []).filter((mode) => mode.available);
  const authOptions = authModes.map((mode) => mode.id).filter(Boolean);
  const sources = engine?.id === "opencode" ? ["hutch_router", "engine_native"] : ["engine_native"];
  const warnings = [];
  if (data.probeError) warnings.push(`Engine handshake: ${data.probeError}`);
  if (data.authMode === "external") warnings.push("External login reuses the engine's own account folder; Hutch shows a warning before opting in.");
  if (!workspace?.trusted) warnings.push("Project config, hooks and MCP do not load until you trust this folder.");
  const modelNote = data.modelSource === "engine_native"
    ? "Uses the engine's own account and model catalog; cost is engine-reported."
    : "Routes through the Hutch provider proxy; cost is Hutch-computed.";
  const disabled = !workspace || !engine?.installed || !engine?.authenticated;
  return `${pageHead("Start a coding session", "Choose where it runs, which engine drives it and how much reasoning it uses. Engine, provider and model stay separate choices.", `<a class="row-action" href="#/code">Cancel</a><button class="row-action primary" type="button" data-action="coding-start-session" ${disabled ? "disabled" : ""}>Start session</button>`)}
    <div class="code-layout">
      <div class="code-main-col">
        ${card("Workspace & branch", `${selectedWorkspace(data)}<label class="code-field"><span>New worktree branch (optional)</span><input data-coding-field="worktree" placeholder="code/fix-thing" autocomplete="off"><small>git worktree add creates an isolated branch without touching your checkout.</small></label><p class="code-dim">${workspace ? escapeHtml(workspaceMeta(workspace)) : ""}</p>`, "Required")}
        ${card("Engine", `${engineChooser(data.engines || [], engine?.id) || emptyState("No engine available", "Install OpenCode or Command Code to continue.")}<p class="code-dim">The engine runs its own agent loop. Hutch owns policy, approvals, transcripts and Git worktrees; switching engine never changes the provider key.</p><label class="code-field"><span>Authentication</span><select data-coding-select="auth">${optionList(authOptions.map((item) => item.replace(/ \\(unavailable\\)$/, "")), data.authMode)}</select></label>`, "Separate from the model")}
        ${card("Project trust", `<p class="code-dim">Repository config is off until you trust this folder. OpenCode and Command Code agents, hooks, MCP and project settings do not load while untrusted.</p><div class="code-toggle-row"><span>${workspace?.trusted ? "Trusted for coding sessions" : "Untrusted default"}</span><button class="row-action" type="button" data-action="coding-toggle-trust" data-workspace-id="${escapeHtml(workspace?.id || "")}" data-trusted="${workspace?.trusted ? "true" : "false"}" ${workspace ? "" : "disabled"}>${workspace?.trusted ? "Untrust" : "Review trust"}</button></div>`, workspace?.trusted ? "Trusted" : "Untrusted default")}
      </div>
      <aside class="code-rail">
        ${card("Model, mode and effort", `
          ${selectField("source", "Model source", sources, data.modelSource, modelNote)}
          ${selectField("model", "Model", models.length ? models : ["engine default"], data.model || modelOption?.current_value || "", models.length ? "" : "The engine picks its current default model.")}
          ${selectField("mode", "Mode", modes, selectedMode, selectedMode === "plan" ? "Plan reads only; it never edits or runs commands." : "Build may edit files and run shell commands after approval.")}
          ${selectField("effort", "Reasoning effort", efforts.length ? efforts : ["default"], data.effort || effortOption?.current_value || "default")}
          <p class="code-dim">${escapeHtml(engine?.display_name || "Engine")} ${escapeHtml(engine?.version || "")} · capabilities negotiated at connect.</p>
        `, "Defaults")}
        ${card("Permissions for this session", `${policyNotes()}${warnings.map((text) => `<p class="code-warn">${escapeHtml(text)}</p>`).join("")}<p class="code-dim">${escapeHtml(shortPath(workspace?.path || ""))}</p>`, "Asks first")}
        ${disabled ? `<div class="code-warn" role="status">${!engine?.installed ? "No coding engine is available. Install OpenCode or Command Code and re-probe." : !engine?.authenticated ? "The selected engine needs authentication. Add a plan key or choose external login." : "No workspace selected."}</div>` : ""}
      </aside>
    </div>
    <p class="code-footnote">Defaults are saved to this computer. Starting a session creates the worktree first, then opens the conversation. Nothing runs until you send a prompt.</p>`;
}
