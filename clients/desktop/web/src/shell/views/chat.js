import { escapeHtml, stateMark } from "../util.js";
import { jobLinkCard, needsPanel, statusLine } from "../rows.js";

const ENGINE_DOWN = new Set(["stopped", "crashed", "unreachable"]);

function renderMessage(message, chat, chats, daemon) {
  const assistant = chat.assistant;
  if (message.kind === "brief") {
    return `<hutch-bubble kind="assistant" author="${escapeHtml(assistant.name)}" time="${escapeHtml(
      message.time,
    )}" resident="${escapeHtml(assistant.resident)}" state="${escapeHtml(assistant.state)}">
      <span class="bubble-text">${escapeHtml(message.text)}</span>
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
  )}" resident="${escapeHtml(assistant.resident)}" state="${escapeHtml(assistant.state)}">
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
      <button class="row-action" type="button" disabled title="Engine control arrives with the daemon service">Restart</button>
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
    <p class="engine-note">This build reports engine state only. Engine control arrives with the daemon service.</p>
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

function composer(chat, daemon, down) {
  const assistant = chat.assistant;
  const placeholder = down
    ? "The engine is stopped. Restart it to keep going."
    : chat.summary.kind === "main"
      ? "Ask Hutch anything, or hand it a job"
      : `Ask ${assistant.name} for something, or reply…`;
  return `<hutch-composer assistant="${escapeHtml(assistant.name)}" resident="${escapeHtml(
    assistant.resident,
  )}" state="${escapeHtml(assistant.state)}" model="GPT-5" mode="Hybrid" cap="$0.50 cap"
    placeholder="${escapeHtml(placeholder)}"${down ? " disabled" : ""}></hutch-composer>`;
}

export function renderChat(data) {
  const { chat, chats, daemon } = data;
  const messages = chat.messages.map((message) => renderMessage(message, chat, chats, daemon)).join("");
  const down = ENGINE_DOWN.has(daemon.state);
  const main = chat.summary.kind === "main";
  return `<section class="chat-view" data-chat-id="${escapeHtml(chat.summary.id)}">
    <div class="chat-thread">
      <div class="chat-column">
        <div class="chat-date">Today</div>
        ${messages || `<p class="chat-empty">Ask ${escapeHtml(chat.assistant.name)} anything.</p>`}
        ${main && down ? `<div data-engine-slot>${enginePanel(daemon)}</div>` : ""}
      </div>
    </div>
    <div class="composer-wrap">${composer(chat, daemon, down)}</div>
  </section>`;
}
