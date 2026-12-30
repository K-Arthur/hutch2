import { escapeHtml, stateMark } from "../util.js";
import { renderReadyMadeTasks } from "../ready-made-tasks.js";
import { jobLinkCard, needsPanel, statusLine } from "../rows.js";
import { presenceFor } from "../presence.js";
import { runView } from "../run-view.js";
import { renderBriefSlot } from "../brief-view.js";
import { renderTaskPanel, pendingCardsForTask, renderApprovalDock } from "../task-view.js";
import { renderRunDrawer } from "../run-drawer.js";
import { renderCodeDiffCard } from "./code-diff.js";
import { isProposalCard, renderProposalCard } from "./proposal-card.js";
import { renderPasteChips, renderQueuedBanner } from "../composer-flows.js";
import { renderComputerBanner, renderComputerPanel } from "./computer-panel.js";

const ENGINE_DOWN = new Set([
  "connecting",
  "disconnected",
  "error",
  "stopped",
  "crashed",
  "unreachable",
]);

function daemonDown(daemon) {
  if (daemon?.connection && daemon.connection !== "connected") return true;
  return ENGINE_DOWN.has(daemon?.state);
}

function avatarAttrs(assistant) {
  const value = presenceFor(assistant.id);
  return `data-presence-avatar="${escapeHtml(assistant.id || "")}" data-presence="${escapeHtml(
    value.state || "unavailable",
  )}" state="${escapeHtml(value.avatar || "idle")}" state-label="${escapeHtml(value.label)}"`;
}

