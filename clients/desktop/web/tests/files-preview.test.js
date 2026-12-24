import test from "node:test";
import assert from "node:assert/strict";

import { renderFile } from "../src/shell/views/files.js";
import { createPreviewController } from "../src/shell/file-preview-controller.js";
import {
  buildReloadUrl,
  externalPreviewUrl,
  isAllowedPreviewUrl,
  isPreviewableName,
  previewErrorMessage,
  previewFrameHtml,
  previewRelativeDisplay,
  previewSectionHtml,
  previewToolbarState,
  renderPreviewSource,
  stripReloadParam,
} from "../src/shell/file-preview.js";

function fileView(overrides = {}) {
  return {
    href: "#/files/att-1",
    from_chat_href: "",
    run_href: "",
    file: {
      id: "att-1",
      name: "index.html",
      kind: "HTML",
      size: "1 KB",
      status: "shared",
      made_by: "you",
      made_by_name: "You",
      from_chat_id: "",
      from_chat_title: "Local chat",
      when: "Just now",
      filter: "from-you",
      summary: "A local page.",
      body: ["Attached by you."],
      columns: [],
      rows: [],
      sources: "",
      versions: [],
      exports: [],
      prompt: "",
      source_items: [],
      run_id: "",
      chat_id: "",
      ...overrides,
    },
  };
}

test("HTML files render an inline preview with toolbar and sandboxed iframe", () => {
  const html = renderFile(fileView(), []);
  assert.match(html, /data-file-preview/);
  assert.match(html, /data-preview-file-id="att-1"/);
  for (const label of ["Back", "Forward", "Reload", "Open in browser"]) {
    assert.match(html, new RegExp(`>${label}<`));
  }
  assert.match(html, /role="group" aria-label="Preview or source"/);
  assert.match(html, /data-preview-mode="preview" aria-pressed="true">Preview</);
  assert.match(html, /data-preview-mode="source" aria-pressed="false">Source</);
  assert.match(html, /data-preview-status role="status"/);
  assert.match(html, /data-preview-source hidden/);
  assert.match(html, /sandbox="allow-scripts allow-same-origin"/);
  assert.match(html, /referrerpolicy="no-referrer"/);
  assert.match(
    html,
    /allow="camera 'none'; microphone 'none'; geolocation 'none'; fullscreen 'none'; payment 'none'"/,
  );
  assert.match(html, /title="Preview of index\.html"/);
  assert.doesNotMatch(html, /allow-top-navigation|allow-popups|allow-forms|allow-modals|allow-downloads/);
});

test("non-HTML deliverables and drafts keep the existing file view with no preview UI", () => {
  const draft = renderFile(fileView({ name: "Report.md", kind: "Draft" }), []);
  assert.doesNotMatch(draft, /data-file-preview/);
  assert.doesNotMatch(draft, /data-preview-frame/);
  const text = renderFile(fileView({ name: "notes.txt", kind: "TXT" }), []);
  assert.doesNotMatch(text, /data-file-preview/);
  assert.equal(isPreviewableName("page.HTM"), true);
  assert.equal(isPreviewableName("page.html.bak"), false);
  assert.equal(isPreviewableName("report.md"), false);
});

test("preview section escapes hostile file names and ids", () => {
  const html = previewSectionHtml({ id: 'a" onclick="x', name: '</title><script>x</script>.html' });
  assert.doesNotMatch(html, /<script>x<\/script>/);
  assert.match(html, /&lt;\/title&gt;&lt;script&gt;x&lt;\/script&gt;\.html/);
  assert.match(html, /data-preview-file-id="a&quot; onclick=&quot;x"/);
  assert.match(html, /sandbox="allow-scripts allow-same-origin"/);
});

test("source view escapes HTML text and never returns executable markup", () => {
  const source = renderPreviewSource('<!doctype html><script>parent.__TAURI__.core.invoke("x")</script>');
  assert.match(source, /&lt;!doctype html&gt;/);
  assert.match(source, /&lt;script&gt;parent\.__TAURI__/);
  assert.doesNotMatch(source, /<script>/);
  assert.match(source, /data-preview-source/);
});

test("preview URL validation stays on the scoped preview origin and token prefix", () => {
  const origin = "http://127.0.0.1:41234";
  const id = "abc123";
  assert.equal(isAllowedPreviewUrl(`${origin}/p/${id}/index.html`, origin, id), true);
  assert.equal(isAllowedPreviewUrl(`${origin}/p/${id}/sub/page.html#x`, origin, id), true);
  assert.equal(isAllowedPreviewUrl(`${origin}/p/other/index.html`, origin, id), false);
  assert.equal(isAllowedPreviewUrl("https://example.com/p/abc123/index.html", origin, id), false);
  assert.equal(isAllowedPreviewUrl(`${origin}/p/${id}/../secret`, origin, id), false);
  assert.equal(isAllowedPreviewUrl(`${origin}/p/${id}extra/index.html`, origin, id), false);
  assert.equal(isAllowedPreviewUrl("javascript:alert(1)", origin, id), false);
  assert.equal(isAllowedPreviewUrl(`${origin}/p/${id}/index.html`, origin, id), true);
  assert.equal(isAllowedPreviewUrl("http://user@127.0.0.1:41234/p/abc123/index.html", origin, id), false);
});

