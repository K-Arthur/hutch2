// Bindings for the Agents directory and one agent's screen.
import { abcClient, newKey, problemText } from "./abc-api.js";
import { openDialog } from "./abc-dialog.js";
import { escapeHtml as esc } from "./util.js";
import { renderAgentGrid } from "./views/agents.js";

function fail(error) {
  const wrapped = new Error(problemText(error));
  wrapped.userText = problemText(error);
  return wrapped;
}

export function bindAgents(main, ctx) {
  const client = abcClient(ctx.api);
  const grid = main.querySelector("[data-agent-grid]");
  let filter = "all";
  let query = "";
  const redraw = () => {
    if (grid) grid.innerHTML = renderAgentGrid(ctx.data.agents || [], filter, query);
  };
  main.querySelectorAll("[data-agent-filter]").forEach((button) => button.addEventListener("click", () => {
    filter = button.dataset.agentFilter;
    main.querySelectorAll("[data-agent-filter]").forEach((item) => item.setAttribute("aria-pressed", String(item === button)));
    redraw();
  }));
  main.querySelector("[data-agent-search]")?.addEventListener("input", (event) => {
    query = event.target.value.trim();
    redraw();
  });
  main.querySelectorAll('[data-action="agent-from-template"]').forEach((button) => button.addEventListener("click", async () => {
    try {
      const view = await client.createAgent({ template_id: button.dataset.templateId }, newKey("template"));
      ctx.navigate(`#/agents/${encodeURIComponent(view.id)}`);
    } catch (error) {
      ctx.showError(fail(error));
    }
  }));
}

export function openNewAgent(ctx, client = abcClient(ctx.api)) {
  const key = newKey("agent");
  const body = `<form class="abc-form" data-new-agent>
    <label class="abc-field"><span>Id</span><input name="id" required pattern="[A-Za-z0-9][A-Za-z0-9_-]*" maxlength="48" placeholder="travel"></label>
    <label class="abc-field"><span>Name</span><input name="name" required maxlength="80"></label>
    <label class="abc-field"><span>What it does</span><input name="job_description" required maxlength="200"></label>
    <label class="abc-field"><span>Instructions</span><textarea name="persona" rows="5"></textarea></label>
    <label class="abc-field"><span>Workspace folder</span><input name="workspace" required placeholder="The folder it may read and change"></label>
    <hutch-button kind="secondary" size="sm" data-choose-workspace>Choose folder</hutch-button>
    <p class="abc-note">It starts with no tools and empty memory. Add tools on its Tools tab.</p>
  </form>`;
  const card = openDialog({
    title: "New agent",
    body,
    confirm: "Create agent",
    onConfirm: async (dialog) => {
      const form = dialog.querySelector("[data-new-agent]");
      if (!form.reportValidity()) return false;
      const data = Object.fromEntries(new FormData(form));
      const payload = { ...data, face: "capsule", tools: [], schedule: { kind: "manual" } };
      try {
        const view = await client.createAgent(payload, key);
        ctx.navigate(`#/agents/${encodeURIComponent(view.id)}`);
        return true;
      } catch (error) {
        throw fail(error);
      }
    },
  });
  card.querySelector("[data-choose-workspace]")?.addEventListener("click", async () => {
    try {
      const picked = await ctx.api.chooseWorkspace();
      const path = typeof picked === "string" ? picked : picked?.path;
      if (path) card.querySelector('input[name="workspace"]').value = path;
    } catch (error) {
      ctx.showError(error);
    }
  });
}

function showAgentError(main, error) {
  const slot = main.querySelector("[data-agent-error]");
  if (slot) {
    slot.className = "abc-banner abc-banner--error";
    slot.textContent = problemText(error);
  }
}

async function patch(main, ctx, client, body) {
  try {
    await client.patchAgent(main.querySelector("[data-agent-id]").dataset.agentId, body, newKey("patch"));
    await ctx.refreshRoute();
  } catch (error) {
    showAgentError(main, error);
  }
}