function renderMessage(message, chat, chats, daemon) {
  const assistant = chat.assistant;
  const avatar = avatarAttrs(assistant);
  if (message.kind === "user") {
    return `<hutch-bubble kind="user" data-user-message><span class="bubble-text">${escapeHtml(message.text)}</span></hutch-bubble>`;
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

function connectionPanel(daemon, connection) {
  const copy =
    connection === "connecting"
      ? "Hutch is starting in the background. This screen updates as soon as it's ready."
      : connection === "disconnected"
        ? "Hutch's background service isn't running, so chats can't start work. Your chats and files on this computer are safe."
        : "Hutch's background service couldn't be reached. Fix the problem below, then try again.";
  const title =
    connection === "connecting"
      ? "Starting Hutch"
      : connection === "error"
        ? "Hutch couldn't start"
        : "Hutch stopped answering";
  const action =
    connection === "connecting"
      ? `<button class="row-action" type="button" disabled>Connecting…</button>`
      : `<button class="row-action" type="button" data-action="daemon-retry">Retry connection</button>`;
  return `<section class="engine-panel" data-engine-panel data-connection-panel="${escapeHtml(
    connection,
  )}" aria-label="Daemon connection">
    <div class="engine-head">${stateMark("needs-you", title)}<strong>${escapeHtml(title)}</strong></div>
    <p class="engine-copy">${escapeHtml(copy)}</p>
    <div class="engine-row">
      ${action}
      <div class="engine-row-main">
        <span class="engine-title">Local daemon service</span>
        <span class="engine-subtitle">${escapeHtml(daemon.detail || "Waiting for the daemon to answer.")}</span>
      </div>
    </div>
  </section>`;
}

function enginePanel(daemon) {
  const connection = daemon.connection || (daemon.channel === false ? "disconnected" : "connected");
  if (connection !== "connected") return connectionPanel(daemon, connection);
  const failure = daemon.failure;
  const logTail = failure?.log_tail?.length
    ? `<pre class="engine-log">${escapeHtml(failure.log_tail.join("\n"))}</pre>`
    : "";
  const copy =
    daemon.state === "stopped"
      ? "The Hutch engine stopped. Nothing is running. Your chats, files and rules are safe on this computer, and nothing was lost."
      : daemon.state === "crashed"
        ? "The Hutch engine crashed. Nothing is running. Your chats, files and rules are safe on this computer, and nothing was lost."
        : "Hutch cannot reach the engine. Its last recorded state is stale. Your chats and files remain on this computer.";
  const why = failure
    ? `<p>${escapeHtml(failure.message)} <span class="muted">(${escapeHtml(failure.kind)}, ${escapeHtml(
        failure.at,
      )})</span></p>${logTail}`
    : `<p>No failure was recorded. The engine was stopped deliberately, or its state file is no longer current.</p>`;
  return `<section class="engine-panel" data-engine-panel aria-label="Engine state">
    <div class="engine-head">${stateMark("needs-you", "Needs you")}<strong>Needs you</strong></div>
    <p class="engine-copy">${escapeHtml(copy)}</p>
    <div class="engine-row">
      <button class="row-action" type="button" data-action="engine-restart">Restart</button>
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

function stoppedRetryBar(chat, run) {
  const detailRun = chat.task?.detail?.run;
  const r = run || detailRun;
  if (!r || !["cancelled", "failed", "interrupted"].includes(r.state)) return "";
  const prompt = r.prompt || "";
  if (!prompt) return "";
  return `<div class="stopped-retry-bar" data-stopped-retry>
    <span class="muted">You stopped ${escapeHtml(chat.assistant.name)}. Nothing after that point ran.</span>
    <button class="row-action" type="button" data-action="retry-run" data-prompt="${escapeHtml(prompt)}">Retry</button>
  </div>`;
}

function capLabelFor(caps) {
  const capValue = caps?.available === true ? caps.caps?.per_run_usd : null;
  return caps?.available === true
    ? (capValue === null || capValue === undefined ? "No cap" : `$${Number(capValue).toFixed(2)} cap`)
    : "Cap unavailable";
}

function composerHtml(chat, daemon, down, busy, uiState) {
  const assistant = uiState?.targetAssistant || chat.assistant;
  const modeMap = { hybrid: "Hybrid", local_only: "Local only", strict_offline: "Strict offline" };
  const modeLabel = modeMap[uiState?.runMode || "hybrid"] || "Hybrid";
  const baseModelLabel = uiState?.modelOverride || assistant.model || "Default model";
  const modelLabel = uiState?.persistent === true ? `${baseModelLabel} · Persistent` : baseModelLabel;
  const caps = uiState?.capsView;
  const capLabel = capLabelFor(caps);
  const placeholder = down
    ? daemon?.connection && daemon.connection !== "connected"
      ? "Hutch isn't running. Press Retry to keep going."
      : "The engine is stopped. Restart it to keep going."
    : chat.summary.kind === "main"
      ? "Ask Hutch anything, or hand it a job"
      : `Ask ${assistant.name} for something, or reply…`;
  return `<hutch-composer assistant="${escapeHtml(assistant.name)}" resident="${escapeHtml(
    assistant.resident,
  )}" ${avatarAttrs(assistant)} model="${escapeHtml(modelLabel)}" mode="${escapeHtml(modeLabel)}" cap="${escapeHtml(
    capLabel,
  )}" placeholder="${escapeHtml(placeholder)}"${down ? " disabled" : ""}${busy ? " running" : ""}>
    <div data-composer-chips>
      <div data-paste-slot>${renderPasteChips(uiState?.pastes)}</div>
      <div data-attachment-slot></div>
    </div>
  </hutch-composer>`;
}

function updateChatComposer(root, data, daemon) {
  const composer = root.querySelector("hutch-composer");
  if (!composer) return;
  const down = daemonDown(daemon);
  const needsSetup = Boolean(data?.needsSetup);
  const mainChat = data?.chat?.summary?.kind === "main";
  const assistantName =
    composer.getAttribute("assistant") || data?.chat?.assistant?.name || "Hutch";
  const placeholder = down
    ? daemon?.connection && daemon.connection !== "connected"
      ? "Hutch isn't running. Press Retry to keep going."
      : "The engine is stopped. Restart it to keep going."
    : needsSetup
      ? "Finish getting Hutch ready to start"
      : mainChat
        ? "Ask Hutch anything, or hand it a job"
        : `Ask ${assistantName} for something, or reply…`;
  if (composer.getAttribute("placeholder") !== placeholder) {
    composer.setAttribute("placeholder", placeholder);
  }
  if (down || needsSetup) {
    if (!composer.hasAttribute("disabled")) composer.setAttribute("disabled", "");
  } else if (composer.hasAttribute("disabled")) {
    composer.removeAttribute("disabled");
  }
}

export function hydrateChatBrief(root, brief, daemon) {
  const slot = root?.querySelector("[data-brief-slot]");
  if (slot) slot.innerHTML = renderBriefSlot(brief, daemon);
}

export function updateChatCaps(root, capsView) {
  const composer = root?.querySelector("hutch-composer");
  if (!composer) return;
  const label = capLabelFor(capsView);
  if (composer.getAttribute("cap") !== label) composer.setAttribute("cap", label);
}

export function syncChatDaemon(root, state, daemon) {
  if (!root || !state.data?.chat) return;
  const briefSlot = root.querySelector("[data-brief-slot]");
  if (briefSlot) {
    const next = renderBriefSlot(state.data.brief, daemon);
    if (briefSlot.innerHTML !== next) briefSlot.innerHTML = next;
  }
  const engineSlot = root.querySelector("[data-engine-slot]");
  if (engineSlot) {
    const next = daemonDown(daemon) ? enginePanel(daemon) : "";
    if (engineSlot.innerHTML !== next) engineSlot.innerHTML = next;
  }
  updateChatComposer(
    root,
    {
      chat: state.data.chat,
      needsSetup: !state.info?.selftest_active && state.info?.onboarding?.connected !== true,
    },
    daemon,
  );
}

export function renderChat(data) {
  const {
    chat, chats, daemon, approvals, approvalNotices = {}, brief = null, privateNotice = "",
    codingDiff = null, runDetail = null, drawerOpen = false, composerUi = {}, computer = null,
  } = data;
  const computerSession = computer?.session || null;
  const computerName = computer?.agentName || chat.assistant?.name || "Agent";
  const messages = chat.messages
    .map((message) => {
      const html = renderMessage(message, chat, chats, daemon);
      return html ? `<li class="chat-message">${html}</li>` : "";
    })
    .filter(Boolean)
    .join("");
  const down = daemonDown(daemon);
  const main = chat.summary.kind === "main";
  const busy = runView.isActive() && runView.chatId === chat.summary.id;
  const pending = pendingCardsForTask(approvals, chat.task);
  const proposalPending = pending.filter(isProposalCard);
  const standardPending = pending.filter((c) => !isProposalCard(c));
  const briefSlot = main ? renderBriefSlot(brief, daemon) : "";
  const needsSlot = main ? needsPanel(chat.needs_you) : "";
  const statusSlot = main && chat.status_line ? statusLine(chat.status_line) : "";
  const showEngine = main && down;
  const activeDetail = runDetail || (runView.run ? { run: runView.run, events: runView.records, tool_calls: runView.toolCalls } : chat.task?.detail);
  const heading = chat.summary.title || (main ? "Hutch" : "Chat");
  return `<div class="chat-shell-split">
    <section class="chat-view" data-chat-id="${escapeHtml(chat.summary.id)}">
      <h1 class="sr-only" tabindex="-1" data-chat-heading>${escapeHtml(heading)}</h1>
      <div class="chat-thread" role="log" aria-label="Conversation" aria-live="off">
        <div class="chat-column">
          <div class="chat-date">Today</div>
          <div class="computer-banner-slot" data-computer-banner-slot>${renderComputerBanner(computerSession, computerName)}</div>
          ${privateNotice ? `<p class="private-closed-notice" data-private-closed-notice role="status">${escapeHtml(privateNotice)}</p>` : ""}
          <div data-brief-slot>${briefSlot}</div>
          ${needsSlot}
          ${statusSlot}
          ${messages ? `<ol class="chat-messages" aria-label="Messages">${messages}</ol>` : busy ? "" : renderReadyMadeTasks()}
          ${codingDiff ? renderCodeDiffCard(codingDiff) : ""}
          <div data-run-slot>${runView.htmlFor(chat.summary.id)}</div>
          <div data-studio-slot class="sc-slot"></div>
          <div data-mail-slot class="mail-slot"></div>
          ${stoppedRetryBar(chat, runView.run)}
          ${proposalPending.map((c) => renderProposalCard(c, approvalNotices[c.id]?.message || "")).join("")}
          ${chat.task && chat.task.origin !== "chat" ? renderTaskPanel(chat.task) : ""}
          <div data-engine-slot>${showEngine ? enginePanel(daemon) : ""}</div>
        </div>
      </div>
      <div class="composer-wrap">
        <div data-studio-dock class="sc-dock"></div>
        ${renderApprovalDock(standardPending, approvalNotices)}
        <div data-queued-slot>${renderQueuedBanner(composerUi.queuedPrompt)}</div>
        <div data-attachment-ask-slot></div>
        <div data-composer-popovers></div>
        ${composerHtml(chat, daemon, down, busy, composerUi)}
      </div>
    </section>
    <div class="computer-slot" data-computer-slot${computerSession ? "" : " hidden"}>${renderComputerPanel({
      session: computerSession,
      agentName: computerName,
      actions: computer?.actions ?? null,
    })}</div>
    ${renderRunDrawer({ detail: activeDetail, open: drawerOpen, activeRun: runView.run })}
  </div>`;
}
