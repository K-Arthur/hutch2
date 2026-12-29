// Browser live panel and the take-over banner beside a chat (Figma AH01,
// AH04). Pure render and input helpers; the binding is in
// computer-panel-bind.js. No frame or input is cached outside the panel.
import { escapeHtml as esc, icon } from "../util.js";

export function statusOf(state, busy = false) {
  if (state === "take_over") return { word: "You have control", tone: "warn" };
  if (state === "paused") return { word: "Paused", tone: "quiet" };
  if (state === "closed") return { word: "Closed", tone: "quiet" };
  return busy ? { word: "Working", tone: "ok" } : { word: "Open", tone: "quiet" };
}

export function actionLine(state, name, action) {
  if (state === "take_over") return `${name} waits until you hand back`;
  if (state === "paused") return `${name} is paused`;
  return action || "Waiting for the next step";
}

function controls(state, name) {
  const button = (control, label, kind = "secondary") =>
    `<hutch-button kind="${kind}" size="sm" data-computer-control="${control}" aria-label="${esc(
      `${label} ${name}’s browser`,
    )}">${esc(label)}</hutch-button>`;
  if (state === "take_over") {
    return `${button("handback", "Hand back", "primary")}${button("stop", "Stop")}`;
  }
  if (state === "paused") {
    return `${button("resume", "Resume", "primary")}${button("takeover", "Take over")}${button("stop", "Stop")}`;
  }
  return `${button("stop", "Stop")}${button("takeover", "Take over")}`;
}

export function renderComputerPanel({ session, agentName, action = "", actions = null } = {}) {
  if (!session || !session.bot_id) return "";
  const state = session.state || "agent_controlled";
  const name = agentName || session.bot_id;
  const status = statusOf(state, session.busy);
  const controllable = state === "take_over";
  const count =
    Number.isInteger(actions) && actions >= 0
      ? ` · ${actions} action${actions === 1 ? "" : "s"} · this run`
      : "";
  const url = session.url || "No page yet";
  const previewAttrs = controllable
    ? `tabindex="0" role="group" aria-label="Live view of ${esc(name)}’s browser. Click in the page and type to use it. Press Escape to release the keyboard; Hand back returns control to the agent."`
    : `role="img" aria-label="Live view of ${esc(name)}’s browser"`;
  const note = controllable
    ? ""
    : `<p class="computer-note" data-computer-note>Reading and searching go ahead because they change nothing. Typing into a form, submitting, sending and anything on another site asks you first.</p>`;
  return `<aside class="computer-panel" data-computer-panel data-agent-id="${esc(
    session.bot_id,
  )}" data-state="${esc(state)}" aria-label="${esc(name)}’s browser">
  <header class="computer-panel-head">
    <h2 class="computer-panel-title">${icon("globe", "sm")}<span>${esc(name)}’s browser</span></h2>
    <span class="computer-status" data-computer-state><span class="routine-dot" data-tone="${esc(
      status.tone,
    )}"></span>${esc(status.word)}</span>
  </header>
  <div class="computer-preview${controllable ? " is-controllable" : ""}" data-computer-preview ${previewAttrs}>
    <div class="computer-browser-bar" aria-hidden="true">
      <span class="computer-window-dot"></span><span class="computer-window-dot"></span><span class="computer-window-dot"></span>
      <span class="computer-address" data-computer-url>${esc(url)}</span>
    </div>
    <div class="computer-viewport">
      <img class="computer-frame" data-computer-frame alt="" draggable="false" hidden>
      <p class="computer-frame-empty" data-computer-frame-empty>Waiting for the browser to show a page…</p>
    </div>
  </div>
  <p class="computer-action" data-computer-action>${esc(actionLine(state, name, action))}</p>
  <p class="computer-meta" data-computer-meta>Level 0 · Hutch browser${esc(count)}</p>
  <div class="computer-controls" data-computer-controls>${controls(state, name)}</div>
  <p class="computer-input-hint" data-computer-input-hint${controllable ? "" : " hidden"}>Click the page and type to use it. Press Esc to release the keyboard.</p>
  <p class="form-error" data-computer-error role="alert" hidden></p>
  ${note}
</aside>`;
}

export function renderComputerBanner(session, agentName) {
  if (!session || session.state !== "take_over") return "";
  const name = agentName || session.bot_id;
  return `<div class="computer-banner" role="status" data-computer-banner>
  <span class="computer-banner-icon" aria-hidden="true">${icon("eye", "md")}</span>
  <div class="computer-banner-copy"><strong>You have control of ${esc(
    name,
  )}’s browser</strong>
  <p>The live view in the panel is yours. ${esc(
    name,
  )} is paused and sees nothing you do. When you finish, choose Hand back.</p></div>
  <hutch-button kind="primary" size="sm" data-computer-control="handback" aria-label="Hand back ${esc(
    name,
  )}’s browser">Hand back</hutch-button>
</div>
<p class="computer-note" data-computer-banner-note>While you have control, Hutch records only that you took over and when you handed back. No screenshots, keystrokes or page text are kept or sent to the model.</p>`;
}

/** What the latest transcript records say about this computer session. */
export function computerSummary(records = []) {
  let state = null;
  let url = null;
  let runId = null;
  let botId = null;
  let action = "";
  let actions = 0;
  for (const record of records) {
    if (record?.source === "hutch:computer" && record?.reason === "computer.session.state") {
      const raw = record.raw || {};
      if (raw.state) state = raw.state;
      if (raw.url) url = raw.url;
      if (raw.run_id) runId = raw.run_id;
      if (raw.bot_id) botId = raw.bot_id;
    }
    if (record?.type === "tool.proposed" && String(record.payload?.tool_name || "").startsWith("hutch.computer_")) {
      actions += 1;
      action = record.payload.raw_input?.card?.summary || "";
    }
  }
  return { state, url, runId, botId, action, actions };
}

export function modifiersOf(event) {
  return (event.altKey ? 1 : 0) | (event.ctrlKey ? 2 : 0) | (event.metaKey ? 4 : 0) | (event.shiftKey ? 8 : 0);
}

/** One keyboard event from the focused live view, or text insertion. */
export function keyPayload(event, phase) {
  const key = event.key || "";
  const code = event.code || "";
  const modifiers = modifiersOf(event);
  if (phase === "keyDown" && key.length === 1 && !event.metaKey && (!event.ctrlKey || event.altKey)) {
    return { type: "input_insert_text", text: key };
  }
  const payload = {
    type: "input_keyboard",
    eventType: phase === "keyUp" ? "keyUp" : "keyDown",
    key,
    code,
    modifiers,
  };
  if (phase === "keyDown" && key === "Enter") payload.text = "\r";
  return payload;
}

/** Maps a click in the displayed frame to the page's CSS viewport. */
export function pointInFrame(rect, metadata, clientX, clientY) {
  if (!rect || rect.width <= 0 || rect.height <= 0) return null;
  const width = Number(metadata?.deviceWidth) > 0 ? Number(metadata.deviceWidth) : rect.width;
  const height = Number(metadata?.deviceHeight) > 0 ? Number(metadata.deviceHeight) : rect.height;
  const x = ((clientX - rect.left) / rect.width) * width;
  const y = ((clientY - rect.top) / rect.height) * height;
  const round = (value, max) => Math.round(Math.min(Math.max(value, 0), max) * 100) / 100;
  return { x: round(x, width), y: round(y, height) };
}
