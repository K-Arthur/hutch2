import { navForRoute } from "./router.js";
import { brandLockup } from "./brand.js";
import { escapeHtml, icon, kbd } from "./util.js";
import { chatRow, engineBadge } from "./rows.js";
import { presenceAvatar } from "./presence.js";
import { todaySummary } from "./spend-model.js";
import { detectMac, effectiveBindings, formatCombo } from "./shortcuts.js";
import { renderExportMenu } from "./export-menu.js";

function engineControl(daemon) {
  const connection =
    daemon?.connection || (daemon?.channel === false ? "disconnected" : "connected");
  if (connection === "connecting") {
    return `<button class="menu-item" type="button" disabled>Starting Hutch…</button>`;
  }
  if (connection !== "connected") {
    return `<button class="menu-item" type="button" data-action="daemon-retry">Retry daemon connection</button>`;
  }
  const state = daemon?.state || "stopped";
  if (["running", "starting", "restarting", "stopping"].includes(state)) {
    return `<button class="menu-item" type="button" data-action="engine-stop">Stop the engine</button>`;
  }
  if (state === "stopped" || state === "crashed") {
    return `<button class="menu-item" type="button" data-action="engine-restart">Restart the engine</button>`;
  }
  return "";
}

const NAV = [
  ["feed", "compass", "Feed", "#/feed"],
  ["activity", "activity", "Activity", "#/activity"],
  ["agents", "users", "Agents", "#/agents"],
  ["bots", "tag", "Bots", "#/bots"],
  ["conversations", "message", "Conversations", "#/conversations"],
  ["routines", "clock", "Routines", "#/routines"],
  ["files", "folder", "Files", "#/files"],
  ["code", "terminal", "Code", "#/code"],
];

export function updateSidebarPresenceBadge(root, count, folded) {
  const item = root?.querySelector('hutch-nav-item[href="#/activity"]');
  if (!item) return;
  const next = count > 0 && !folded ? String(count) : "";
  if (next) {
    if (item.getAttribute("badge") !== next) item.setAttribute("badge", next);
  } else if (item.hasAttribute("badge")) {
    item.removeAttribute("badge");
  }
}

export function shellSkeleton() {
  return `<aside class="sidebar" id="sidebar-slot" aria-label="Chats and navigation"></aside>
    <div class="main">
      <header class="topbar" id="topbar-slot"></header>
      <main class="shell-main" id="shell-main" tabindex="-1"></main>
    </div>`;
}

