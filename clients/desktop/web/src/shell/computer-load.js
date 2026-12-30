// Loads and binds the computer use screens (views/computer.js). Every call
// goes through the app's narrow daemon bridge (commands_abc.rs), and every
// change carries an Idempotency-Key the daemon checks.
import { abcClient, newKey, problemText } from "./abc-api.js";
import { renderComputerAccess, renderScreen } from "./views/computer.js";
import { openDialog } from "./abc-dialog.js";

/** Settings > Computer use: the checks and the browsers open now. */
export async function loadComputerSettings(api) {
  const client = abcClient(api);
  try {
    const [diagnostics, sessions] = await Promise.all([client.computerDiagnostics(), client.computerSessions()]);
    return { diagnostics, sessions };
  } catch (error) {
    return { error: problemText(error) };
  }
}

const RECHECK_MS = 3000;

export function bindComputerSettings(main, ctx) {
  const client = abcClient(ctx.api);
  // A check still running is read again until it ends, while this tab shows.
  if (main.querySelector('[data-computer-state="checking"]')) {
    setTimeout(() => {
      if (main.querySelector('[data-computer-settings] [data-computer-state="checking"]')) ctx.refreshRoute();
    }, RECHECK_MS);
  }
  main.querySelector("[data-computer-refresh]")?.addEventListener("click", async () => {
    try { await client.computerRefresh(); } catch (error) { ctx.showError?.(problemText(error)); }
    await ctx.refreshRoute();
  });
  for (const button of main.querySelectorAll("[data-computer-stop]")) {
    button.addEventListener("click", async () => {
      try { await client.computerStop(button.dataset.computerStop); } catch (error) { ctx.showError?.(problemText(error)); }
      await ctx.refreshRoute();
    });
  }
}

/** The run page's browser steps, only for a run that used the browser. */
export async function screenSection(api, detail) {
  const calls = Array.isArray(detail?.tool_calls) ? detail.tool_calls : [];
  if (!calls.some((call) => String(call.tool_name || "").startsWith("hutch.computer_"))) return "";
  const id = detail?.run?.id || detail?.run?.run_id;
  if (!id) return "";
  try {
    return renderScreen(await abcClient(api).runScreen(id));
  } catch (error) {
    return `<p class="form-error" role="alert">Can't read this run's browser steps. ${problemText(error)}</p>`;
  }
}

/** Agent page > Computer access. */
export async function loadComputerAccess(api, agent, editable) {
  try {
    return renderComputerAccess(await abcClient(api).computerAccess(agent.id), agent, editable);
  } catch (error) {
    return `<p class="form-error" role="alert">Can't read computer access. ${problemText(error)}</p>`;
  }
}

export function bindComputerAccess(main, ctx, agent) {
  const client = abcClient(ctx.api);
  const panel = main.querySelector("[data-computer-access]");
  if (!panel) return;
  const failed = (error) => {
    const slot = main.querySelector("[data-agent-error]");
    if (slot) slot.textContent = problemText(error);
  };
  panel.querySelector("[data-computer-browser]:not([disabled])")?.addEventListener("click", async (event) => {
    const on = event.currentTarget.dataset.computerBrowser !== "true";
    try {
      await client.setComputerAccess(agent.id, { browser: on }, newKey("computer"));
      await ctx.refreshRoute();
    } catch (error) { failed(error); }
  });
  panel.querySelector("[data-computer-clear]:not([disabled])")?.addEventListener("click", () => {
    const key = newKey("clear-profile");
    openDialog({
      title: `Clear ${agent.name || agent.id}’s browser profile?`,
      body: "<p>This signs its browser out of every site and deletes its cookies and saved site data. Its files and memory stay.</p>",
      confirm: "Clear profile",
      danger: true,
      onConfirm: async () => {
        await client.clearBrowserProfile(agent.id, key);
        await ctx.refreshRoute();
        return true;
      },
    });
  });
  panel.querySelector("[data-computer-add-site]:not([disabled])")?.addEventListener("click", () => {
    const name = agent.name || agent.id;
    openDialog({
      title: `Add a site for ${name}`,
      body: `<form class="abc-form" data-add-site>
        <label class="abc-field"><span>Site</span><input name="value" required maxlength="253" placeholder="shop.example.com" autocomplete="off" spellcheck="false"></label>
        <label class="abc-check"><input type="checkbox" name="include_subdomains"> Also allow its subdomains</label>
        <p class="abc-note">It opens only if your policy’s domain allowlist also allows it. Any other site stays refused.</p>
      </form>`,
      confirm: "Add site",
      onConfirm: async (dialog) => {
        const form = dialog.querySelector("[data-add-site]");
        if (!form.reportValidity()) return false;
        const data = Object.fromEntries(new FormData(form));
        try {
          await client.addComputerSite(
            agent.id,
            { value: String(data.value || "").trim(), include_subdomains: data.include_subdomains === "on" },
            newKey("site"),
          );
          await ctx.refreshRoute();
          return true;
        } catch (error) {
          const wrapped = new Error(problemText(error));
          wrapped.userText = problemText(error);
          throw wrapped;
        }
      },
    });
  });
  for (const button of panel.querySelectorAll("[data-computer-remove]:not([disabled])")) {
    button.addEventListener("click", () => {
      const value = button.dataset.computerRemove;
      openDialog({
        title: `Remove ${value}?`,
        body: `<p>${agent.name || agent.id}’s browser will stop being able to open ${value}. Any page already open stays until its browser closes.</p>`,
        confirm: "Remove site",
        danger: true,
        onConfirm: async () => {
          try {
            await client.removeComputerSite(agent.id, { value }, newKey("site-remove"));
            await ctx.refreshRoute();
            return true;
          } catch (error) {
            const wrapped = new Error(problemText(error));
            wrapped.userText = problemText(error);
            throw wrapped;
          }
        },
      });
    });
  }
}
