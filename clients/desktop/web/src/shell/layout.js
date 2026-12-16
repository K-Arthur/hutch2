import { navForRoute } from "./router.js";
import { escapeHtml, icon, kbd, shortcut } from "./util.js";
import { chatRow, engineBadge } from "./rows.js";
import { presenceAvatar } from "./presence.js";
import { todaySummary } from "./spend-model.js";

function engineControl(daemon) {
  if (daemon?.channel === false) {
    return `<button class="menu-item" type="button" disabled>Engine service unreachable</button>`;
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
  ["feed", "bell", "Feed", "#/feed"],
  ["approvals", "shield", "Approvals", "#/approvals"],
  ["activity", "activity", "Activity", "#/activity"],
  ["assistants", "users", "Assistants", "#/assistants"],
  ["routines", "clock", "Routines", "#/routines"],
  ["files", "folder", "Files", "#/files"],
];

export function shellSkeleton() {
  return `<aside class="sidebar" id="sidebar-slot" aria-label="Chats and navigation"></aside>
    <div class="main">
      <header class="topbar" id="topbar-slot"></header>
      <main class="shell-main" id="shell-main" tabindex="-1"></main>
    </div>`;
}

export function renderSidebar(state) {
  const { chats, info, daemon, folded, route } = state;
  const current = navForRoute(route, state.priorNav);
  const main = chats.find((chat) => chat.kind === "main");
  const today = chats.filter((chat) => chat.kind !== "main" && chat.group === "today");
  const yesterday = chats.filter((chat) => chat.kind !== "main" && chat.group === "yesterday");
  const rows = NAV.map(
    ([key, iconName, label, href]) => `<hutch-nav-item icon="${iconName}" href="${href}"${
      current === key ? " current" : ""
    }${folded ? ` compact label="${label}"` : ""}>${label}</hutch-nav-item>`,
  ).join("");
  const chatCurrent = (chat) => route.name === "chat" && route.id === chat.id;
  const list = [
    `<div class="chat-group-label">Pinned</div>`,
    main ? chatRow(main, { current: chatCurrent(main), folded }) : "",
    today.length ? `<div class="chat-group-label">Today</div>` : "",
    ...today.map((chat) => chatRow(chat, { current: chatCurrent(chat), folded })),
    yesterday.length ? `<div class="chat-group-label">Yesterday</div>` : "",
    ...yesterday.map((chat) => chatRow(chat, { current: chatCurrent(chat), folded })),
  ].join("");
  const todayDate = new Date().toISOString().slice(0, 10);
  const summary = todaySummary(state.spend, todayDate);
  const capAmount = summary.capText ? summary.capText.replace(/^ \/ /, "") : "";
  const user = info?.user || { name: "Sam", initial: "S" };
  return `<div class="sidebar-brand">
      ${presenceAvatar("hutch", "capsule", "sm", true, "Hutch")}
      <span class="wordmark">Hutch</span>
      <button class="icon-button" type="button" data-action="search" aria-label="Search everything (${shortcut("K")})">${icon("search", "md")}</button>
    </div>
    <div class="new-chat-row">
      <button class="new-chat" type="button" data-action="new-chat">
        ${icon("plus", "sm")}<span class="new-chat-label">New chat</span><span class="new-chat-kbd">${kbd(shortcut("N"))}</span>
      </button>
      <details class="new-chat-more">
        <summary class="icon-button" aria-label="New chat options">${icon("chev", "xs")}</summary>
        <div class="menu-panel">
          <button class="menu-item" type="button" data-action="new-chat">New chat</button>
          <button class="menu-item" type="button" data-action="new-private-chat">Private chat</button>
        </div>
      </details>
    </div>
    <div class="new-chat-private">
      <button class="private-switch" type="button" role="switch" aria-checked="${state.privateNewChat ? "true" : "false"}" data-action="toggle-private-new" aria-label="Start the next new chat as private">
        <span class="private-switch-track" aria-hidden="true"><span class="private-switch-thumb"></span></span>
        <span>Private</span>
      </button>
      <span class="private-switch-hint">not saved</span>
    </div>
    <nav class="primary-nav" aria-label="Chats" data-nav>${rows}</nav>
    <div class="chat-scroll" data-chat-list>${list}</div>
    <div class="sidebar-foot">
      <a class="spend-block" href="#/spend" data-spend-link data-spend-kind="${escapeHtml(summary.kind)}" aria-label="Spend today ${escapeHtml(summary.text)}${capAmount ? ` of ${escapeHtml(capAmount)}` : ""}. Open the spend dashboard.">
        <div class="spend-row">${icon("coins", "sm")}<span class="spend-label">Spend today</span><span class="spend-value">${escapeHtml(
          summary.text,
        )}${summary.capText ? ` <span class="spend-cap">${escapeHtml(summary.capText)}</span>` : ""}</span></div>
        <div class="spend-track" role="img" aria-label="Spend today ${escapeHtml(summary.text)}${
          capAmount ? ` of ${escapeHtml(capAmount)}` : " with no day cap"
        }"><div class="spend-fill" style="width: ${Math.round(summary.ratio * 100)}%"></div></div>
      </a>
      <div class="user-row">
        <span class="user-avatar" aria-hidden="true">${escapeHtml(user.initial || user.name?.slice(0, 1) || "?")}</span>
        <div class="user-main">
          <span class="user-name">${escapeHtml(user.name || "You")}</span>
          ${engineBadge(daemon)}
        </div>
        <button class="icon-button" type="button" data-action="settings" aria-label="Settings">${icon(
          "settings",
          "sm",
        )}</button>
      </div>
    </div>`;
}

export function renderTopbar(state) {
  const { route, data, folded, daemon } = state;
  let title = "";
  let chip = "";
  let link = "";
  if (route.name === "chat") {
    const chat = data?.chat?.summary;
    const main = route.id === "main";
    title = main ? "Hutch" : escapeHtml(chat?.title || "Chat");
    if (main) {
      chip = `<span class="topbar-chip">Main chat</span>`;
    } else if (chat) {
      chip = `<span class="topbar-chip">${presenceAvatar(
        chat.assistant_id || "",
        chat.resident,
        "xs",
        true,
        chat.assistant_name,
      )}<span>${escapeHtml(chat.assistant_name)}</span></span>`;
      link = `<a class="topbar-link" href="#/chat/main">Opened from your main chat</a>`;
    }
  } else if (route.name === "private") {
    title = `Private chat <span class="crumb-sep">/</span> not saved`;
    chip = `<span class="topbar-chip" data-topbar-private>Private, not saved</span>`;
  } else if (route.name === "file") {
    title = `Files <span class="crumb-sep">/</span> ${escapeHtml(data?.file?.file?.name || "File")}`;
  } else if (route.name === "memory") {
    title = `Memory <span class="crumb-sep">/</span> ${escapeHtml(data?.memory?.title || "File")}`;
  } else if (route.name === "runs" || route.name === "run") {
    title = "Receipts";
  } else if (route.name === "search") {
    title = "Search";
  } else if (route.name === "gallery") {
    title = "Design gallery";
  } else if (route.name === "assistant") {
    title = "Assistants";
  } else if (route.name === "assistants") {
    title = "Assistants";
  } else if (route.name === "onboarding") {
    title = "Setup";
  } else if (route.name === "not-found") {
    title = "Not found";
  } else {
    title = route.name.charAt(0).toUpperCase() + route.name.slice(1);
  }
  const fileActions =
    route.name === "file" && data?.file?.file
      ? `<div class="topbar-file-actions" data-file-actions>
          <button class="row-action" type="button" data-action="open-file-folder" data-file-id="${escapeHtml(
            data.file.file.id,
          )}">Open in folder</button>
          <button class="row-action" type="button" data-action="export-file" data-file-id="${escapeHtml(
            data.file.file.id,
          )}">Export</button>
          <button class="row-action" type="button" data-action="share-file" data-file-id="${escapeHtml(
            data.file.file.id,
          )}">Make a share link</button>
        </div>`
      : "";
  return `<button class="icon-button" type="button" data-action="fold" aria-label="${
    folded ? "Unfold sidebar" : "Fold sidebar"
  }">${icon(folded ? "panelRight" : "panelLeft", "sm")}</button>
    <span class="topbar-title">${title}</span>${chip}${link}
    <div class="topbar-actions">
      ${fileActions}
      <details class="menu">
        <summary class="icon-button" aria-label="More">${icon("more", "sm")}</summary>
        <div class="menu-panel">
          ${engineControl(daemon)}
          <a href="#/gallery">Design gallery</a>
          <a href="#/settings">About this build</a>
        </div>
      </details>
    </div>`;
}
