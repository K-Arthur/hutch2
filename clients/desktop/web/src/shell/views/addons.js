import { escapeHtml as esc } from "../util.js";
import { sectionTitle } from "../layout.js";

function skillCard(skill) {
  const gated = skill.requires_gate && !skill.gate_passed;
  const tone = gated ? "warning" : "success";
  const label = gated ? "Needs review" : "Ready";
  return `<div class="addon-card" data-skill-id="${esc(skill.id)}">
    <div class="addon-card-main">
      <div class="addon-card-head">
        <strong>${esc(skill.name || skill.id)}</strong>
        <hutch-badge tone="${tone}">${label}</hutch-badge>
      </div>
      <p class="addon-card-desc">${esc(skill.description || "Installed workspace skill.")}</p>
      <div class="addon-card-meta">${esc(skill.source || "Local skill")} · ${esc(skill.path || "")}</div>
    </div>
    <div class="addon-card-actions">
      <hutch-button size="sm" variant="${gated ? "primary" : "secondary"}" data-inspect-skill="${esc(skill.id)}">
        ${gated ? "Review & allow" : "Inspect SKILL.md"}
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

function renderInspectModal(skill) {
  if (!skill) return "";
  const gated = skill.requires_gate && !skill.gate_passed;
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
        ${gated ? `<div class="skill-gate-banner">
          <strong>First-use review required</strong>
          <p>Review these instructions before allowing assistants to invoke this skill.</p>
        </div>` : ""}
        <pre class="skill-md-pre">${esc(skill.content || "No SKILL.md body loaded.")}</pre>
      </div>
      <div class="modal-foot modal-foot--split">
        <span class="settings-hint">Digest: ${esc((skill.digest || "").slice(0, 12) || "none")}</span>
        <div class="modal-foot-actions">
          <hutch-button size="sm" variant="ghost" data-close-skill-modal>Close</hutch-button>
          ${gated ? `<hutch-button size="sm" variant="primary" data-approve-skill="${esc(skill.id)}" data-skill-digest="${esc(skill.digest || "")}">Allow skill</hutch-button>` : ""}
        </div>
      </div>
    </div>
  </div>`;
}

export function renderAddons(catalog, selectedSkill = null) {
  const skills = Array.isArray(catalog?.skills) ? catalog.skills : [];
  const mcps = Array.isArray(catalog?.mcp_servers) ? catalog.mcp_servers : [];

  const skillsBody = skills.length
    ? `<div class="addon-grid">${skills.map(skillCard).join("")}</div>`
    : '<p class="empty">No installed skills found in your workspace or Hutch skills directory.</p>';
  const mcpBody = mcps.length
    ? `<div class="addon-grid">${mcps.map(mcpServerCard).join("")}</div>`
    : '<p class="empty">No MCP servers configured yet. Add servers in your MCP directory to expose specialized tools.</p>';

  return `<div class="addons-view">
    <div class="addons-head">
      <div>
        <a class="addons-back" href="#/assistants">← Back to Assistants</a>
        <h1 class="screen-heading">Add-ons & Skills</h1>
        <p class="settings-section-copy">Review installed skills and connected specialist tool servers.</p>
      </div>
    </div>
    ${sectionTitle(`Skills (${skills.length})`)}
    <hutch-panel>${skillsBody}</hutch-panel>
    ${sectionTitle(`Specialist servers (${mcps.length})`)}
    <hutch-panel>${mcpBody}</hutch-panel>
    ${renderInspectModal(selectedSkill)}
  </div>`;
}
