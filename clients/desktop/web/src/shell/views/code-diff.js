import { escapeHtml } from "../util.js";

function diffLinesHtml(diffText) {
  const lines = String(diffText || "").split("\n");
  return lines
    .map((line, index) => {
      const cls = line.startsWith("+") && !line.startsWith("+++")
        ? "diff-line add"
        : line.startsWith("-") && !line.startsWith("---")
          ? "diff-line del"
          : "diff-line";
      return `<div class="${cls}"><span class="diff-num">${index + 1}</span><span>${escapeHtml(line)}</span></div>`;
    })
    .join("");
}

export function renderCodeDiffCard(artifact) {
  if (!artifact) return "";
  const runId = artifact.run_id || "";
  const files = Array.isArray(artifact.files) ? artifact.files : [];
  const label = files[0]?.path || artifact.path || "Workspace diff";
  const added = artifact.added_lines ?? 0;
  const removed = artifact.removed_lines ?? 0;
  const status = artifact.state || "pending";
  const body = artifact.unified_diff || artifact.diff || files.map((f) => f.diff || "").join("\n");
  return `<section class="code-diff-card" data-code-diff="${escapeHtml(runId)}">
    <header class="code-diff-head">
      <span class="mono">${escapeHtml(label)}</span>
      <span class="code-diff-counts"><span class="add-count">+${added}</span> <span class="del-count">-${removed}</span></span>
      <button class="row-action" type="button" data-copy-diff="${escapeHtml(runId)}">Copy</button>
    </header>
    <pre class="code-diff-body">${diffLinesHtml(body)}</pre>
    <footer class="code-diff-foot">
      <span class="muted">Status: ${escapeHtml(status)}</span>
      ${
        status === "pending"
          ? `<div class="code-diff-actions">
              <button class="row-action" type="button" data-diff-action="discard" data-run-id="${escapeHtml(runId)}">Discard</button>
              <hutch-button kind="primary" size="sm" data-diff-action="apply" data-run-id="${escapeHtml(runId)}">Apply changes</hutch-button>
            </div>`
          : ""
      }
    </footer>
  </section>`;
}
