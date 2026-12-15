import { escapeHtml, stateMark } from "../util.js";
import { jobLinkCard, needsPanel, statusLine } from "../rows.js";
import { presenceFor } from "../presence.js";
import { runView } from "../run-view.js";
import { briefApprovalsHtml } from "../approval-view.js";
import { renderTaskPanel, pendingCardsForTask, renderApprovalDock } from "../task-view.js";

const ENGINE_DOWN = new Set(["stopped", "crashed", "unreachable"]);

function avatarAttrs(assistant) {
  const value = presenceFor(assistant.id);
  return `data-presence-avatar="${escapeHtml(assistant.id || "")}" data-presence="${escapeHtml(
    value.state || "unavailable",
  )}" state="${escapeHtml(value.avatar || "idle")}" state-label="${escapeHtml(value.label)}"`;
}

function renderMessage(message, chat, chats, daemon, approvals) {
  const assistant = chat.assistant;
  const avatar = avatarAttrs(assistant);
  if (message.kind === "brief") {
    return `<hutch-bubble kind="assistant" author="${escapeHtml(assistant.name)}" time="${escapeHtml(
      message.time,
    )}" resident="${escapeHtml(assistant.resident)}" ${avatar}>
      <span class="bubble-text">${escapeHtml(message.text)}</span>
      ${briefApprovalsHtml(approvals)}
      <div slot="status" class="bubble-status">${needsPanel(chat.needs_you)}${statusLine(chat.status_line)}</div>
    </hutch-bubble>`;
  }
  if (message.kind === "user") {
    return `<hutch-bubble kind="user"><span class="bubble-text">${escapeHtml(message.text)}</span></hutch-bubble>`;
  }
  if (message.kind === "link") {
    const job = chats.find((item) => item.id === message.job_chat_id);
    return job ? `<div class="chat-link">${jobLinkCard(job, daemon)}</div>` : "";
  }
  if (message.kind === "record") {
    return `<hutch-bubble kind="record" time="${escapeHtml(message.time)}">${escapeHtml(
      message.text,
    )}</hutch-bubble>`;
  }
  return `<hutch-bubble kind="assistant" author="${escapeHtml(assistant.name)}" time="${escapeHtml(
    message.time,
  )}" resident="${escapeHtml(assistant.resident)}" ${avatar}>
    <span class="bubble-text">${escapeHtml(message.text)}</span>
  </hutch-bubble>`;
}

function engineCopy(daemon) {
  if (daemon.state === "stopped") {
    return "The Hutch engine stopped. Nothing is running. Your chats, files and rules are safe on this computer, and nothing was lost.";
  }
  if (daemon.state === "crashed") {
    return "The Hutch engine crashed. Nothing is running. Your chats, files and rules are safe on this computer, and nothing was lost.";
  }
  return "Hutch cannot reach the engine. Its last recorded state is stale. Your chats and files remain on this computer.";
}

function enginePanel(daemon) {
  const failure = daemon.failure;
  const logTail = failure?.log_tail?.length
    ? `<pre class="engine-log">${escapeHtml(failure.log_tail.join("\n"))}</pre>`
    : "";
  const why = failure
    ? `<p>${escapeHtml(failure.message)} <span class="muted">(${escapeHtml(failure.kind)}, ${escapeHtml(
        failure.at,
      )})</span></p>${logTail}`
    : `<p>No failure was recorded. The engine was stopped deliberately, or its state file is no longer current.</p>`;
  return `<section class="engine-panel" data-engine-panel aria-label="Engine state">
    <div class="engine-head">${stateMark("needs-you", "Needs you")}<strong>Needs you</strong></div>
    <p class="engine-copy">${escapeHtml(engineCopy(daemon))}</p>
    <div class="engine-row">
      <button class="row-action" type="button" data-action="engine-restart"${
        daemon.channel === false ? " disabled" : ""
      }>Restart</button>
      <div class="engine-row-main">
        <span class="engine-title">Restart the engine</span>
        <span class="engine-subtitle">${escapeHtml(daemon.detail)}</span>
      </div>
    </div>
    <div class="engine-row">
      <button class="row-action" type="button" data-action="why-engine">Open</button>
      <div class="engine-row-main">
        <span class="engine-title">Why did it stop?</span>
        <span class="engine-subtitle">The last recorded reason is kept, with its log tail.</span>
      </div>
    </div>
    <p class="engine-note">${
      daemon.channel === false
        ? "The engine service is unreachable. Start the Hutch service to control the engine."
        : "Restarting starts the local engine through the Hutch service. Your chats, files and rules stay on this computer."
    }</p>
    <dialog class="engine-dialog" data-engine-dialog>
      <h2>Why did it stop?</h2>
      ${why}
      <p class="engine-meta">State: ${escapeHtml(daemon.state)} · Log: ${escapeHtml(
        daemon.log_path || "not recorded",
      )}</p>
      <form method="dialog"><button class="row-action" type="submit">Close</button></form>
    </dialog>
  </section>`;
}

function composer(chat, daemon, down, busy) {
  const assistant = chat.assistant;
  const placeholder = down
    ? "The engine is stopped. Restart it to keep going."
    : busy
      ? "Hutch is working. Stop the run above to ask again."
      : chat.summary.kind === "main"
        ? "Ask Hutch anything"
        : `Ask ${assistant.name} for something, or reply…`;
  return `<hutch-composer assistant="${escapeHtml(assistant.name)}" resident="${escapeHtml(
    assistant.resident,
  )}" ${avatarAttrs(assistant)} model="GPT-5" mode="Hybrid" cap="$0.50 cap"
    placeholder="${escapeHtml(placeholder)}"${down || busy ? " disabled" : ""}></hutch-composer>`;
}

export function renderChat(data) {
  const { chat, chats, daemon, approvals, approvalNotices = {} } = data;
  const messages = chat.messages
    .map((message) => renderMessage(message, chat, chats, daemon, approvals))
    .join("");
  const down = ENGINE_DOWN.has(daemon.state);
  const main = chat.summary.kind === "main";
  const busy = runView.isActive() && runView.chatId === chat.summary.id;
  const pending = pendingCardsForTask(approvals, chat.task);
  return `<section class="chat-view" data-chat-id="${escapeHtml(chat.summary.id)}">
    <div class="chat-thread">
      <div class="chat-column">
        <div class="chat-date">Today</div>
        ${messages || `<p class="chat-empty">Ask ${escapeHtml(chat.assistant.name)} anything.</p>`}
        <div data-run-slot>${runView.htmlFor(chat.summary.id)}</div>
        ${renderTaskPanel(chat.task)}
        ${main && down ? `<div data-engine-slot>${enginePanel(daemon)}</div>` : ""}
      </div>
    </div>
    <div class="composer-wrap">
      ${renderApprovalDock(pending, approvalNotices)}
      <div data-attachment-ask-slot></div>
      ${composer(chat, daemon, down, busy)}
    </div>
  </section>`;
}
