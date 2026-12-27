// A group's members panel, archive and restore, and handing off a job
// (Figma T01, S05). Changes go to the participant and conversation routes.
import { newKey, problemText } from "./abc-api.js";
import { openDialog } from "./abc-dialog.js";
import { escapeHtml as esc } from "./util.js";

function report(main, error) {
  const slot = main.querySelector("[data-composer-error]") || main.querySelector("[data-connection-note]");
  if (slot) slot.textContent = problemText(error);
}

async function act(main, ctx, work) {
  try {
    await work();
    await ctx.refreshRoute();
  } catch (error) {
    report(main, error);
  }
}

function bindRoster(main, ctx, client, conversation) {
  const id = conversation.id;
  main.querySelectorAll("[data-member-remove]").forEach((button) => button.addEventListener("click", () =>
    act(main, ctx, () => client.removeMember(id, button.dataset.memberRemove, newKey("leave")))));
  main.querySelectorAll("[data-member-lead]").forEach((button) => button.addEventListener("click", () =>
    act(main, ctx, () => client.patchConversation(id, { lead_agent_id: button.dataset.memberLead }, newKey("lead")))));
  main.querySelector("[data-member-add]")?.addEventListener("submit", (event) => {
    event.preventDefault();
    const agentId = new FormData(event.target).get("agent_id");
    act(main, ctx, () => client.addMember(id, agentId, newKey("join")));
  });
  main.querySelectorAll("[data-mention-rule]").forEach((radio) => radio.addEventListener("change", () =>
    act(main, ctx, () => client.patchConversation(id, { mention_rule: radio.value }, newKey("rule")))));
}

function handoffBody(conversation, agents, messages) {
  const options = agents.filter((agent) => agent.state !== "archived" && agent.configured !== false)
    .map((agent) => `<option value="${esc(agent.id)}">${esc(agent.name)}</option>`).join("");
  const items = messages.filter((message) => message.author?.kind !== "hutch").slice(-20)
    .map((message) => `<label class="abc-check"><input type="checkbox" name="item_ids" value="${esc(message.id)}"> ${esc(message.text.slice(0, 90))}</label>`).join("");
  return `<form class="abc-form" data-handoff-form>
    <p class="abc-note">This starts a job conversation linked to "${esc(conversation.title)}". Only the messages you tick travel with it.</p>
    <label class="abc-field"><span>Hand to</span><select name="agent_id">${options}</select></label>
    <label class="abc-field"><span>The task</span><textarea name="task" rows="4" required maxlength="4096"></textarea></label>
    <fieldset class="abc-checks"><legend>Carry these messages (up to 20)</legend>${items || '<p class="abc-note">No messages to carry yet.</p>'}</fieldset>
  </form>`;
}

function bindHandoff(main, ctx, client, conversation) {
  main.querySelector('[data-action="conversation-handoff"]')?.addEventListener("click", () => {
    const key = newKey("handoff");
    openDialog({
      title: "Hand off a job",
      body: handoffBody(conversation, ctx.data.agents || [], ctx.data.messages || []),
      confirm: "Start the job",
      onConfirm: async (dialog) => {
        const form = dialog.querySelector("[data-handoff-form]");
        if (!form.reportValidity()) return false;
        const data = new FormData(form);
        try {
          const job = await client.handoff(conversation.id, { agent_id: data.get("agent_id"), task: data.get("task"), item_ids: data.getAll("item_ids") }, key);
          const target = job.conversation?.id || job.id;
          if (target) ctx.navigate(`#/conversations/${encodeURIComponent(target)}`);
          return true;
        } catch (error) {
          const wrapped = new Error(problemText(error));
          wrapped.userText = wrapped.message;
          throw wrapped;
        }
      },
    });
  });
}

export function bindMembers(main, ctx, client, conversation) {
  bindRoster(main, ctx, client, conversation);
  bindHandoff(main, ctx, client, conversation);
  main.querySelector('[data-action="conversation-archive"]')?.addEventListener("click", () =>
    act(main, ctx, () => client.patchConversation(conversation.id, { archived: !conversation.archived }, newKey("archive"))));
  main.querySelector('[data-action="conversation-restore"]')?.addEventListener("click", () =>
    act(main, ctx, () => client.patchConversation(conversation.id, { archived: false }, newKey("restore"))));
}
