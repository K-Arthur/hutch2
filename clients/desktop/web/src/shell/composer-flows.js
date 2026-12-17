import { escapeHtml, icon } from "./util.js";

export function renderQueuedBanner(text) {
  if (!text) return "";
  return `<div class="composer-queued" data-queued-banner>
    ${icon("clock", "xs")}
    <span class="composer-queued-label">Queued · goes in after this step</span>
    <span class="composer-queued-text">${escapeHtml(text)}</span>
    <button class="text-link" type="button" data-queued-edit>Edit</button>
    <button class="text-link" type="button" data-queued-remove>Remove</button>
  </div>`;
}

export function renderPasteChips(pastes) {
  if (!pastes?.length) return "";
  return `<div class="composer-pastes">${pastes
    .map(
      (p, idx) => `<span class="paste-chip" data-paste-chip="${idx}">
        ${icon("file", "xs")}
        <span class="paste-chip-main">
          <strong>${escapeHtml(p.name)}</strong>
          <span class="muted">${p.lines} lines · ${(p.bytes / 1024).toFixed(1)} KB</span>
        </span>
        ${p.href ? `<a class="text-link" href="${escapeHtml(p.href)}">Open</a>` : ""}
        <button class="icon-button" type="button" data-remove-paste="${idx}" aria-label="Remove pasted file">✕</button>
      </span>`,
    )
    .join("")}</div>`;
}

export function showToast(message, { undo = null, duration = 6000 } = {}) {
  const prev = document.querySelector("[data-hutch-toast]");
  if (prev) prev.remove();
  const node = document.createElement("div");
  node.className = "hutch-toast";
  node.dataset.hutchToast = "true";
  node.setAttribute("role", "status");
  node.innerHTML = `${icon("check", "sm")}<span>${escapeHtml(message)}</span>${
    undo ? `<button class="text-link" type="button" data-toast-undo>Undo</button>` : ""
  }`;
  document.body.appendChild(node);
  const cleanup = () => node.remove();
  const timer = window.setTimeout(cleanup, duration);
  if (undo) {
    node.querySelector("[data-toast-undo]")?.addEventListener("click", () => {
      window.clearTimeout(timer);
      cleanup();
      undo();
    });
  }
  return cleanup;
}

export function openTalkModal({ state, onSend }) {
  const existing = document.querySelector("[data-talk-dialog]");
  if (existing) existing.remove();
  const dialog = document.createElement("dialog");
  dialog.className = "talk-dialog";
  dialog.dataset.talkDialog = "true";
  const SpeechRec = window.SpeechRecognition || window.webkitSpeechRecognition;
  const strictOffline = state.preferences?.models?.run_mode === "strict_offline";
  let transcript = "";
  let listening = false;
  let recognition = null;
  let errorMsg = !SpeechRec
    ? "Live speech recognition is not supported by this system webview. Type your message below or use your OS dictation key."
    : "";

  const draw = () => {
    const statusNote = strictOffline
      ? "Strict offline mode active — voice transcription stays local only."
      : state.route?.name === "private"
        ? "Private chat — nothing here is saved."
        : "Voice never approves an action. Approvals still require your click or confirmation.";
    dialog.innerHTML = `<div class="talk-shell">
      <header class="talk-head">
        <h2>Talk with ${escapeHtml(state.assistants?.[0]?.name || "Hutch")}</h2>
        <button class="icon-button" type="button" data-talk-close aria-label="Close">✕</button>
      </header>
      <p class="talk-rule">${icon("shield", "xs")} ${escapeHtml(statusNote)}</p>
      ${errorMsg ? `<p class="talk-note">${escapeHtml(errorMsg)}</p>` : ""}
      <textarea class="talk-transcript" rows="4" placeholder="Speak or type here…" data-talk-text>${escapeHtml(transcript)}</textarea>
      <footer class="talk-foot">
        ${
          SpeechRec
            ? `<button class="row-action" type="button" data-talk-toggle>${icon(listening ? "micOff" : "mic", "sm")} ${listening ? "Stop listening" : "Start listening"}</button>`
            : ""
        }
        <span class="spacer"></span>
        <button class="row-action" type="button" data-talk-close>Cancel</button>
        <hutch-button kind="primary" size="md" data-talk-send>Send to chat</hutch-button>
      </footer>
    </div>`;
  };

  const stopRec = () => {
    if (recognition) {
      try { recognition.stop(); } catch { /* ignore */ }
      recognition = null;
    }
    listening = false;
  };

  dialog.addEventListener("input", (event) => {
    if (event.target?.dataset?.talkText !== undefined) transcript = event.target.value;
  });

  dialog.addEventListener("click", (event) => {
    if (event.target?.closest?.("[data-talk-close]") || event.target === dialog) {
      stopRec();
      dialog.close();
      dialog.remove();
      return;
    }
    if (event.target?.closest?.("[data-talk-toggle]") && SpeechRec) {
      if (listening) {
        stopRec();
        draw();
        return;
      }
      try {
        recognition = new SpeechRec();
        recognition.continuous = true;
        recognition.interimResults = true;
        recognition.onresult = (e) => {
          transcript = Array.from(e.results).map((r) => r[0].transcript).join(" ");
          const area = dialog.querySelector("[data-talk-text]");
          if (area) area.value = transcript;
        };
        recognition.onerror = (e) => {
          errorMsg = `Microphone error: ${e.error}`;
          listening = false;
          draw();
        };
        recognition.start();
        listening = true;
        draw();
      } catch (err) {
        errorMsg = err?.message || "Could not start microphone.";
        draw();
      }
      return;
    }
    if (event.target?.closest?.("[data-talk-send]")) {
      const text = (dialog.querySelector("[data-talk-text]")?.value || transcript).trim();
      stopRec();
      dialog.close();
      dialog.remove();
      if (text) onSend(text);
    }
  });

  draw();
  document.body.appendChild(dialog);
  dialog.showModal();
}
