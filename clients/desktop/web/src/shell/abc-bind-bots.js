// Bindings for the Bots screen: install a file after review, accept an
// offered update, remove a bot, and export agents as a signed file.
import { abcClient, newKey, problemText } from "./abc-api.js";
import { openDialog } from "./abc-dialog.js";
import { escapeHtml as esc } from "./util.js";
import { reviewCanProceed, reviewConfirm, reviewDialogBody, reviewTitle, signatureFailedBody } from "./views/bots.js";

function fail(error) {
  const wrapped = new Error(problemText(error));
  wrapped.userText = wrapped.message;
  return wrapped;
}

const REFUSED = new Set(["invalid_signature", "invalid_package", "package_too_large"]);

export function showReview(ctx, client, pkg, review) {
  const key = newKey("install");
  openDialog({
    title: reviewTitle(review),
    body: reviewDialogBody(review),
    confirm: reviewCanProceed(review) ? reviewConfirm(review) : null,
    onConfirm: async () => {
      try {
        const result = await client.install(pkg, review.digest, key);
        if (result.status === "update_offered") {
          await client.applyUpdate(review.package_id, newKey("apply"));
        }
        await ctx.refreshRoute();
        return true;
      } catch (error) {
        throw fail(error);
      }
    },
  });
}

async function installFromFile(ctx, client) {
  let pkg;
  try {
    pkg = (await ctx.api.botPackageOpen()).package;
  } catch (error) {
    if (error?.code === "picker_failed" && /cancel/i.test(error.message || "")) return;
    return refused(error);
  }
  try {
    showReview(ctx, client, pkg, await client.review(pkg));
  } catch (error) {
    if (REFUSED.has(error?.code)) return refused(error);
    ctx.showError(fail(error));
  }
}

function refused(error) {
  openDialog({ title: "This bot can't be installed", body: signatureFailedBody(error), alert: true });
}

async function acceptUpdate(ctx, client, id) {
  const key = newKey("apply");
  openDialog({
    title: "Accept this update?",
    body: "<p>Agents from this bot take the new version's instructions, tools and schedule. They keep their folder, memory, triggers and model. Agents the new version no longer has are archived. If an agent now runs on a schedule, it is paused until you start it.</p>",
    confirm: "Accept update",
    onConfirm: async () => {
      try {
        await client.applyUpdate(id, key);
        await ctx.refreshRoute();
        return true;
      } catch (error) {
        throw fail(error);
      }
    },
  });
}

function removeBot(ctx, client, id) {
  const key = newKey("remove");
  openDialog({
    title: "Remove this bot?",
    body: "<p>Its agents are archived and stopped, and its conversation is archived. Their messages and memory stay, and you can restore each agent.</p>",
    confirm: "Remove",
    danger: true,
    onConfirm: async () => {
      try {
        await client.removePackage(id, key);
        await ctx.refreshRoute();
        return true;
      } catch (error) {
        throw fail(error);
      }
    },
  });
}

function exportForm(agents) {
  const active = agents.filter((agent) => agent.state !== "archived" && agent.configured !== false);
  const boxes = active.map((agent) => `<label class="abc-check"><input type="checkbox" name="agent_ids" value="${esc(agent.id)}"> ${esc(agent.name)}</label>`).join("");
  const options = active.map((agent) => `<option value="${esc(agent.id)}">${esc(agent.name)}</option>`).join("");
  return `<form class="abc-form" data-export-form>
    <label class="abc-field"><span>Bot id</span><input name="id" required pattern="[A-Za-z0-9][A-Za-z0-9_-]*" maxlength="48"></label>
    <label class="abc-field"><span>Name</span><input name="name" required maxlength="80"></label>
    <label class="abc-field"><span>Version</span><input name="version" required pattern="[0-9]+\\.[0-9]+\\.[0-9]+" value="1.0.0"></label>
    <fieldset class="abc-checks"><legend>Agents inside (up to 8)</legend>${boxes}</fieldset>
    <label class="abc-field"><span>Lead of the conversation it opens</span><select name="lead">${options}</select></label>
    <label class="abc-field"><span>Opening message</span><textarea name="opening_message" rows="3" maxlength="8192"></textarea></label>
    <p class="abc-note">The file carries each agent's name, job, instructions, tools and schedule. It never carries memory, folders, sign-ins, keys, messages or your rules. It is signed with your key, which stays in your keychain.</p>
  </form>`;
}

function exportBody(form) {
  const data = new FormData(form);
  const ids = data.getAll("agent_ids");
  const lead = data.get("lead");
  const all = ids.includes(lead) ? ids : [lead, ...ids];
  const members = all.filter((id) => id !== lead);
  return {
    id: data.get("id"),
    name: data.get("name"),
    version: data.get("version"),
    agent_ids: all,
    entry: {
      kind: members.length ? "group" : "dm",
      title: data.get("name"),
      lead,
      members,
      mention_rule: "lead",
      opening_message: String(data.get("opening_message") || "").trim() || null,
    },
  };
}

function newBot(ctx, client) {
  const key = newKey("export");
  openDialog({
    title: "New bot",
    body: exportForm(ctx.data.agents || []),
    confirm: "Export signed file",
    onConfirm: async (dialog) => {
      const form = dialog.querySelector("[data-export-form]");
      if (!form.reportValidity()) return false;
      try {
        const body = exportBody(form);
        const out = await client.exportPackage(body, key);
        await ctx.api.botPackageSave(body.id, out.package);
        return true;
      } catch (error) {
        throw fail(error);
      }
    },
  });
}

export function bindBots(main, ctx) {
  const client = abcClient(ctx.api);
  main.querySelectorAll('[data-action="bot-install-file"]').forEach((button) => button.addEventListener("click", () => installFromFile(ctx, client)));
  main.querySelectorAll('[data-action="bot-new"]').forEach((button) => button.addEventListener("click", () => newBot(ctx, client)));
  main.querySelectorAll('[data-action="bot-update"]').forEach((button) => button.addEventListener("click", () => acceptUpdate(ctx, client, button.dataset.packageId)));
  main.querySelectorAll('[data-action="bot-remove"]').forEach((button) => button.addEventListener("click", () => removeBot(ctx, client, button.dataset.packageId)));
}
