import { escapeHtml, icon } from "../util.js";
import { presenceAvatar } from "../presence.js";

function noticeCard(modelInfo) {
  if (!modelInfo || modelInfo.local || modelInfo.provider_id === "unconfigured") {
    return `<section class="private-notice" data-private-notice="local">
      <div class="private-notice-head">${icon("eye", "sm")}<strong>This chat isn't saved</strong></div>
      <p>When you close it, it's gone. Hutch won't read or add to memory, it runs on this computer only, and it won't show on your phone. Approvals still apply.</p>
    </section>`;
  }
  const provider = modelInfo.provider_name || modelInfo.provider_id || "this provider";
  return `<section class="private-notice is-cloud" data-private-notice="cloud" data-provider-name="${escapeHtml(provider)}">
    <div class="private-notice-head">${icon("eye", "sm")}<strong>This chat uses a model at ${escapeHtml(provider)}</strong></div>
    <p>${escapeHtml(
      modelInfo.warning ||
        `Private from Hutch: nothing is saved, no memory is read or written, and this chat never reaches your phone. But what you send goes to ${provider} to be answered, so it is not private from ${provider}. Only a model on this computer is fully private. This warning shows before anything is sent.`,
    )}</p>
  </section>`;
}

export function renderPrivateChat({ session, assistant, modelInfo, runHtml, daemon }) {
  const name = assistant?.name || "Hutch";
  const resident = assistant?.resident || "capsule";
  const modelLabel = modelInfo?.model || assistant?.model || "Default model";
  const modeLabel = modelInfo?.local ? "Local only" : `Via ${modelInfo?.provider_name || "Cloud"}`;
  const down = ["stopped", "crashed", "unreachable"].includes(daemon?.state);
  const messages = (session?.messages || [])
    .map((m) =>
      m.kind === "user"
        ? `<hutch-bubble kind="user"><span class="bubble-text">${escapeHtml(m.text)}</span></hutch-bubble>`
        : `<hutch-bubble kind="assistant" author="${escapeHtml(name)}" resident="${escapeHtml(resident)}" time="${escapeHtml(m.time || "")}"><span class="bubble-text">${escapeHtml(m.text)}</span></hutch-bubble>`,
    )
    .join("");
  return `<div class="chat-shell-split">
    <section class="chat-view private-view" data-private-view>
      <div class="chat-thread">
        <div class="chat-column">
          ${noticeCard(modelInfo)}
          ${messages}
          <div data-run-slot>${runHtml || ""}</div>
        </div>
      </div>
      <div class="composer-wrap">
        <div data-composer-popovers></div>
        <hutch-composer private assistant="${escapeHtml(name)}" resident="${escapeHtml(resident)}"
          model="${escapeHtml(modelLabel)}" mode="${escapeHtml(modeLabel)}"
          ${down || session?.running ? "disabled" : ""} ${session?.running ? "running" : ""}></hutch-composer>
      </div>
    </section>
  </div>`;
}

export function privateSidebarRow(active, folded) {
  return `<a class="chat-row private-row${active ? " is-current" : ""}" href="#/private"${
    active ? ' aria-current="page"' : ""
  } data-private-sidebar-row>
    ${icon("lock", "sm")}
    <span class="chat-row-title">Private chat</span>
    ${folded ? "" : `<span class="chat-row-meta">Not saved</span>`}
  </a>`;
}
