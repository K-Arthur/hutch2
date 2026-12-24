import { escapeHtml } from "./util.js";

const RELOAD_PARAM = "__hutch_reload";

export function isPreviewableName(name) {
  return /\.html?$/i.test(String(name || "").trim());
}

export function previewFrameHtml(fileName) {
  return `<iframe class="file-preview-frame" data-preview-frame hidden sandbox="allow-scripts allow-same-origin" referrerpolicy="no-referrer" allow="camera 'none'; microphone 'none'; geolocation 'none'; fullscreen 'none'; payment 'none'" title="Preview of ${escapeHtml(
    fileName || "local HTML file",
  )}"></iframe>`;
}

export function renderPreviewSource(text) {
  return `<pre class="file-preview-source" data-preview-source>${escapeHtml(text)}</pre>`;
}

export function previewSectionHtml(file) {
  return `<section class="file-preview" data-file-preview data-preview-file-id="${escapeHtml(
    file.id,
  )}" data-preview-state="loading">
      <div class="file-preview-head">
        <div class="file-preview-title-row">
          <h2 class="file-section-title">Preview</h2>
          <span class="file-preview-badge">Local · sandboxed</span>
        </div>
        <div class="file-preview-toolbar" role="toolbar" aria-label="HTML preview controls">
          <div class="file-preview-nav">
            <button class="preview-button" type="button" data-preview-action="back" aria-label="Back" disabled>Back</button>
            <button class="preview-button" type="button" data-preview-action="forward" aria-label="Forward" disabled>Forward</button>
            <button class="preview-button" type="button" data-preview-action="reload" aria-label="Reload preview">Reload</button>
          </div>
          <span class="file-preview-path" data-preview-path title="Current preview path">Local file</span>
          <div class="file-preview-segmented" role="group" aria-label="Preview or source">
            <button type="button" data-preview-mode="preview" aria-pressed="true">Preview</button>
            <button type="button" data-preview-mode="source" aria-pressed="false">Source</button>
          </div>
          <button class="row-action" type="button" data-preview-action="browser" disabled>Open in browser</button>
        </div>
      </div>
      <p class="file-preview-status view-note" data-preview-status role="status">Loading local preview…</p>
      <div class="file-preview-stage" data-preview-stage>
        <p class="file-preview-placeholder" data-preview-placeholder>Loading local preview…</p>
        ${previewFrameHtml(file.name)}
        <pre class="file-preview-source" data-preview-source hidden></pre>
        <div class="file-preview-message" data-preview-message hidden></div>
      </div>
      <p class="file-preview-note">Preview runs in a sandboxed frame on an isolated local origin. Scripts cannot reach Hutch or the internet; external links open in your system browser.</p>
    </section>`;
}

const ERROR_MESSAGES = {
  no_workspace: "Choose a workspace folder first.",
  outside_workspace: "Only files inside your workspace can preview; open this one in your browser.",
  not_previewable: "Only HTML files can preview here.",
  missing: "That file is no longer available.",
  too_large: "This file is larger than 32 MiB, so it cannot preview.",
  not_utf8: "This file is not UTF-8 text, so its source cannot be shown.",
};

export function previewErrorMessage(result) {
  const message = String(result?.message || "").trim();
  if (message) return message;
  return ERROR_MESSAGES[result?.code] || "The preview could not open.";
}

export function previewPrefix(previewId) {
  return `/p/${encodeURIComponent(previewId)}/`;
}

export function isAllowedPreviewUrl(rawUrl, origin, previewId) {
  if (!rawUrl || !origin || !previewId) return false;
  let parsed;
  try {
    parsed = new URL(rawUrl);
  } catch {
    return false;
  }
  if (parsed.origin !== origin) return false;
  if (parsed.username || parsed.password) return false;
  return parsed.pathname.startsWith(previewPrefix(previewId));
}

export function stripReloadParam(rawUrl) {
  let parsed;
  try {
    parsed = new URL(rawUrl);
  } catch {
    return "";
  }
  parsed.searchParams.delete(RELOAD_PARAM);
  if ([...parsed.searchParams.keys()].length === 0) parsed.search = "";
  return parsed.href;
}

export function previewRelativeDisplay(rawUrl, previewId) {
  let parsed;
  try {
    parsed = new URL(rawUrl);
  } catch {
    return "Local file";
  }
  const prefix = previewPrefix(previewId);
  if (!parsed.pathname.startsWith(prefix)) return "Local file";
  const relative = parsed.pathname.slice(prefix.length);
  let readable = relative;
  try {
    readable = decodeURIComponent(relative);
  } catch {
    readable = relative;
  }
  return `${readable || "index.html"}${parsed.search}${parsed.hash}`;
}

export function buildReloadUrl(rawUrl, counter) {
  const parsed = new URL(rawUrl);
  parsed.searchParams.set(RELOAD_PARAM, String(counter));
  return parsed.href;
}

export function externalPreviewUrl(rawUrl) {
  const raw = String(rawUrl || "");
  if (!raw || /[\u0000-\u001f\u007f]/.test(raw)) return null;
  let parsed;
  try {
    parsed = new URL(raw);
  } catch {
    return null;
  }
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") return null;
  if (parsed.username || parsed.password) return null;
  return parsed.href;
}

export function previewToolbarState({
  mode = "preview",
  previewOpen = false,
  cursor = -1,
  length = 0,
  deleted = false,
  canRetry = false,
} = {}) {
  const inPreview = mode === "preview";
  return {
    back: !inPreview || !previewOpen || cursor <= 0,
    forward: !inPreview || !previewOpen || cursor >= length - 1,
    reload: deleted ? true : !inPreview ? false : !previewOpen && !canRetry,
    browser: !previewOpen || deleted,
  };
}
