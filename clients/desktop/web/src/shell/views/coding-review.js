import { escapeHtml, icon } from "../util.js";
import { fileName, shortPath } from "../coding-format.js";
import { card, codeStatus, emptyState } from "./coding-html.js";

function diffLines(lines) {
  return lines.map((line) => {
    const sign = line.kind === "add" ? "+" : line.kind === "remove" ? "−" : line.kind === "hunk" ? "…" : " ";
    return `<div class="code-diff-line" data-kind="${escapeHtml(line.kind)}"><span class="code-diff-num">${escapeHtml(line.oldNo ?? "")}</span><span class="code-diff-num">${escapeHtml(line.newNo ?? "")}</span><span class="code-diff-sign" aria-hidden="true">${sign}</span><code>${escapeHtml(line.text)}</code></div>`;
  }).join("");
}

function fileDiffHeader(file) {
  return `<div class="code-file-diff-head"><span class="mono">${escapeHtml(file.path)}</span><span class="code-dim">${escapeHtml(file.word)} +${file.added} −${file.removed}</span></div>`;
}

export function renderChangesTab(data) {
  if (data.changesError) {
    return `<div class="code-state-code" data-tone="error" role="alert"><strong>Cannot read Git changes</strong><p>${escapeHtml(data.changesError)}</p></div>`;
  }
  const changes = data.changes;
  if (!changes?.isRepo) {
    return emptyState("This workspace has no Git repository", "Hutch uses Git diff and status for change review; create a repository or pick a Git folder to review changes.");
  }
  const files = changes.files || [];
  if (!files.length) {
    return emptyState("No changes yet", "The working tree matches HEAD. Edits made by the engine appear here from real Git status and diff output.");
  }
  const selected = files.find((file) => file.path === data.selectedFile) || files[0];
  const conflict = changes.outsideEdits || selected.outsideChange
    ? `<div class="code-conflict" role="alert"><span class="code-policy-dot warn" aria-hidden="true"></span><div><strong>Conflict guard</strong><p>${escapeHtml(selected.outsideChange ? `${selected.path} changed on disk outside this session.` : "A changed file moved on disk outside this session.")} Hutch will not overwrite it; review the outside change first.</p></div></div>`
    : "";
  const list = files.map((file) => `<a class="code-file-row${file.path === selected.path ? " is-selected" : ""}" href="#/code/sessions/${encodeURIComponent(data.session.session_id)}?tab=changes&file=${encodeURIComponent(file.path)}"><span class="code-change-mark" data-change="${escapeHtml(file.change)}" aria-hidden="true">${escapeHtml(file.glyph)}</span><span class="mono code-file-path">${escapeHtml(file.path)}</span><span class="code-file-stats"><span class="code-add">+${file.added}</span> <span class="code-del">−${file.removed}</span></span></a>`).join("");
  return `<div class="code-changes-grid">
    <aside class="code-changes-list" aria-label="Changed files">
      <header><strong>Changed files</strong><span class="code-dim">${files.length} files · +${files.reduce((n, file) => n + file.added, 0)} −${files.reduce((n, file) => n + file.removed, 0)}</span></header>
      ${list}
      ${conflict}
    </aside>
    <div class="code-diff-view" aria-label="Diff for ${escapeHtml(selected.path)}">
      <header class="code-diff-head"><span>${icon("file", "xs")} ${escapeHtml(fileName(selected.path))}</span><span class="code-dim mono">${escapeHtml(selected.word)} · +${selected.added} −${selected.removed}</span></header>
      <div class="code-diff-lines" role="region" aria-label="Unified diff">${diffLines(selected.lines)}${!selected.lines.length ? `<p class="code-dim">No textual diff could be shown for this file.</p>` : ""}</div>
      <footer class="code-diff-foot"><span class="code-dim">Working tree ${escapeHtml(changes.branch || "HEAD")}. Nothing is committed or pushed.</span><a class="row-action primary" href="#/code/sessions/${encodeURIComponent(data.session.session_id)}?tab=review">Review all ${files.length}</a></footer>
    </div>
  </div>`;
}

