import { escapeHtml, icon } from "../util.js";
import { runStatus, shortTime, statusInfo, subagentTasks } from "../coding-events.js";
import { expiryLabel, shortPath } from "../coding-format.js";
import { card, codeStatus, emptyState, pageHead, policyNotes } from "./coding-html.js";
import { renderChangesTab, renderChecksTab, renderCommandsTab, renderReviewTab } from "./coding-review.js";

function toolSummary(tool) {
  const raw = tool.rawInput || {};
  return raw.command || raw.cmd || raw.path || raw.filePath || raw.file_path || raw.url || tool.name;
}

function renderTool(tool) {
  const info = tool.status === "completed" ? statusInfo("done") : tool.status === "failed" ? statusInfo("failed") : statusInfo("working");
  const output = tool.output ? `<pre class="code-terminal">${escapeHtml(tool.output)}</pre>` : "";
  return `<details class="code-tool-row" data-status="${escapeHtml(tool.status)}">
    <summary>
      <span class="code-tool-icon" aria-hidden="true">${icon("terminal", "sm")}</span>
      <span class="code-tool-name">${escapeHtml(tool.name)}</span>
      <span class="code-tool-summary mono">${escapeHtml(toolSummary(tool))}</span>
      <span class="code-row-side">${codeStatus(info.state)}<span class="code-dim">${escapeHtml(tool.duration || "")}</span></span>
    </summary>
    ${output ? `<div class="code-tool-detail">${output}</div>` : ""}
  </details>`;
}

function renderApproval(approval) {
  const pending = approval.state === "pending";
  return `<article class="code-approval-card" data-approval-id="${escapeHtml(approval.id)}" role="region" aria-label="Permission request">
    <header><span class="code-status" data-state="${pending ? "needs_you" : approval.state === "approved" ? "done" : "failed"}"><span class="code-shape" aria-hidden="true"></span><span>${pending ? "Waiting on you" : escapeHtml(approval.state)}</span></span><span class="code-dim">${pending ? `Expires in ${escapeHtml(expiryLabel(approval.expiresAt))}` : ""}</span></header>
    <h3>${escapeHtml(approval.summary || `${approval.tool} request`)}</h3>
    ${approval.command ? `<pre class="code-command">$ ${escapeHtml(approval.command)}</pre>` : ""}
    <p class="code-dim">${escapeHtml(approval.actionClass || "action")} · tool ${escapeHtml(approval.tool || "unknown")}${approval.target ? ` · ${escapeHtml(shortPath(approval.target))}` : ""}</p>
    ${approval.reason ? `<p class="code-warn">Policy: ${escapeHtml(approval.reason)}</p>` : ""}
    ${pending ? `<div class="code-approval-actions">
      <button class="row-action primary" type="button" data-action="coding-approve" data-approval-id="${escapeHtml(approval.id)}">Approve once</button>
      <button class="row-action" type="button" data-action="coding-deny" data-approval-id="${escapeHtml(approval.id)}">Deny</button>
      <a class="row-action" href="#/approvals?approval=${encodeURIComponent(approval.id)}">Open approval inbox</a>
    </div>` : ""}
  </article>`;
}

function renderConversation(data) {
  const { conversation, session, engine } = data;
  if (!conversation.items.length) {
    if (data.runError) return emptyState("Cannot show the transcript", data.runError);
    return emptyState(data.active ? "Waiting for the engine" : "No transcript yet", "Ask for a plan, a change or a command. Every message, tool call and approval appears here from the real engine stream.");
  }
  const body = conversation.items.map((item) => {
    if (item.kind === "user") {
      return `<div class="code-msg user"><p>${escapeHtml(item.text)}</p><span class="code-dim">You · ${escapeHtml(shortTime(item.at))}</span></div>`;
    }
    if (item.kind === "assistant") {
      return `<div class="code-msg assistant">
        <header><span class="code-assistant-mark" aria-hidden="true">${icon("terminal", "xs")}</span><strong>Code</strong><span class="code-dim">${escapeHtml(engine?.display_name || session.engine)} ${escapeHtml(engine?.version || "")} · ${escapeHtml(session.model || "")}</span></header>
        <div class="code-assistant-text">${escapeHtml(item.text)}</div>
      </div>`;
    }
    if (item.kind === "tool") return renderTool(item);
    if (item.kind === "approval") return renderApproval(item);
    if (item.kind === "error") return `<div class="code-state-code" data-tone="error" role="alert"><strong>Engine reported an error</strong><p>${escapeHtml(item.text)}</p></div>`;
    return "";
  }).join("");
  return `<div class="code-conversation">${body}</div>`;
}