function bindForms(main, ctx, client, agent) {
  const instructions = main.querySelector('[data-agent-form="instructions"]');
  instructions?.addEventListener("input", () => {
    instructions.querySelector("[data-unsaved]")?.removeAttribute("hidden");
  });
  instructions?.addEventListener("submit", (event) => {
    event.preventDefault();
    const data = Object.fromEntries(new FormData(instructions));
    patch(main, ctx, client, data);
  });
  main.querySelector('[data-agent-form="add-tool"]')?.addEventListener("submit", (event) => {
    event.preventDefault();
    const tool = new FormData(event.target).get("tool").trim();
    if (tool && !(agent.tools || []).includes(tool)) patch(main, ctx, client, { tools: [...(agent.tools || []), tool] });
  });
  main.querySelectorAll("[data-remove-tool]").forEach((button) => button.addEventListener("click", () => {
    patch(main, ctx, client, { tools: (agent.tools || []).filter((tool) => tool !== button.dataset.removeTool) });
  }));
  const delegates = main.querySelector('[data-agent-form="delegates"]');
  delegates?.addEventListener("submit", (event) => {
    event.preventDefault();
    const chosen = new FormData(delegates).getAll("delegates");
    if (chosen.length > 3) return showAgentError(main, { message: "An agent can delegate to at most 3 others." });
    patch(main, ctx, client, { delegates: chosen });
  });
  main.querySelector('[data-action="agent-pause"]')?.addEventListener("click", (event) => {
    patch(main, ctx, client, { paused: event.currentTarget.dataset.paused === "true" });
  });
}

function bindLifecycle(main, ctx, client, agent) {
  main.querySelector('[data-action="agent-duplicate"]')?.addEventListener("click", () => {
    const key = newKey("clone");
    openDialog({
      title: `Duplicate ${agent.name}`,
      body: `<p>The copy gets the same instructions, tools, schedule and model. It starts with empty memory, shares memory with nobody and gets its own new folder. A copy with a schedule starts paused.</p>
        <form class="abc-form" data-clone><label class="abc-field"><span>New id</span><input name="id" required pattern="[A-Za-z0-9][A-Za-z0-9_-]*" value="${esc(`${agent.id}-copy`)}"></label>
        <label class="abc-field"><span>Name</span><input name="name" value="${esc(`${agent.name} copy`)}"></label></form>`,
      confirm: "Duplicate",
      onConfirm: async (dialog) => {
        const form = dialog.querySelector("[data-clone]");
        if (!form.reportValidity()) return false;
        try {
          const view = await client.cloneAgent(agent.id, Object.fromEntries(new FormData(form)), key);
          ctx.navigate(`#/agents/${encodeURIComponent(view.id)}`);
          return true;
        } catch (error) {
          throw fail(error);
        }
      },
    });
  });
  main.querySelector('[data-action="agent-archive"]')?.addEventListener("click", () => openDialog({
    title: `Archive ${agent.name}?`,
    body: "<p>It stops now: a turn it is answering is cancelled, it gets no new messages, and its schedule and triggers are skipped. Its instructions, memory and messages stay, and you can restore it.</p>",
    confirm: "Archive",
    danger: true,
    onConfirm: async () => patch(main, ctx, client, { state: "archived" }),
  }));
  main.querySelector('[data-action="agent-restore"]')?.addEventListener("click", () => patch(main, ctx, client, { state: "active" }));
  main.querySelector('[data-action="agent-start-chat"]')?.addEventListener("click", async () => {
    try {
      const created = await client.createConversation({ kind: "dm", agent_id: agent.id, title: `Chat with ${agent.name}` }, newKey("dm"));
      ctx.navigate(`#/conversations/${encodeURIComponent(created.id)}`);
    } catch (error) {
      showAgentError(main, error);
    }
  });
}

export function bindAgent(main, ctx) {
  const agent = ctx.data?.agent;
  if (!agent) return;
  const client = abcClient(ctx.api);
  bindForms(main, ctx, client, agent);
  bindLifecycle(main, ctx, client, agent);
  if (main.querySelector("[data-computer-access]")) {
    import("./computer-load.js")
      .then((module) => module.bindComputerAccess(main, ctx, agent))
      .catch((error) => ctx.showError?.(error));
  }
}
