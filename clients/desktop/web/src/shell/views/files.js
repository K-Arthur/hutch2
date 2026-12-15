import { escapeHtml, icon, stateBadge } from "../util.js";
import { presenceAvatar } from "../presence.js";
import { emptyState, pageHeader } from "../rows.js";

const KIND_ICONS = { Draft: "pencil", Report: "file", Code: "terminal", Table: "list", PDF: "file" };
const FILTERS = [
  ["all", "All"],
  ["drafts", "Drafts"],
  ["reports", "Reports"],
  ["code", "Code"],
  ["tables", "Tables"],
  ["from-you", "From you"],
];
const FILE_BADGES = { shared: ["ready", "Shared"], "needs-you": ["needs-you", "Needs you"], failed: ["failed", "Failed"] };

function fileBadge(status) {
  const [state, word] = FILE_BADGES[status] || ["finished", status || "File"];
  return stateBadge(state, word);
}

function residentFor(id, assistants) {
  return (assistants || []).find((assistant) => assistant.id === id)?.resident || "drop";
}

function person(file, assistants) {
  if (file.made_by === "you") {
    return `<span class="inline-person"><span class="mini-avatar" aria-hidden="true">Y</span><span>You</span></span>`;
  }
  return `<span class="inline-person">${presenceAvatar(
    file.made_by,
    residentFor(file.made_by, assistants),
    "xs",
    true,
    file.made_by_name,
  )}<span>${escapeHtml(file.made_by_name)}</span></span>`;
}

function fileRow(file, assistants) {
  return `<tr>
    <td class="file-name-cell">
      <a class="file-link" href="${escapeHtml(file.href)}">
        ${icon(KIND_ICONS[file.file.kind] || "file", "sm")}
        <span class="file-name-main"><span>${escapeHtml(file.file.name)}</span><span class="file-meta">${escapeHtml(
          file.file.kind,
        )} · ${escapeHtml(file.file.size)}</span></span>
      </a>
      ${fileBadge(file.file.status)}
    </td>
    <td>${person(file.file, assistants)}</td>
    <td>${file.from_chat_href ? `<a class="text-link" href="${escapeHtml(file.from_chat_href)}">${escapeHtml(file.file.from_chat_title)}</a>` : ""}</td>
    <td class="file-when">${escapeHtml(file.file.when)}</td>
  </tr>`;
}

export function renderFileResults(files, assistants) {
  if (!files?.length) {
    return emptyState("Nothing here yet", "Files your assistants make and files you attach will appear here.");
  }
  return `<div class="files-table-wrap"><table class="files-table">
      <thead><tr><th scope="col">Name</th><th scope="col">Made by</th><th scope="col">From chat</th><th scope="col">When</th></tr></thead>
      <tbody>${files.map((file) => fileRow(file, assistants)).join("")}</tbody>
    </table></div>
    <p class="view-note">Files stay on this computer. To let someone read one, open it and make a share link.</p>`;
}

export function renderFiles(files, filter = "all", query = "", assistants = []) {
  const header = pageHeader(
    "Everything your assistants made",
    "Drafts, reports and code, each with the chat it came from, plus files you attached. They live in your Hutch folder on this computer.",
  );
  const chips = FILTERS.map(
    ([value, label]) =>
      `<button class="chip" type="button" data-file-filter="${value}" aria-pressed="${filter === value}">${label}</button>`,
  ).join("");
  const toolbar = `<div class="files-toolbar"><div class="chip-row" role="group" aria-label="File filters">${chips}</div>
    <label class="files-search">${icon("search", "sm")}<input type="search" value="${escapeHtml(
      query,
    )}" placeholder="Search files" aria-label="Search files" data-file-search></label></div>`;
  return `<div class="view-narrow view-files">${header}${toolbar}<div data-file-results>${renderFileResults(
    files,
    assistants,
  )}</div></div>`;
}

function versionRow(version) {
  return `<div class="version-row"${version.current ? ' aria-current="true"' : ""}>
    <span class="version-label">${escapeHtml(version.label)}</span>
    <span class="version-note">${escapeHtml(version.note)}</span>
  </div>`;
}

export function renderFile(view, assistants = []) {
  const file = view.file;
  const table = file.columns?.length
    ? `<table class="file-data"><thead><tr>${file.columns
        .map((column) => `<th scope="col">${escapeHtml(column)}</th>`)
        .join("")}</tr></thead><tbody>${file.rows
        .map((row) => `<tr>${row.map((cell) => `<td>${escapeHtml(cell)}</td>`).join("")}</tr>`)
        .join("")}</tbody></table>`
    : "";
  const body = (file.body || []).map((line) => `<p class="file-copy">${escapeHtml(line)}</p>`).join("");
  const exports = (file.exports || [])
    .map(
      (entry) => `<div class="version-row"><span class="version-label">${escapeHtml(
        entry.label,
      )}</span><span class="version-note">${escapeHtml(entry.note)}</span></div>`,
    )
    .join("");
  return `<div class="file-layout">
    <article class="file-article">
      <div class="file-made">${
        file.made_by === "you"
          ? `<span class="mini-avatar" aria-hidden="true">Y</span>`
          : presenceAvatar(file.made_by, residentFor(file.made_by, assistants), "xs", true, file.made_by_name)
      }<span>Made by ${escapeHtml(file.made_by_name)}${file.from_chat_href ? ` in <a class="text-link" href="${escapeHtml(file.from_chat_href)}">${escapeHtml(file.from_chat_title)}</a>` : ""} · ${escapeHtml(file.when)}</span></div>
      <h1 class="file-title" tabindex="-1">${escapeHtml(file.name.split(".")[0])}</h1>
      <p class="file-summary">${escapeHtml(file.summary)}</p>
      ${table}${body}${file.sources ? `<p class="file-sources">${escapeHtml(file.sources)}</p>` : ""}
    </article>
    <aside class="file-rail" aria-label="File details">
      <hutch-panel><span slot="header" class="panel-title">Versions</span>${(file.versions || [])
        .map(versionRow)
        .join("")}</hutch-panel>
      <hutch-panel><span slot="header" class="panel-title">Made in</span>
        <div class="version-row"><span class="version-label">${escapeHtml(file.from_chat_title)}</span>
        ${view.from_chat_href ? `<a class="text-link" href="${escapeHtml(view.from_chat_href)}">Open the chat</a>` : ""}</div>
      </hutch-panel>
      <hutch-panel><span slot="header" class="panel-title">Export as</span>${exports}
        <p class="view-note">Export and share arrive with S2.10.</p></hutch-panel>
    </aside>
  </div>`;
}
