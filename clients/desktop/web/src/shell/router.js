export function parseHash(hash = window.location.hash) {
  const raw = String(hash || "").replace(/^#/, "");
  const [pathPart, queryPart] = raw.split("?");
  const segments = pathPart.split("/").filter(Boolean);
  const query = new URLSearchParams(queryPart || "");
  if (segments.length === 0) return { name: "chat", id: "main", query };
  const [head, ...rest] = segments;
  switch (head) {
    case "chat":
      return { name: "chat", id: rest[0] || "main", query };
    case "private":
      return { name: "private", query };
    case "code": {
      const [sub, second] = rest;
      if (!sub) return { name: "code", query };
      if (sub === "new") return { name: "code-new", query };
      if (sub === "engines") return { name: "code-engines", query };
      if (sub === "sessions") return second ? { name: "code-session", id: second, query } : { name: "code-sessions", query };
      return { name: "not-found", query };
    }
    case "feed":
      return rest[0] === "instructions"
        ? { name: "feed-instructions", query }
        : { name: "feed", query };
    case "approvals":
      return { name: "approvals", query };
    case "activity":
      return { name: "activity", query };
    case "runs":
      return rest[0] ? { name: "run", id: rest[0], query } : { name: "runs", query };
    case "assistants":
      return rest[0] ? { name: "assistant", id: rest[0], query } : { name: "assistants", query };
    case "agents":
      return rest[0] ? { name: "agent", id: rest[0], query } : { name: "agents", query };
    case "conversations":
      return rest[0] ? { name: "conversation", id: rest[0], query } : { name: "conversations", query };
    case "bots":
      return { name: "bots", query };
    case "addons":
      return { name: "addons", query };
    case "routines":
      return { name: "routines", query };
    case "studio":
      return { name: "studio", query };
    case "creator":
      return { name: "creator", id: rest[0] || "", query };
    case "files":
      return rest[0] ? { name: "file", id: rest[0], query } : { name: "files", query };
    case "memory":
      return rest[0] ? { name: "memory", id: rest[0], query } : { name: "not-found", query };
    case "search":
      return { name: "search", query };
    case "spend":
      return { name: "spend", query };
    case "source":
      return { name: "source", query };
    case "settings":
      return { name: "settings", tab: rest[0] || "general", query };
    case "gallery":
      return { name: "gallery", query };
    case "onboarding":
      return { name: "onboarding", query };
    default:
      return { name: "not-found", query };
  }
}

export function navigate(hash) {
  const target = hash.startsWith("#") ? hash : `#${hash}`;
  if (window.location.hash === target) {
    window.dispatchEvent(new HashChangeEvent("hashchange"));
    return;
  }
  window.location.hash = target;
}

export function navForRoute(route, priorNav) {
  if (route.name === "search") return priorNav || "";
  switch (route.name) {
    case "code":
    case "code-new":
    case "code-engines":
    case "code-sessions":
    case "code-session":
      return "code";
    case "feed":
    case "feed-instructions":
      return "feed";
    case "approvals":
      return "activity";
    case "activity":
    case "runs":
    case "run":
      return route.name === "activity" ? "activity" : "activity";
    case "assistants":
    case "assistant":
    case "addons":
    case "agents":
    case "agent":
      return "agents";
    case "conversations":
    case "conversation":
      return "conversations";
    case "bots":
      return "bots";
    case "routines":
    case "studio":
      return "routines";
    case "files":
    case "file":
    case "creator":
      return "files";
    case "spend":
    case "settings":
      return route.name;
    default:
      return "";
  }
}

export function routeLabel(route, data) {
  switch (route.name) {
    case "chat":
      return data?.chat?.summary?.title || (route.id === "main" ? "Hutch" : "Chat");
    case "private":
      return "Private chat, not saved";
    case "code":
      return "Code";
    case "code-new":
      return "New coding session";
    case "code-engines":
      return "Coding engines";
    case "code-sessions":
      return "Sessions & workspaces";
    case "code-session":
      return data?.session?.title || "Coding session";
    case "feed":
      return "Feed";
    case "feed-instructions":
      return "Feed instructions";
    case "approvals":
      return "Approvals";
    case "activity":
      return "Activity";
    case "runs":
    case "run":
      return "Receipts";
    case "assistants":
    case "assistant":
      return "Assistants";
    case "addons":
      return "Add-ons";
    case "agents":
      return "Agents";
    case "agent":
      return data?.agent?.name || "Agent";
    case "conversations":
      return "Conversations";
    case "conversation":
      return data?.conversation?.title || "Conversation";
    case "bots":
      return "Bots";
    case "routines":
      return "Routines";
    case "studio":
      return "Creator studio";
    case "creator":
      return "Video studio";
    case "files":
    case "file":
      return "Files";
    case "memory":
      return "Memory";
    case "search":
      return "Search";
    case "spend":
      return "Spend";
    case "source":
      return "Source record";
    case "settings":
      return "Settings";
    case "gallery":
      return "Design gallery";
    case "onboarding":
      return "Setup";
    default:
      return "Not found";
  }
}