export function renderSidebar(state) {
  const { chats, info, daemon, folded, route, privateNewChat } = state;
  const current = navForRoute(route, state.priorNav);
  const mac = detectMac();
  const bindings = effectiveBindings(state.shortcutOverrides || {});
  const searchKey = formatCombo(bindings.search, mac);
  const newKey = formatCombo(bindings.new_chat, mac);
  const privKey = formatCombo(bindings.private_chat, mac);
  const main = chats.find((chat) => chat.kind === "main");
  const mainBot = (state.assistants || []).find((a) => a.id === "default" || a.id === "hutch");
  const brandName = mainBot?.name || "Hutch";
  const brandResident = mainBot?.resident || "capsule";
  const today = chats.filter((chat) => chat.kind !== "main" && chat.group === "today");
  const yesterday = chats.filter((chat) => chat.kind !== "main" && chat.group === "yesterday");
  const earlier = chats.filter((chat) => chat.kind !== "main" && chat.group === "earlier");
  const pendingCount = (state.presence?.approvals || []).length;
  const rows = NAV.map(([key, iconName, label, href]) => {
    const badge = key === "activity" && pendingCount > 0 && !folded ? ` badge="${pendingCount}"` : "";
    return `<hutch-nav-item icon="${iconName}" href="${href}"${badge}${
      current === key ? " current" : ""
    }${folded ? ` compact label="${label}"` : ""}>${label}</hutch-nav-item>`;
  }).join("");
  const chatCurrent = (chat) => route.name === "chat" && route.id === chat.id;
  const list = [
    `<div class="chat-group-label">Pinned</div>`,
    main ? chatRow(main, { current: chatCurrent(main), folded }) : "",
    route.name === "private"
      ? `<a class="chat-row private-row is-current" href="#/private" aria-current="page" data-private-sidebar-row><hutch-icon name="lock" size="sm"></hutch-icon><span class="chat-row-title">Private chat</span>${folded ? "" : '<span class="chat-row-meta">Not saved</span>'}</a>`
      : "",
    today.length ? `<div class="chat-group-label">Today</div>` : "",
    ...today.map((chat) => chatRow(chat, { current: chatCurrent(chat), folded })),
    yesterday.length ? `<div class="chat-group-label">Yesterday</div>` : "",
    ...yesterday.map((chat) => chatRow(chat, { current: chatCurrent(chat), folded })),
    earlier.length ? `<div class="chat-group-label">Earlier</div>` : "",
    ...earlier.map((chat) => chatRow(chat, { current: chatCurrent(chat), folded })),
  ].join("");
  const todayDate = new Date().toISOString().slice(0, 10);
  const summary = todaySummary(state.spend, todayDate);
  const capAmount = summary.capText ? summary.capText.replace(/^ \/ /, "") : "";
  const user = info?.user || { name: "You", initial: "Y" };
  const canUseWordmark = /^hutch$/i.test(brandName);
  const brandVisual = canUseWordmark
    ? brandLockup(brandName)
    : `${presenceAvatar(mainBot?.id || "default", brandResident, "sm", true, brandName)}
      <span class="wordmark">${escapeHtml(brandName)}</span>`;
  return `<div class="sidebar-brand">
      <a class="brand-home" href="#/chat/main" aria-label="${escapeHtml(brandName)} home">${brandVisual}</a>
      <button class="icon-button" type="button" data-action="search" aria-label="Search everything (${escapeHtml(searchKey)})">${icon("search", "md")}</button>
    </div>
    <div class="new-chat-row">
      <button class="new-chat" type="button" data-action="new-chat">
        ${icon("plus", "sm")}<span class="new-chat-label">New chat</span><span class="new-chat-kbd">${kbd(newKey)}</span>
      </button>
      <details class="new-chat-more">
        <summary class="icon-button" aria-label="New chat options">${icon("chev", "xs")}</summary>
        <div class="menu-panel new-chat-menu">
          <button class="menu-item menu-rich" type="button" data-action="new-chat">
            <span class="menu-rich-main"><strong>New chat</strong><small>Saved, and Hutch can remember what helps</small></span>
            ${kbd(newKey)}
          </button>
          <button class="menu-item menu-rich" type="button" data-action="new-private-chat">
            <span class="menu-rich-main"><strong>Private chat</strong><small>Not saved or remembered. Runs on this computer only</small></span>
            ${kbd(privKey)}
          </button>
          <div class="menu-foot">Private chats never show in Feed, Activity, Files, Search or on your phone.</div>
        </div>
      </details>
    </div>
    <div class="new-chat-private">
      <button class="private-switch" type="button" role="switch" aria-checked="${privateNewChat ? "true" : "false"}" data-action="toggle-private-new" aria-label="Start the next new chat as private">
        <span class="private-switch-track" aria-hidden="true"><span class="private-switch-thumb"></span></span>
        <span>Private</span>
      </button>
      <span class="private-switch-hint">not saved</span>
    </div>
    <nav class="primary-nav" aria-label="Chats" data-nav>${rows}</nav>
    <nav class="chat-scroll" aria-label="Chat history" data-chat-list>${list}</nav>
    <div class="sidebar-foot">
      <a class="spend-block" href="#/spend" data-spend-link data-spend-kind="${escapeHtml(summary.kind)}" aria-label="Spend today ${escapeHtml(summary.text)}${capAmount ? ` of ${escapeHtml(capAmount)}` : ""}. Open the spend dashboard.">
        <div class="spend-row">${icon("coins", "sm")}<span class="spend-label">Spend today</span><span class="spend-value">${escapeHtml(
          summary.text,
        )}${summary.capText ? ` <span class="spend-cap">${escapeHtml(summary.capText)}</span>` : ""}</span></div>
        <div class="spend-track" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${Math.round(
          summary.ratio * 100,
        )}" aria-label="Spend today ${escapeHtml(summary.text)}${
          capAmount ? ` of ${escapeHtml(capAmount)}` : " with no day cap"
        }"><div class="spend-fill" style="width: ${Math.round(summary.ratio * 100)}%"></div></div>
      </a>
      <div class="user-row">
        <span class="user-avatar" aria-hidden="true">${escapeHtml(user.initial || user.name?.slice(0, 1) || "Y")}</span>
        <div class="user-main">
          <span class="user-name">${escapeHtml(user.name || "You")}</span>
          ${engineBadge(daemon)}
        </div>
        <button class="icon-button" type="button" data-action="settings" aria-label="Settings">${icon("settings", "sm")}</button>
      </div>
    </div>`;
}

