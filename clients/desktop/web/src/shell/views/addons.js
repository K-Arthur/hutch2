import { escapeHtml as esc } from "../util.js";
import { sectionTitle } from "../layout.js";

function gatePassed(skill) {
  if (skill?.gate && typeof skill.gate.passed === "boolean") return skill.gate.passed;
  if (typeof skill?.gate_passed === "boolean") return skill.gate_passed;
  return skill?.requires_gate === false;
}

function skillCard(skill) {
  const ready = gatePassed(skill);
  const enabled = skill.enabled !== false;
  const toggleLabel = enabled ? "Disable" : "Enable";
  return `<div class="addon-card" data-skill-id="${esc(skill.id)}" data-skill-gated="${ready ? "false" : "true"}" data-skill-enabled="${enabled ? "true" : "false"}">
    <div class="addon-card-main">
      <div class="addon-card-head">
        <strong>${esc(skill.name || skill.id)}</strong>
        <hutch-badge tone="${!enabled ? "neutral" : ready ? "success" : "warning"}">${!enabled ? "Disabled" : ready ? "Ready" : "Needs review"}</hutch-badge>
      </div>
      <p class="addon-card-desc">${esc(skill.description || "Installed workspace skill.")}</p>
      <div class="addon-card-meta">${esc(skill.source || "Local skill")} · ${esc(skill.path || "")}</div>
    </div>
    <div class="addon-card-actions">
      <hutch-button size="sm" variant="${ready ? "secondary" : "primary"}" data-inspect-skill="${esc(skill.id)}">
        ${ready ? "Inspect SKILL.md" : "Review & allow"}
      </hutch-button>
      <hutch-button size="sm" variant="ghost" data-toggle-skill="${esc(skill.id)}" data-skill-enabled="${enabled ? "true" : "false"}">
        ${toggleLabel}
      </hutch-button>
    </div>
  </div>`;
}

function mcpServerCard(server) {
  const tools = Array.isArray(server.tools) ? server.tools.length : 0;
  return `<div class="addon-card">
    <div class="addon-card-main">
      <div class="addon-card-head">
        <strong>${esc(server.name || server.id)}</strong>
        <hutch-badge tone="neutral">${tools} tool${tools === 1 ? "" : "s"}</hutch-badge>
      </div>
      <p class="addon-card-desc">${esc(server.description || "Connected MCP tool server.")}</p>
    </div>
  </div>`;
}

function specialistRows() {
  return `<p class="empty">No first-party specialists are available in this build. Skills and specialist tool servers above are read from this computer.</p>`;
}

function skillFiles(skill) {
  const files = Array.isArray(skill.contents) ? skill.contents : [];
  if (!files.length) return "";
  return `<div class="skill-files">
    <h3>Folder contents (${files.length})</h3>
    ${files
      .map(
        (file) => `<details class="skill-file">
          <summary><span class="mono">${esc(file.path)}</span><span class="settings-hint">${esc(
            file.encoding || "utf-8",
          )} · ${esc(String(file.size ?? ""))} bytes</span></summary>
          <pre class="skill-md-pre">${esc(file.content || "")}</pre>
        </details>`,
      )
      .join("")}
  </div>`;
}

