function closeModal() {
  document.querySelector("[data-creator-acct-modal]")?.remove();
}

function openConnectModal(ctx) {
  closeModal();
  const host = document.createElement("div");
  host.className = "modal-backdrop";
  host.dataset.creatorAcctModal = "true";
  host.innerHTML = `<div class="modal-card modal-card--wide" role="dialog" aria-modal="true" aria-label="Connect social account">
    <div class="modal-head">
      <h2 class="modal-title">Connect social account</h2>
      <button type="button" class="modal-close" data-close aria-label="Close">×</button>
    </div>
    <form class="modal-body" data-form>
      <label class="modal-field"><span>Platform</span>
        <select name="platform">
          <option value="youtube">YouTube</option>
          <option value="instagram">Instagram</option>
          <option value="tiktok">TikTok</option>
          <option value="x">X</option>
          <option value="linkedin">LinkedIn</option>
          <option value="bluesky">Bluesky</option>
        </select>
      </label>
      <label class="modal-field"><span>Account id</span><input type="text" name="account_id" required placeholder="acct_yt_1"></label>
      <label class="modal-field"><span>Label</span><input type="text" name="label" placeholder="Main channel"></label>
      <label class="modal-field"><span>Handle</span><input type="text" name="handle" placeholder="@hutchstudio"></label>
      <label class="modal-field"><span>Access token (stored only in OS keychain)</span><input type="password" name="access_token" autocomplete="off" spellcheck="false"></label>
      <label class="modal-field"><span>Refresh token (optional)</span><input type="password" name="refresh_token" autocomplete="off" spellcheck="false"></label>
      <p class="modal-error" data-error hidden></p>
      <div class="modal-foot">
        <hutch-button kind="ghost" size="sm" type="button" data-close>Cancel</hutch-button>
        <hutch-button kind="primary" size="sm" type="submit">Save account</hutch-button>
      </div>
    </form>
  </div>`;
  document.body.appendChild(host);
  host.addEventListener("keydown", (event) => {
    if (event.key === "Escape") { event.preventDefault(); closeModal(); }
  });
  host.addEventListener("click", (event) => {
    if (event.target === host || event.target.closest?.("[data-close]")) closeModal();
  });
  host.querySelector("[data-form]")?.addEventListener("submit", async (event) => {
    event.preventDefault();
    const fd = new FormData(event.target);
    const errEl = host.querySelector("[data-error]");
    const payload = {
      platform: String(fd.get("platform") || "youtube"),
      account_id: String(fd.get("account_id") || "").trim(),
      label: String(fd.get("label") || "").trim() || undefined,
      handle: String(fd.get("handle") || "").trim() || undefined,
    };
    const access = String(fd.get("access_token") || "").trim();
    const refresh = String(fd.get("refresh_token") || "").trim();
    if (access) payload.tokens = { access_token: access, refresh_token: refresh || undefined, expires_in: 3600 };
    try {
      await ctx.api.studioAccountConnect(payload);
      closeModal();
      const ui = (ctx.state.settingsUi ||= {});
      ui.creator = { notice: `Connected ${payload.account_id} (${payload.platform}).` };
      await ctx.refreshRoute();
    } catch (error) {
      if (errEl) { errEl.hidden = false; errEl.textContent = error?.message || String(error); }
    }
  });
}

export function bindCreatorSettings(main, ctx) {
  const root = main.querySelector("[data-creator-settings]");
  if (!root) return;
  root.addEventListener("click", async (event) => {
    const path = event.composedPath();
    const connect = path.find((n) => n?.dataset?.creatorAccountConnect !== undefined);
    if (connect) {
      openConnectModal(ctx);
      return;
    }
    const refresh = path.find((n) => n?.dataset?.creatorAccountRefresh);
    if (refresh) {
      const id = refresh.dataset.creatorAccountRefresh;
      const ui = (ctx.state.settingsUi ||= {});
      try {
        await ctx.api.studioAccountRefresh(id);
        ui.creator = { notice: `Checked and refreshed token health for ${id}.` };
      } catch (error) {
        ui.creator = { notice: `Refresh failed for ${id}: ${error?.message || String(error)}` };
      }
      await ctx.refreshRoute();
      return;
    }
    const disconnect = path.find((n) => n?.dataset?.creatorAccountDisconnect);
    if (disconnect) {
      const id = disconnect.dataset.creatorAccountDisconnect;
      const ui = (ctx.state.settingsUi ||= {});
      try {
        await ctx.api.studioAccountRemove(id);
        ui.creator = { notice: `Disconnected ${id} and removed stored tokens.` };
      } catch (error) {
        ui.creator = { notice: `Disconnect failed for ${id}: ${error?.message || String(error)}` };
      }
      await ctx.refreshRoute();
    }
  });
}