function renderComposer(data) {
  const { session, active } = data;
  const draft = data.draft || "";
  const queued = data.queued || "";
  const label = active ? "Queue" : "Send";
  return `<form class="code-composer" data-coding-composer>
    <label class="sr-only" for="code-prompt">Message the coding engine</label>
    <textarea id="code-prompt" data-coding-prompt rows="2" placeholder="${active ? "Queue a follow-up, or stop this turn…" : "Steer this turn, or queue a follow-up after this step…"}" ${data.error ? "" : ""}>${escapeHtml(draft)}</textarea>
    ${queued ? `<p class="code-warn">Queued follow-up: ${escapeHtml(queued)}</p>` : ""}
    <div class="code-composer-row">
      <span class="code-chip">${icon("terminal", "xs")}${escapeHtml(session.engine === "command_code" ? "Command Code" : "OpenCode")}</span>
      <span class="code-chip">${escapeHtml(session.model || "engine default")}</span>
      <span class="code-chip">${escapeHtml(session.effort || "default effort")}</span>
      <button class="code-chip code-chip-button" type="button" data-action="coding-toggle-mode">${escapeHtml(session.mode === "plan" ? "Plan" : "Build")}</button>
      <span class="code-composer-spacer"></span>
      ${active ? `<button class="row-action" type="button" data-action="coding-cancel">Stop</button>` : ""}
      <button class="row-action ${active ? "" : "primary"}" type="submit">${escapeHtml(label)}</button>
    </div>
  </form>`;
}

function renderPlanRail(data) {
  const { plan, session, active } = data;
  const steps = plan || [];
  const body = steps.length
    ? `<ol class="code-plan-steps">${steps.map((step) => `<li data-state="${escapeHtml(step.state)}"><span class="code-step-mark" aria-hidden="true"></span><span>${escapeHtml(step.text)}</span></li>`).join("")}</ol>
       ${session.mode === "plan" ? `<div class="code-plan-actions"><button class="row-action primary" type="button" data-action="coding-start-build" ${active ? "disabled" : ""}>Start build</button><span class="code-dim">Plan mode edits nothing.</span></div>` : ""}`
    : session.mode === "plan"
      ? emptyState("Plan mode is on", "Ask for a plan before execution. The engine does not edit files or run commands in this mode.")
      : `<p class="code-dim">Build mode is on. Switch to Plan before starting when you want a proposal first.</p>`;
  return card("Plan", body, session.mode === "plan" ? "Plan mode" : "Build mode");
}