function topbarContextActions(route, data) {
  if (route.name === "chat") {
    return `<button class="row-action" type="button" data-action="toggle-run-drawer">${icon("panelRight", "xs")} Run details</button>`;
  }
  if (route.name === "private") {
    return `<button class="row-action" type="button" data-action="end-private-chat">End private chat</button>`;
  }
  if (route.name === "feed") {
    // First run already has its own "Write my instructions" action (Figma 18f).
    return data?.feed?.first_run ? "" : `<a class="row-action" href="#/feed/instructions">Edit instructions</a>`;
  }
  if (route.name === "feed-instructions") {
    return `<a class="row-action" href="#/feed">Cancel</a>
      <hutch-button kind="primary" size="sm" data-action="save-feed-instructions">Save</hutch-button>`;
  }
  if (route.name === "agents") {
    return `<button class="row-action" type="button" data-action="open-new-agent">New agent</button>`;
  }
  if (route.name === "conversations" || route.name === "conversation") {
    return `<button class="row-action" type="button" data-action="open-new-conversation">New conversation</button>`;
  }
  if (route.name === "assistants" || route.name === "assistant") {
    return `<button class="row-action" type="button" data-action="open-add-assistant">New assistant</button>`;
  }
  if (route.name === "routines") {
    return `<button class="row-action" type="button" data-action="open-new-routine">New routine</button>`;
  }
  if (route.name === "code") {
    return `<button class="row-action" type="button" data-action="coding-choose-folder">Add folder</button>
      <a class="row-action primary" href="#/code/new">New session</a>`;
  }
  if (route.name === "file" && data?.file?.file) {
    return `<div class="topbar-file-actions" data-file-actions>
      <button class="row-action" type="button" data-action="open-file-folder" data-file-id="${escapeHtml(data.file.file.id)}">Open in folder</button>
      <button class="row-action" type="button" data-action="export-file" data-file-id="${escapeHtml(data.file.file.id)}">Export</button>
      <button class="row-action" type="button" data-action="share-file" data-file-id="${escapeHtml(data.file.file.id)}">Make a share link</button>
    </div>`;
  }
  return "";
}

export function renderTopbar(state) {
  const { route, data, folded, daemon } = state;
  let title = "";
  let chip = "";
  let link = "";
  let control = "";
  if (route.name === "chat") {
    const chat = data?.chat?.summary;
    const main = route.id === "main";
    title = main ? escapeHtml(chat?.title || "Hutch") : escapeHtml(chat?.title || "Chat");
    if (main) {
      chip = `<span class="topbar-chip">Main chat</span>`;
    } else if (chat) {
      chip = `<span class="topbar-chip">${presenceAvatar(chat.assistant_id || "", chat.resident, "xs", true, chat.assistant_name)}<span>${escapeHtml(chat.assistant_name)}</span></span>`;
      link = `<a class="topbar-link" href="#/chat/main">Opened from your main chat</a>`;
    }
    if (data?.computer?.session?.state === "take_over") {
      control = `<span class="computer-topbar-status" data-computer-topbar-state><span class="routine-dot" data-tone="warn"></span>You have control</span>`;
    }
  } else if (route.name === "private") {
    title = "Private chat";
    chip = `<span class="private-pill">${icon("lock", "xs")} Not saved</span>`;
  } else if (route.name === "file") {
    title = `Files <span class="crumb-sep">/</span> ${escapeHtml(data?.file?.file?.name || "File")}`;
  } else if (route.name === "creator") {
    title = `Files <span class="crumb-sep">/</span> Video studio`;
  } else if (route.name === "memory") {
    title = `Memory <span class="crumb-sep">/</span> ${escapeHtml(data?.memory?.title || "File")}`;
  } else if (route.name === "feed-instructions") {
    title = "Feed instructions";
  } else if (route.name === "runs" || route.name === "run") {
    title = "Receipts";
  } else if (route.name === "code" || route.name.startsWith("code-")) {
    const labels = { code: "Code", "code-new": "New coding session", "code-engines": "Coding engines", "code-sessions": "Sessions & workspaces", "code-session": "Coding session" };
    title = labels[route.name] || "Code";
  } else if (route.name === "addons") {
    title = `Assistants <span class="crumb-sep">/</span> Add-ons`;
  } else if (route.name === "assistant") {
    title = "Assistants";
  } else {
    const names = { search: "Search", gallery: "Design gallery", onboarding: "Setup", studio: "Routines / Creator studio", "not-found": "Not found" };
    title = names[route.name] || route.name.charAt(0).toUpperCase() + route.name.slice(1);
  }
  return `<button class="icon-button" type="button" data-action="fold" aria-label="${folded ? "Unfold sidebar" : "Fold sidebar"}">${icon(folded ? "panelRight" : "panelLeft", "sm")}</button>
    <span class="topbar-title">${title}</span>${chip}${link}${control}
    <div class="topbar-actions">
      ${topbarContextActions(route, data)}
      <details class="menu">
        <summary class="icon-button" aria-label="More">${icon("more", "sm")}</summary>
        <div class="menu-panel">
          ${engineControl(daemon)}
          ${renderExportMenu(state, state.privateLiveRunId || "")}
          <a href="#/approvals">Approvals inbox</a>
          <button class="menu-item" type="button" data-action="open-shortcuts">Keyboard shortcuts</button>
          <a href="#/gallery">Design gallery</a>
          <a href="#/settings">Settings</a>
        </div>
      </details>
    </div>`;
}

export function assistantFace(bot, size = "md") {
  const id = bot?.id || "default";
  const resident = bot?.resident || bot?.face || "capsule";
  const name = bot?.name || "Hutch";
  return presenceAvatar(id, resident, size, true, name);
}

export function sectionTitle(label) {
  return `<h2 class="section-heading">${escapeHtml(label)}</h2>`;
}