test("relative path display, cache-bust reload and reload stripping preserve path and hash", () => {
  const id = "tok";
  const url = "http://127.0.0.1:9/p/tok/sub/my%20page.html?a=1#section";
  assert.equal(previewRelativeDisplay(url, id), "sub/my page.html?a=1#section");
  const reload = buildReloadUrl(url, 7);
  assert.match(reload, /__hutch_reload=7/);
  assert.match(reload, /#section$/);
  assert.equal(stripReloadParam(reload), url);
  assert.equal(stripReloadParam("http://127.0.0.1:9/p/tok/index.html?__hutch_reload=2"), "http://127.0.0.1:9/p/tok/index.html");
});

test("external link validation accepts only plain http and https URLs", () => {
  assert.equal(externalPreviewUrl("https://example.com/a?b=1#c"), "https://example.com/a?b=1#c");
  assert.equal(externalPreviewUrl("http://localhost:8080/x"), "http://localhost:8080/x");
  for (const bad of ["file:///etc/passwd", "javascript:alert(1)", "data:text/html,x", "ftp://example.com/a", "https://u:p@example.com/", "https://example.com/\nx"]) {
    assert.equal(externalPreviewUrl(bad), null, bad);
  }
});

test("preview error messages are honest and toolbar states disable at history ends", () => {
  assert.equal(previewErrorMessage({ code: "outside_workspace" }), "Only files inside your workspace can preview; open this one in your browser.");
  assert.equal(previewErrorMessage({ code: "no_workspace", message: "Choose a workspace folder first." }), "Choose a workspace folder first.");
  assert.equal(previewErrorMessage({ code: "missing", message: "That file is gone." }), "That file is gone.");

  const start = previewToolbarState({ mode: "preview", previewOpen: true, cursor: 0, length: 2 });
  assert.equal(start.back, true);
  assert.equal(start.forward, false);
  assert.equal(start.reload, false);
  assert.equal(start.browser, false);
  const end = previewToolbarState({ mode: "preview", previewOpen: true, cursor: 1, length: 2 });
  assert.equal(end.back, false);
  assert.equal(end.forward, true);
  const source = previewToolbarState({ mode: "source", previewOpen: true, cursor: 1, length: 2 });
  assert.equal(source.back, true);
  assert.equal(source.forward, true);
  const deleted = previewToolbarState({ mode: "preview", previewOpen: true, cursor: 0, length: 1, deleted: true });
  assert.equal(deleted.reload, true);
  assert.equal(deleted.browser, true);
  assert.match(previewFrameHtml("a<b>.html"), /title="Preview of a&lt;b&gt;\.html"/);
});

test("a preview opening after a newer open or dispose is closed instead of leaking", async () => {
  const previousWindow = globalThis.window;
  globalThis.window = { clearTimeout, setTimeout };
  const nodes = new Map();
  const node = () => ({
    hidden: false,
    disabled: false,
    src: "",
    textContent: "",
    dataset: {},
    addEventListener() {},
    removeEventListener() {},
    setAttribute(name, value) {
      this[name] = value;
    },
    getAttribute(name) {
      return this[name] ?? null;
    },
    removeAttribute(name) {
      delete this[name];
    },
  });
  const root = {
    dataset: {},
    querySelector(selector) {
      if (!nodes.has(selector)) nodes.set(selector, node());
      return nodes.get(selector);
    },
  };
  const closed = [];
  let resolveFirst;
  let resolveSecond;
  const api = {
    filePreviewOpen: () =>
      new Promise((resolve) => {
        if (!resolveFirst) resolveFirst = resolve;
        else resolveSecond = resolve;
      }),
    filePreviewClose: async (id) => {
      closed.push(id);
      return { ok: true, closed: true };
    },
    filePreviewSource: async () => ({ ok: true, text: "" }),
    previewOpenExternal: async () => ({ ok: true }),
    previewOpenInBrowser: async () => ({ ok: true }),
  };
  const opened = (id) => ({
    ok: true,
    preview_id: id,
    url: `http://127.0.0.1:9/p/${id}/index.html`,
    path: "index.html",
  });
  try {
    const controller = createPreviewController(root, "att-1", api);
    controller.start();
    controller.action("reload");
    resolveSecond(opened("kept-token"));
    await Promise.resolve();
    await Promise.resolve();
    resolveFirst(opened("stale-token"));
    await Promise.resolve();
    await Promise.resolve();
    assert.deepEqual(closed, ["stale-token"]);
    controller.dispose();
    await Promise.resolve();
    assert.deepEqual(closed, ["stale-token", "kept-token"]);
    assert.equal(nodes.get("[data-preview-frame]").src, "about:blank");
  } finally {
    globalThis.window = previousWindow;
  }
});