function renderSessionRail(data) {
  const { session, workspace, runDetail, conversation } = data;
  const files = data.changes?.files || [];
  const checks = data.checks?.summary || { passed: 0, failed: 0 };
  const cost = runDetail?.run?.cost;
  const costText = cost?.known ? `$${Number(cost.amount_usd || 0).toFixed(4)} recorded` : "not reported by engine";
  const usage = conversation.usage;
  const contextText = usage?.used != null && usage?.size ? `${usage.used} / ${usage.size}` : "engine default";
  const tasks = subagentTasks(conversation);
  return `${card("Session", `<dl class="code-kv">
      <div><dt>Workspace</dt><dd>${escapeHtml(workspace?.name || shortPath(session.workspace))}</dd></div>
      <div><dt>Branch</dt><dd class="mono">${escapeHtml(data.changes?.branch || session.branch || "detached")}</dd></div>
      <div><dt>Engine</dt><dd>${escapeHtml(data.engine?.display_name || session.engine)} ${escapeHtml(data.engine?.version || "")}</dd></div>
      <div><dt>Model</dt><dd>${escapeHtml(session.model || "engine default")}</dd></div>
      <div><dt>Effort</dt><dd>${escapeHtml(session.effort || "default")}</dd></div>
      <div><dt>Mode</dt><dd>${escapeHtml(session.mode === "plan" ? "Plan" : "Build")}</dd></div>
      <div><dt>Model route</dt><dd>${escapeHtml(session.model_source)}${session.provider ? ` · ${escapeHtml(session.provider)}` : ""}</dd></div>
      <div><dt>Cost so far</dt><dd>${escapeHtml(costText)}</dd></div>
      <div><dt>Permissions</dt><dd>Asks before writes and shell</dd></div>
      <div><dt>Context</dt><dd>${escapeHtml(contextText)}</dd></div>
      <div><dt>Changed files</dt><dd>${escapeHtml(String(files.length))} · checks ${escapeHtml(String(checks.passed))} passed, ${escapeHtml(String(checks.failed))} failed</dd></div>
    </dl>${session.warning ? `<p class="code-warn">${escapeHtml(session.warning)}</p>` : ""}`, data.session.status === "working" ? "Running" : "")}
    ${tasks.length ? card("Delegation", tasks.map((task) => `<div class="code-mini-row"><span class="code-tool-icon">${icon("users", "sm")}</span><span class="code-row-main"><strong>${escapeHtml(task.rawInput.subagent_type || task.name)}</strong><span class="code-row-meta">${escapeHtml(String(task.rawInput.description || task.rawInput.prompt || "").slice(0, 120))}</span></span>${codeStatus(task.status === "completed" ? "done" : task.status === "failed" ? "failed" : "working")}</div>`).join(""), `${tasks.length} task(s)`) : ""}
    ${card("What stays governed", policyNotes(), "Policy")}`;
}

export function renderCodingSession(data) {
  const { session, tab } = data;
  const changesCount = data.changes?.files?.length || 0;
  const checksCount = data.checks?.summary?.results?.length || 0;
  const commandsCount = data.commands?.length || 0;
  const tabs = [
    ["conversation", "Conversation", ""],
    ["changes", `Changes ${changesCount}`, ""],
    ["checks", `Checks ${checksCount}`, ""],
    ["commands", `Commands ${commandsCount}`, ""],
    ["review", "Review", ""],
  ].map(([id, label]) => `<a class="code-tab" href="#/code/sessions/${encodeURIComponent(session.session_id)}?tab=${id}"${tab === id ? ' aria-current="page"' : ""}>${escapeHtml(label)}</a>`).join("");
  const tabBody = tab === "changes" ? renderChangesTab(data)
    : tab === "checks" ? renderChecksTab(data)
    : tab === "commands" ? renderCommandsTab(data)
    : tab === "review" ? renderReviewTab(data)
    : renderConversation(data);
  const status = runStatus(data.runDetail, session);
  const title = session.title || "Coding session";
  const header = `<div class="code-session-head">
    <div><span class="code-overline">${icon("terminal", "xs")} ${escapeHtml(session.engine === "command_code" ? "Command Code" : "OpenCode")}</span><h1 class="code-title" tabindex="-1">${escapeHtml(title)}</h1></div>
    <div class="code-head-actions">${codeStatus(status.state)}<a class="row-action" href="#/code/sessions">Sessions</a><a class="row-action" href="#/code/new">New session</a></div>
  </div>
  <div class="code-session-chips"><span class="code-chip">${icon("folder", "xs")}${escapeHtml(data.workspace?.name || shortPath(session.workspace))}</span><span class="code-chip">${escapeHtml(data.changes?.branch || session.branch || "detached")}</span><span class="code-chip">${escapeHtml(data.engine?.version || session.engine)}</span></div>
  <nav class="code-tabs" aria-label="Session panels">${tabs}</nav>`;
  return `${header}
    ${data.error ? `<div class="code-state-code" data-tone="error" role="alert"><strong>Action failed</strong><p>${escapeHtml(data.error)}</p></div>` : ""}
    <div class="code-layout code-session-layout">
      <div class="code-main-col">
        <section class="code-panel" role="region" aria-label="${escapeHtml(tab)}">${tabBody}</section>
        ${tab === "conversation" ? renderComposer(data) : ""}
      </div>
      <aside class="code-rail">${renderPlanRail(data)}${renderSessionRail(data)}</aside>
    </div>`;
}
