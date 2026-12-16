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
    case "feed":
      return { name: "feed", query };
    case "approvals":
      return { name: "approvals", query };
    case "activity":
      return { name: "activity", query };
    case "runs":
      return rest[0] ? { name: "run", id: rest[0], query } : { name: "runs", query };
    case "assistants":
      return rest[0] ? { name: "assistant", id: rest[0], query } : { name: "assistants", query };
    case "routines":
      return { name: "routines", query };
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
      return { name: "settings", query };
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
    case "feed":
    case "approvals":
    case "activity":
    case "runs":
    case "run":
    case "assistants":
    case "assistant":
    case "routines":
    case "files":
    case "file":
    case "spend":
    case "settings":
      return route.name === "assistant" ? "assistants" : route.name === "file" ? "files" : route.name;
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
    case "feed":
      return "Feed";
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
    case "routines":
      return "Routines";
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