function renderInspectModal(skill) {
  if (!skill) return "";
  const ready = gatePassed(skill);
  const body = skill.instructions || skill.content || "No SKILL.md body loaded.";
  return `<div class="modal-backdrop" data-skill-modal>
    <div class="modal-card modal-card--wide" role="dialog" aria-modal="true" aria-label="${esc(skill.name || skill.id)}">
      <div class="modal-head">
        <div>
          <h2 class="modal-title">${esc(skill.name || skill.id)}</h2>
          <p class="settings-hint">${esc(skill.path || "SKILL.md")}</p>
        </div>
        <button type="button" class="modal-close" data-close-skill-modal aria-label="Close">×</button>
      </div>
      <div class="modal-body">
        ${!ready ? `<div class="skill-gate-banner">
          <strong>First-use review required</strong>
          <p>Review these instructions before allowing assistants to invoke this skill. Passing the gate applies to this digest; a changed file asks again.</p>
        </div>` : ""}
        <pre class="skill-md-pre">${esc(body)}</pre>
        ${skillFiles(skill)}
      </div>
      <div class="modal-foot modal-foot--split">
        <span class="settings-hint">Digest: ${esc((skill.digest || "").slice(0, 16) || "none")}</span>
        <div class="modal-foot-actions">
          <hutch-button size="sm" variant="ghost" data-close-skill-modal>Close</hutch-button>
          ${!ready ? `<hutch-button size="sm" variant="primary" data-approve-skill="${esc(skill.id)}" data-skill-digest="${esc(skill.digest || "")}">Allow this skill</hutch-button>` : ""}
        </div>
      </div>
    </div>
  </div>`;
}

export function renderAddons(catalog, selectedSkill = null, loadError = "") {
  const skills = Array.isArray(catalog?.skills) ? catalog.skills : [];
  const mcps = Array.isArray(catalog?.mcp_servers) ? catalog.mcp_servers : [];
  const installed = skills.length + mcps.length;

  const failed = Boolean(loadError);
  const skillsBody = failed
    ? `<p class="form-error" role="alert" data-load-error="addons">Can't load add-ons. ${esc(loadError)}</p>`
    : skills.length
    ? `<div class="addon-grid">${skills.map(skillCard).join("")}</div>`
    : `<p class="empty">No skills installed yet. Add a skill folder under <code>${esc(catalog?.skills_dir || "skills")}</code>; it will ask for review before it can run.</p>`;
  const mcpBody = failed
    ? '<p class="empty">Unavailable until the add-on list loads.</p>'
    : mcps.length
    ? `<div class="addon-grid">${mcps.map(mcpServerCard).join("")}</div>`
    : '<p class="empty">No specialist tool servers are configured yet.</p>';
  const badge = failed
    ? '<hutch-badge tone="warning">Unavailable</hutch-badge>'
    : `<hutch-badge tone="neutral">${installed ? `${installed} installed` : "Nothing added yet"}</hutch-badge>`;

  return `<div class="addons-view">
    <div class="addons-head">
      <div>
        <a class="addons-back" href="#/assistants">← Back to Assistants</a>
        <div class="addons-title-row">
          <h1 class="screen-heading">Add-ons</h1>
          ${badge}
          <hutch-button size="sm" variant="ghost" data-reload-skills>Reload skills</hutch-button>
        </div>
        <p class="settings-section-copy">Skills and tool servers you have added to this computer. Nothing is on by default, and each add-on shows its permissions before use.</p>
      </div>
    </div>
    <div class="addons-layout">
      <div class="addons-main">
        ${sectionTitle(failed ? "Installed skills" : `Installed skills (${skills.length})`)}
        <hutch-panel>${skillsBody}</hutch-panel>
        ${sectionTitle(failed ? "Specialist servers" : `Specialist servers (${mcps.length})`)}
        <hutch-panel>${mcpBody}</hutch-panel>
        ${sectionTitle("Specialists")}
        <hutch-panel><div class="addon-list" data-specialists-empty>${specialistRows()}</div></hutch-panel>
      </div>
      <aside class="addons-rail">
        ${sectionTitle("Install your own")}
        <hutch-panel>
          <p class="settings-hint">Installing from a link or zip is not enabled in this build. The curated shelf lands with pinned commits and a full permission review first.</p>
          <button class="row-action" type="button" disabled>Paste a link</button>
        </hutch-panel>
        ${sectionTitle("Packs from Hutch")}
        <hutch-panel>
          <p class="settings-hint">No first-party packs are installed on this computer. The first pack ships with a later release.</p>
        </hutch-panel>
      </aside>
    </div>
    ${renderInspectModal(selectedSkill)}
  </div>`;
}