export function renderChecksTab(data) {
  const checks = data.checks || {};
  const summary = checks.summary || { results: [], passed: 0, failed: 0 };
  const config = checks.config || { lint: [], test: [] };
  const hasConfig = Boolean(checks.configAvailable);
  const running = Boolean(data.checksRunActive);
  const rows = summary.results.map((item, index) => {
    const command = Array.isArray(item.command) ? item.command.join(" ") : "";
    const selected = Number(data.selectedCheck ?? 0) === index;
    return `<a class="code-check-row${selected ? " is-selected" : ""}" href="#/code/sessions/${encodeURIComponent(data.session.session_id)}?tab=checks&check=${index}" data-state="${item.passed ? "done" : "failed"}">
      ${codeStatus(item.passed ? "done" : "failed", item.passed ? "Passed" : "Failed")}
      <span class="code-row-main"><strong>${escapeHtml(item.kind || "check")}</strong><span class="mono code-row-meta">${escapeHtml(command || "no command recorded")}</span></span>
      <span class="code-dim mono">${item.exit_code == null ? "no exit" : `exit ${item.exit_code}`}</span>
    </a>`;
  }).join("");
  const selectedResult = summary.results[Number(data.selectedCheck ?? 0)] || null;
  const configBlock = hasConfig
    ? `<details class="code-config-details"><summary>.hutch/checks.json</summary><pre class="code-terminal">${escapeHtml(JSON.stringify(config, null, 2))}</pre></details>`
    : `<p class="code-dim">No .hutch/checks.json in this workspace.</p>`;
  return `<div class="code-checks-grid">
    <div class="code-checks-main">
      <header class="code-panel-head"><strong>Checks</strong><span class="code-dim">${summary.results.length} result(s) · ${summary.passed} passed, ${summary.failed} failed</span></header>
      ${running ? `<div class="code-check-row" data-state="running">${codeStatus("working", "Running")}<span class="code-row-main"><strong>Project checks</strong><span class="code-row-meta">Approval requests appear in Conversation and Approvals.</span></span></div>` : ""}
      ${rows || emptyState("No checks run yet", hasConfig ? "Run the repository checks configured in .hutch/checks.json. Each command is policy-gated." : "Add .hutch/checks.json to configure lint and test commands.", "")}
      ${selectedResult ? `<div class="code-check-output"><header><span class="mono">${escapeHtml((selectedResult.command || []).join(" "))}</span><span class="code-dim">${codeStatus(selectedResult.passed ? "done" : "failed", selectedResult.passed ? "Passed" : "Failed")}</span></header><pre class="code-terminal">${escapeHtml(selectedResult.output_tail || "No output recorded.")}</pre></div>` : ""}
      ${configBlock}
    </div>
    <aside class="code-checks-side">
      ${card("Check gate", `<p class="code-dim">Hutch runs the repository's configured lint and test commands with argv confinement and PolicyGate approval. A failing check stops and asks you.</p><button class="row-action primary" type="button" data-action="coding-run-checks" ${!hasConfig || running || !data.session.trusted ? "disabled" : ""}>Run checks</button>${!data.session.trusted ? `<p class="code-warn">Trust this workspace before running repository checks.</p>` : ""}`, hasConfig ? "Configured" : "Not configured")}
    </aside>
  </div>`;
}

export function renderCommandsTab(data) {
  const commands = data.commands || [];
  if (!commands.length) {
    return emptyState("No commands run yet", "Shell tools the engine executes appear here with their real arguments, exit state and captured output.");
  }
  const selectedIndex = Number(data.selectedCommand ?? commands.length - 1);
  const selected = commands[selectedIndex] || commands.at(-1);
  const list = commands.map((item, index) => `<a class="code-command-row${index === selectedIndex ? " is-selected" : ""}" href="#/code/sessions/${encodeURIComponent(data.session.session_id)}?tab=commands&command=${index}">
    <span class="code-row-side">${codeStatus(item.status === "completed" ? "done" : item.status === "failed" ? "failed" : "working", item.status === "completed" ? "Exit 0" : item.status === "failed" ? "Failed" : "Running")}</span>
    <span class="code-row-main"><span class="mono">${escapeHtml(item.command)}</span><span class="code-row-meta">${item.exitCode == null ? "" : `exit ${item.exitCode} · `}${escapeHtml(item.duration || "")}</span></span>
  </a>`).join("");
  return `<div class="code-commands-grid">
    <div class="code-terminal-panel">
      <header class="code-panel-head"><span>${icon("terminal", "xs")} Command output</span><span class="code-dim">${escapeHtml(selected.duration || "")} · ${selected.status === "completed" ? "Exit 0" : selected.status === "failed" ? "Failed" : "Running"}</span></header>
      <pre class="code-terminal code-terminal-large" tabindex="0">$ ${escapeHtml(selected.command)}${selected.output ? `\n${escapeHtml(selected.output)}` : "\n(no output recorded)"}</pre>
      <footer class="code-diff-foot"><span class="code-dim">Working directory: ${escapeHtml(data.session.workspace)}</span></footer>
    </div>
    <aside class="code-commands-list">${card("Commands run", list, `${commands.length} this session`)}</aside>
  </div>`;
}

export function renderReviewTab(data) {
  const changes = data.changes;
  const files = changes?.files || [];
  const summary = data.checks?.summary || { passed: 0, failed: 0, results: [] };
  const commit = data.lastCommit;
  const diff = files.length
    ? files.slice(0, 3).map((file) => `<div class="code-review-file">${fileDiffHeader(file)}<div class="code-diff-lines">${diffLines(file.lines)}</div></div>`).join("")
    : emptyState("No diff to review", "Edits appear here from Git status and diff output.");
  const commitBody = `<label class="code-field"><span>Commit message</span><input data-coding-field="commit-message" value="${escapeHtml(data.commitMessage || "")}" placeholder="Describe the change"></label>
    <p class="code-dim">Commit and other Git actions ask for approval. Nothing is pushed from this workspace.</p>
    <button class="row-action primary" type="button" data-action="coding-commit" ${!changes?.isRepo || !files.length || data.commitPending ? "disabled" : ""}>Commit changes</button>
    ${data.commitPending ? `<div class="code-state-code" role="status"><strong>Commit requested</strong><p>Approve it in the <a href="#/approvals">Approvals inbox</a>. Nothing is pushed until it finishes.</p></div>` : ""}
    ${commit ? `<div class="code-state-code" data-tone="${commit.passed ? "ok" : "error"}" role="status"><strong>${commit.passed ? "Committed" : "Commit failed"}</strong><p>${escapeHtml(commit.sha || commit.detail || "")}</p></div>` : ""}`;
  return `<div class="code-review-grid">
    <div class="code-review-main">
      <header class="code-panel-head"><strong>Review changes</strong><span class="code-dim">${files.length} file(s) · +${files.reduce((n, file) => n + file.added, 0)} −${files.reduce((n, file) => n + file.removed, 0)}</span></header>
      ${diff}
    </div>
    <aside class="code-review-side">
      ${card("Review summary", `<dl class="code-kv"><div><dt>Files changed</dt><dd>${files.length}</dd></div><div><dt>Lines</dt><dd>+${files.reduce((n, file) => n + file.added, 0)} −${files.reduce((n, file) => n + file.removed, 0)}</dd></div><div><dt>Checks</dt><dd>${summary.failed ? `${summary.failed} failing` : summary.results.length ? "All passed" : "Not run"}</dd></div><div><dt>Base branch</dt><dd class="mono">${escapeHtml(changes?.branch || data.session.branch || "detached")}</dd></div></dl>`, "Real data")}
      ${card("Commit", commitBody, "Asks approval")}
    </aside>
  </div>`;
}
