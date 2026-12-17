import { escapeHtml as esc } from "../util.js";
import { sectionTitle } from "../layout.js";

export function renderMemory(item, feedback = "") {
  if (!item) {
    return `<div class="memory-view">
      <h1 class="screen-heading">Memory</h1>
      <hutch-panel><p class="empty">Memory file not found.</p></hutch-panel>
    </div>`;
  }
  const title = item.title || "Memory";
  const subtitle = item.subtitle || "Markdown memory file";
  const content = item.content ?? (Array.isArray(item.lines) ? item.lines.join("\n") : "");
  const count = item.line_count ?? (content ? content.split(/\r?\n/).length : 0);
  const edited = item.edited || (item.exists ? "Saved" : "Not created yet");
  const statusLine = feedback
    ? `<span class="settings-status">${esc(feedback)}</span>`
    : `<span class="settings-hint">${esc(item.path || "")} · ${count} lines · ${esc(edited)}</span>`;

  return `<div class="memory-view" data-memory-id="${esc(item.id || "about-you")}">
    <div class="assistant-list-head">
      <div>
        <h1 class="screen-heading">${esc(title)}</h1>
        <p class="settings-section-copy">${esc(subtitle)}</p>
      </div>
      <div class="modal-foot-actions">
        <hutch-button size="sm" variant="secondary" data-memory-open="${esc(item.id || "about-you")}">Open file</hutch-button>
        <hutch-button size="sm" variant="primary" data-memory-save="${esc(item.id || "about-you")}">Save</hutch-button>
      </div>
    </div>
    ${sectionTitle("Notes (Markdown)")}
    <hutch-panel>
      <div class="memory-editor-wrap">
        <pre class="memory-lines" data-memory-lines>${esc(content || "Nothing saved here yet.")}</pre>
        <textarea class="memory-textarea" rows="16" data-memory-input placeholder="Add durable preferences, context, or facts in Markdown...">${esc(content)}</textarea>
        <div class="memory-editor-foot">${statusLine}</div>
      </div>
    </hutch-panel>
  </div>`;
}
