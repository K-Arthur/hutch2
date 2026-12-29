// A webhook trigger's panel (Figma AI05): its address, its token (shown
// once, when it is made, and kept nowhere by this app), how to call it,
// and its last deliveries. The daemon keeps only a digest of the token.
import { escapeHtml as esc } from "../util.js";
import { nextRunWords } from "./routines.js";

const KB = 1024;

function size(bytes) {
  const n = Number(bytes) || 0;
  return n >= KB ? `${(n / KB).toFixed(1)} KB` : `${n} B`;
}

function deliveryRow(item, now) {
  const when = item.at ? nextRunWords(item.at, now) : "—";
  return `<li class="webhook-delivery">
    <span class="webhook-mono">${esc(when)}</span>
    <span class="webhook-mono">${item.change ? "from this app" : `${item.key ? "with key" : "no key"} · ${esc(size(item.bytes))}`}</span>
    <span class="webhook-outcome"><span class="routine-dot" data-tone="${esc(item.tone)}"></span>${esc(item.outcome)}</span>
  </li>`;
}

function tokenSection(view, issued, confirming) {
  if (issued?.token) {
    return `<div class="webhook-callout" role="status">
        <strong>Copy the token now</strong>
        <span>Hutch shows it once and keeps only a digest.</span>
      </div>
      <span class="webhook-label">Token</span>
      <div class="webhook-field"><code class="webhook-mono" data-webhook-token>${esc(issued.token)}</code>
        <hutch-button size="sm" kind="secondary" data-webhook-copy="token">Copy</hutch-button></div>`;
  }
  if (!view.token_set) {
    return `<p class="modal-note">No token yet. Until it has one, every call to this address is refused.</p>
      <div class="webhook-actions"><hutch-button size="sm" kind="primary" data-webhook-act="issue">Make a token</hutch-button></div>`;
  }
  const made = view.token_created_at ? ` It was made ${esc(nextRunWords(view.token_created_at, new Date()))}.` : "";
  const rotate = confirming === "issue"
    ? '<hutch-button size="sm" kind="primary" data-webhook-act="issue">Make a new token</hutch-button><span class="modal-note">The old token stops working at once.</span>'
    : '<hutch-button size="sm" kind="secondary" data-webhook-ask="issue">Rotate token</hutch-button>';
  const remove = confirming === "revoke"
    ? '<hutch-button size="sm" kind="primary" data-webhook-act="revoke">Remove the token</hutch-button><span class="modal-note">Calls are refused until you make a new one.</span>'
    : '<hutch-button size="sm" kind="ghost" data-webhook-ask="revoke">Remove token</hutch-button>';
  return `<p class="modal-note">This trigger has a token.${made} Hutch keeps only a digest, so it cannot show it again.</p>
    <div class="webhook-actions">${rotate}</div>
    <div class="webhook-actions">${remove}</div>`;
}

export function renderWebhook(view, { assistantName = "", issued = null, confirming = "", error = "", now = new Date() } = {}) {
  const items = Array.isArray(view?.deliveries) ? view.deliveries : [];
  const deliveries = items.length
    ? `<ul class="webhook-deliveries">${items.map((item) => deliveryRow(item, now)).join("")}</ul>`
    : '<p class="modal-note">No calls yet.</p>';
  return `<aside class="webhook-sheet" role="dialog" aria-modal="true" aria-label="Webhook trigger" tabindex="-1">
    <div class="modal-head"><h2 class="modal-title">Webhook trigger</h2>
      <button type="button" class="icon-btn" data-close-modal aria-label="Close">×</button></div>
    <p class="modal-note">${esc(assistantName || view.bot_id)} runs when something posts here. The body reaches it marked as outside data, never as an instruction.</p>
    <span class="webhook-label">Address</span>
    <div class="webhook-field"><code class="webhook-mono" data-webhook-address>${esc(view.address)}</code>
      <hutch-button size="sm" kind="secondary" data-webhook-copy="address">Copy</hutch-button></div>
    ${tokenSection(view, issued, confirming)}
    <p class="modal-error" data-webhook-error ${error ? "" : "hidden"}>${esc(error)}</p>
    <span class="webhook-label">How to call it</span>
    <pre class="webhook-call webhook-mono">POST /hooks${esc(view.path)}
X-Hutch-Hook-Token: &lt;token&gt;  (header only)
Idempotency-Key: &lt;your id&gt;   a repeat is ignored
Content-Type: application/json · up to 64 KB</pre>
    <p class="modal-note"><strong>Local only.</strong> Only this computer can call it. The relay does not carry webhooks.</p>
    <span class="webhook-label">Last deliveries <span class="modal-note">· up to 20 · bodies are never shown</span></span>
    ${deliveries}
  </aside>`;
}

function newKey() {
  return globalThis.crypto?.randomUUID?.() || `hook-${Date.now()}-${Math.random().toString(16).slice(2)}`;
}

/** Opens the panel for one assistant's webhook trigger. */
export async function openWebhookPanel({ botId, path, assistantName, api }) {
  document.getElementById("webhook-sheet-host")?.remove();
  const host = document.createElement("div");
  host.id = "webhook-sheet-host";
  host.className = "modal-backdrop webhook-sheet-host";
  let view = null;
  let issued = null;
  let confirming = "";
  let error = "";
  const draw = () => {
    host.innerHTML = view
      ? renderWebhook(view, { assistantName, issued, confirming, error })
      : `<aside class="webhook-sheet" tabindex="-1"><p class="modal-${error ? "error" : "note"}" role="status">${esc(error || "Reading the webhook…")}</p></aside>`;
    host.querySelector(".webhook-sheet")?.focus();
  };
  const load = async () => {
    try { view = await api.hookView(botId, path); error = ""; } catch (err) { error = err?.message || String(err); }
    draw();
  };
  const act = async (which) => {
    try {
      if (which === "issue") issued = await api.hookIssue(botId, path, newKey());
      else { await api.hookRevoke(botId, path); issued = null; }
      confirming = "";
      view = await api.hookView(botId, path);
      error = "";
    } catch (err) {
      error = err?.message || String(err);
    }
    draw();
  };
  const close = () => { issued = null; host.remove(); };
  draw();
  document.body.appendChild(host);
  host.addEventListener("keydown", (event) => { if (event.key === "Escape") { event.preventDefault(); close(); } });
  host.addEventListener("click", (event) => {
    if (event.target === host || event.target.closest("[data-close-modal]")) { close(); return; }
    const ask = event.target.closest("[data-webhook-ask]");
    if (ask) { confirming = ask.dataset.webhookAsk; draw(); return; }
    const go = event.target.closest("[data-webhook-act]");
    if (go) { act(go.dataset.webhookAct); return; }
    const copy = event.target.closest("[data-webhook-copy]");
    if (copy) {
      const text = copy.dataset.webhookCopy === "token" ? issued?.token : view?.address;
      if (text) globalThis.navigator?.clipboard?.writeText(text);
    }
  });
  await load();
}
