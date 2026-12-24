import { escapeHtml, icon, stateBadge } from "../util.js";
import { presenceAvatar } from "../presence.js";
import { emptyState, pageHeader } from "../rows.js";
import { isPreviewableName, previewSectionHtml } from "../file-preview.js";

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
  if (!FILE_BADGES[status]) return "";
  const [state, word] = FILE_BADGES[status];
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
  return `<tr data-file-row data-file-id="${escapeHtml(file.file.id)}">
    <td class="file-name-cell">
      <a class="file-link" href="${escapeHtml(file.href)}" data-file-link>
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
  const openFolder = `<div class="files-head-actions">
    <div class="studio-tabs" role="tablist" aria-label="Files and Video studio">
      <a class="studio-tab is-current" role="tab" aria-selected="true" href="#/files">Files</a>
      <a class="studio-tab" role="tab" aria-selected="false" href="#/creator">Video studio</a>
    </div>
    <button class="row-action" type="button" data-action="open-hutch-folder">Open the Hutch folder</button>
  </div>`;
  const header = pageHeader(
    "Everything your assistants made",
    "Drafts, reports and code, each with the chat it came from, plus files you attached. They live in your Hutch folder on this computer.",
    openFolder,
  );
  const chips = FILTERS.map(
    ([value, label]) =>
      `<button class="chip" type="button" data-file-filter="${value}" aria-pressed="${filter === value}">${label}</button>`,
  ).join("");
  const toolbar = `<div class="files-toolbar"><div class="chip-row" role="group" aria-label="File filters">${chips}</div>
    <label class="files-search">${icon("search", "sm")}<input type="search" value="${escapeHtml(
      query,
    )}" placeholder="Search files" aria-label="Search files" data-file-search></label></div>`;
  return `<div class="view-narrow view-files">${header}<p class="view-note" data-files-notice role="status"></p>${toolbar}<div data-file-results>${renderFileResults(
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
  const prompt = file.prompt
    ? `<section class="file-prompt" data-file-prompt>
        <h2 class="file-section-title">Prompt</h2>
        <p class="file-copy">${escapeHtml(file.prompt)}</p>
      </section>`
    : "";
  const sourceItems = file.source_items?.length
    ? `<section class="file-sources-list" data-file-sources>
        <h2 class="file-section-title">Sources</h2>
        <ul class="file-source-list">${file.source_items
          .map(
            (source) => `<li class="file-source-item" data-file-source data-source-seq="${
              source.seq ?? ""
            }">
              <span class="file-source-label">${escapeHtml(source.label)}</span>
              <span class="file-source-detail">${escapeHtml(source.detail)}</span>
              ${source.href ? `<a class="text-link" href="${escapeHtml(source.href)}">Open record</a>` : ""}
            </li>`,
          )
          .join("")}</ul>
      </section>`
    : file.sources
      ? `<p class="file-sources" data-file-sources>${escapeHtml(file.sources)}</p>`
      : "";
  const exports = (file.exports || [])
    .map(
      (entry) => `<div class="version-row"><span class="version-label">${escapeHtml(
        entry.label,
      )}</span><span class="version-note">${escapeHtml(entry.note)}</span></div>`,
    )
    .join("");
  const runLink = view.run_href
    ? `<a class="text-link" href="${escapeHtml(view.run_href)}" data-file-run>Open the producing run</a>`
    : "";
  const isVideoFile = /\.(mp4|mov|webm|mkv)$/i.test(String(file.name || ""));
  const videoCta = isVideoFile
    ? `<div class="creator-file-banner" data-video-file-cta>
        <span>Video file ready for timeline editing, silence trimming, captions and 9:16 reframing.</span>
        <a class="row-action" href="#/creator?file=${encodeURIComponent(file.id)}">Open in Video studio</a>
      </div>`
    : "";
  const preview = isPreviewableName(file.name) ? previewSectionHtml(file) : "";
  return `<div class="file-layout" data-file-view data-file-id="${escapeHtml(file.id)}">
    <article class="file-article">
      <div class="file-made">${
        file.made_by === "you"
          ? `<span class="mini-avatar" aria-hidden="true">Y</span>`
          : presenceAvatar(file.made_by, residentFor(file.made_by, assistants), "xs", true, file.made_by_name)
      }<span>Made by ${escapeHtml(file.made_by_name)}${file.from_chat_href ? ` in <a class="text-link" href="${escapeHtml(file.from_chat_href)}">${escapeHtml(file.from_chat_title)}</a>` : ""} · ${escapeHtml(file.when)}</span></div>
      <h1 class="file-title" tabindex="-1">${escapeHtml(file.name.split(".")[0])}</h1>
      <p class="file-summary">${escapeHtml(file.summary)}</p>
      ${videoCta}${preview}${prompt}${table}${body}${sourceItems}
      <p class="view-note" data-file-notice role="status"></p>
    </article>
    <aside class="file-rail" aria-label="File details">
      <hutch-panel><span slot="header" class="panel-title">Versions</span>${(file.versions || [])
        .map(versionRow)
        .join("")}</hutch-panel>
      <hutch-panel><span slot="header" class="panel-title">Made in</span>
        <div class="version-row"><span class="version-label">${escapeHtml(file.from_chat_title)}</span>
        ${view.from_chat_href ? `<a class="text-link" href="${escapeHtml(view.from_chat_href)}" data-file-chat>Open the chat</a>` : ""}
        ${runLink}</div>
      </hutch-panel>
      <hutch-panel><span slot="header" class="panel-title">Export as</span>${exports}
        <p class="view-note">Export copies the file and its attached prompt and sources. Nothing is written to your folders until you choose Export.</p></hutch-panel>
    </aside>
  </div>`;
}
