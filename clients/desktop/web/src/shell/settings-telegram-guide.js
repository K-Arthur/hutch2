import { escapeHtml } from "./util.js";
import { api } from "./state.js";

// Guided Telegram setup (Figma AL08). It saves the same channel settings as
// before; the numeric account ID comes from the hello the person sends their
// new bot, and the technical fields sit under Advanced.

function step(number, title, note, extra = "") {
  return `<li class="tg-step">
    <span class="tg-step-number" aria-hidden="true">${number}</span>
    <div class="tg-step-text">
      <strong>${escapeHtml(title)}</strong>
      <span class="tg-step-note">${escapeHtml(note)}</span>
      ${extra}
    </div>
  </li>`;
}

export function renderTelegramGuide(cur) {
  const saved = cur.token_in_keychain;
  const paired = cur.paired_user_id
    ? `Paired with Telegram account ${cur.paired_user_id}${cur.chat_id ? ` in chat ${cur.chat_id}` : ""}.`
    : "";
  const alerts = cur.approval_alerts !== false;
  return `<div class="modal-card modal-card--wide" role="dialog" aria-modal="true" aria-labelledby="tg-guide-title">
    <div class="modal-head">
      <h2 class="modal-title" id="tg-guide-title">Talk to Hutch from Telegram</h2>
      <button type="button" class="modal-close" data-close-modal aria-label="Close">×</button>
    </div>
    <form class="modal-body" data-channel-form>
      <p class="modal-note">Message Hutch from your phone when you're away from this computer. Takes about three minutes.</p>
      <ol class="tg-steps">
        ${step(1, "Open Telegram and find @BotFather", "BotFather is Telegram's own tool for making a bot. Your bot is private to you.", '<hutch-button size="sm" kind="secondary" data-tg-open>Open Telegram</hutch-button>')}
        ${step(2, "Send /newbot and pick a name", "For example \"Sam's Hutch\". BotFather then sends you a long code.")}
        ${step(
          3,
          "Paste the code here",
          "Hutch keeps it in this computer's password store, never in a file.",
          `<input class="tg-input" type="password" name="token" autocomplete="off" spellcheck="false" aria-label="Bot code from BotFather" placeholder="${
            saved ? "Saved. Paste it again only to change it" : "1234567890:AAH…"
          }">`,
        )}
        ${step(
          4,
          "Say hello to your bot",
          "Open your new bot in Telegram, send hello in a private chat, then press Find me. Hutch pairs your account and that private chat only.",
          `<span class="tg-find"><hutch-button size="sm" kind="secondary" data-tg-find>Find me</hutch-button><span data-tg-found role="status">${escapeHtml(paired)}</span></span>`,
        )}
      </ol>
      <p class="modal-note tg-safety">Approval buttons in your paired private chat approve one time only. Typed replies can never approve; lasting permissions stay on this computer or your paired phone. Telegram carries these messages on its own servers.</p>
      <details class="tg-advanced">
        <summary>Advanced</summary>
        <label class="modal-field modal-check"><input type="checkbox" name="enabled"${cur.enabled === false ? "" : " checked"}><span>Telegram is on</span></label>
        <label class="modal-field modal-check"><input type="checkbox" name="approval_alerts"${alerts ? " checked" : ""}><span>Send one-time approval buttons to the paired private chat</span></label>
        <label class="modal-field"><span>Paired Telegram user ID (numeric)</span>
          <input type="text" name="paired_user_id" value="${escapeHtml(cur.paired_user_id || "")}" inputmode="numeric"></label>
        <label class="modal-field"><span>Authorized private chat ID (numeric)</span>
          <input type="text" name="chat_id" value="${escapeHtml(cur.chat_id || "")}" inputmode="numeric"></label>
        <label class="modal-field"><span>Telegram API base URL</span>
          <input type="text" name="api_base_url" value="${escapeHtml(cur.api_base_url || "https://api.telegram.org")}" spellcheck="false"></label>
        <small>Keychain reference: <code>${escapeHtml(cur.credential_ref || "keychain:hutch/telegram/bot-token")}</code></small>
      </details>
      <p class="modal-note">Hutch starts answering in Telegram the next time it starts.</p>
      <p class="modal-error" data-modal-err hidden></p>
      <div class="modal-foot">
        <span class="tg-foot-note">WhatsApp isn't offered yet.</span>
        <hutch-button size="sm" kind="ghost" data-close-modal>Cancel</hutch-button>
        <hutch-button size="sm" kind="primary" data-save-channel>Done</hutch-button>
      </div>
    </form>
  </div>`;
}

function payload(form) {
  const text = (name) => String(new FormData(form).get(name) || "").trim();
  return {
    kind: "telegram",
    enabled: Boolean(form.elements.enabled?.checked),
    paired_user_id: text("paired_user_id"),
    chat_id: text("chat_id"),
    approval_alerts: Boolean(form.elements.approval_alerts?.checked),
    token: text("token"),
    api_base_url: text("api_base_url"),
  };
}

function showError(errEl, error) {
  errEl.hidden = false;
  errEl.textContent = error?.message || String(error);
}

async function findMe(form, host, errEl) {
  const token = String(new FormData(form).get("token") || "").trim();
  if (!token) {
    showError(errEl, new Error("Paste the code from BotFather first, so Hutch can read your bot's messages."));
    return;
  }
  errEl.hidden = true;
  const found = host.querySelector("[data-tg-found]");
  try {
    const sender = await api.telegramFindSender(token);
    form.elements.paired_user_id.value = sender.user_id;
    if (form.elements.chat_id && sender.chat_id) {
      form.elements.chat_id.value = sender.chat_id;
    }
    found.textContent = `Found ${sender.name || "your account"} and paired its private chat. Press Done to finish.`;
  } catch (error) {
    showError(errEl, error);
  }
}

export function openTelegramGuide(channels, { onSaved }) {
  document.getElementById("settings-modal-host")?.remove();
  const host = document.createElement("div");
  host.id = "settings-modal-host";
  host.className = "modal-backdrop";
  host.innerHTML = renderTelegramGuide(channels?.telegram || {});
  document.body.appendChild(host);
  const form = host.querySelector("[data-channel-form]");
  const errEl = host.querySelector("[data-modal-err]");
  host.addEventListener("click", async (event) => {
    if (event.target === host || event.target.closest("[data-close-modal]")) {
      host.remove();
      return;
    }
    if (event.target.closest("[data-tg-open]")) {
      api.onboardingOpenSite("botfather").catch((error) => showError(errEl, error));
      return;
    }
    if (event.target.closest("[data-tg-find]")) {
      await findMe(form, host, errEl);
      return;
    }
    if (!event.target.closest("[data-save-channel]")) return;
    if (!form.elements.paired_user_id.value.trim()) {
      showError(errEl, new Error("Say hello to your bot and press Find me first, so Hutch knows which Telegram account is yours."));
      return;
    }
    if (form.elements.approval_alerts?.checked && !form.elements.chat_id.value.trim()) {
      showError(errEl, new Error("Press Find me in your bot's private chat first, so Hutch knows which chat may receive approval buttons."));
      return;
    }
    try {
      await api.channelSave(payload(form));
      host.remove();
      onSaved?.();
    } catch (error) {
      showError(errEl, error);
    }
  });
}
