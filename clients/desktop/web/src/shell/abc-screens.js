// Loads the data for the agents, conversations and bots screens.
import { abcClient, problemText } from "./abc-api.js";

const MAX_MESSAGES = 1000;

async function safe(promise, fallback) {
  try {
    return { value: await promise, error: null };
  } catch (error) {
    return { value: fallback, error: problemText(error) };
  }
}

async function allMessages(client, id) {
  const items = [];
  let after = 0;
  while (items.length < MAX_MESSAGES) {
    const page = await client.messages(id, after, 200);
    items.push(...(page.items || []));
    if (page.next_after === null || page.next_after === undefined) break;
    after = page.next_after;
  }
  return items;
}

export async function loadAbcScreen(route, api) {
  const client = abcClient(api);
  switch (route.name) {
    case "agents": {
      const { renderAgents } = await import("./views/agents.js");
      const [agents, templates] = await Promise.all([safe(client.agents(), []), safe(client.templates(), [])]);
      return { data: { agents: agents.value, templates: templates.value }, html: renderAgents(agents.value, templates.value, agents.error) };
    }
    case "agent": {
      const { renderAgent } = await import("./views/agent.js");
      const [agent, agents] = await Promise.all([client.agent(route.id), safe(client.agents(), [])]);
      const tab = route.query.get("tab") || "overview";
      const computer = tab === "computer"
        ? await (await import("./computer-load.js")).loadComputerAccess(api, agent, (await import("./views/agent.js")).agentEditable(agent))
        : "";
      return { data: { agent, agents: agents.value }, html: renderAgent(agent, agents.value, tab, null, computer) };
    }
    case "conversations": {
      const { renderConversations } = await import("./views/conversations.js");
      const [list, agents] = await Promise.all([safe(client.conversations("limit=50"), { items: [] }), safe(client.agents(), [])]);
      return { data: { list: list.value, agents: agents.value }, html: renderConversations(list.value, agents.value, list.error) };
    }
    case "conversation": {
      const { renderConversation } = await import("./views/conversation.js");
      const [conversation, messages, agents] = await Promise.all([
        client.conversation(route.id),
        safe(allMessages(client, route.id), []),
        safe(client.agents(), []),
      ]);
      return {
        data: { conversation, messages: messages.value, agents: agents.value },
        html: renderConversation(conversation, messages.value, agents.value, messages.error),
      };
    }
    case "bots": {
      const { renderBots } = await import("./views/bots.js");
      const [list, agents] = await Promise.all([safe(client.packages(), { packages: [] }), safe(client.agents(), [])]);
      return { data: { list: list.value, agents: agents.value }, html: renderBots(list.value, list.error) };
    }
    default:
      return null;
  }
}

export const ABC_ROUTES = new Set(["agents", "agent", "conversations", "conversation", "bots"]);
