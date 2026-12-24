import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";

import { SLASH_COMMANDS } from "../src/shell/composer-popovers.js";
import {
  exportAvailability,
  exportRequestArgs,
  renderExportMenu,
  runSessionExport,
} from "../src/shell/export-menu.js";
import {
  filterPaletteEntries,
  paletteEntries,
  renderCommandPalette,
} from "../src/shell/command-palette.js";

const ROOT = path.resolve("clients/desktop");
const readRel = (rel) => fs.readFileSync(path.join(ROOT, rel), "utf8");

function chatState(overrides = {}) {
  return {
    route: { name: "chat", id: "local-1", query: new Map() },
    data: {
      chat: {
        summary: { id: "local-1", title: "Standing desk", kind: "chat", assistant_id: "default" },
        messages: [{ kind: "user", text: "Compare desks" }],
      },
    },
    shortcutOverrides: {},
    ...overrides,
  };
}

test("export menu enables both formats on a chat with saved runs", () => {
  const state = chatState();
  const availability = exportAvailability(state);
  assert.equal(availability.available, true);
  assert.equal(availability.target.chatId, "local-1");
  const menu = renderExportMenu(state);
  assert.match(menu, /data-action="export-markdown"/);
  assert.match(menu, /data-action="export-json"/);
  assert.match(menu, /Export as Markdown \(\.md\)/);
  assert.match(menu, /Export as JSON \(\.json\)/);
  assert.doesNotMatch(menu, /disabled/);
  assert.match(menu, /Ctrl\+Shift\+E/);
  const args = exportRequestArgs(state, "markdown");
  assert.equal(args.args.format, "markdown");
  assert.equal(args.args.chatId, "local-1");
  assert.equal(args.args.runId, null);
  assert.equal(args.args.allowLivePrivate, false);
});

test("export menu is disabled with honest reasons on private and empty chats", () => {
  const privateState = {
    route: { name: "private", id: "private", query: new Map() },
    data: { route: "private" },
    shortcutOverrides: {},
  };
  assert.equal(exportAvailability(privateState).available, false);
  const privateMenu = renderExportMenu(privateState);
  assert.match(privateMenu, /data-action="export-markdown" disabled/);
  assert.match(privateMenu, /Private chats aren&#39;t saved — nothing to export\./);
  assert.match(privateMenu, /title="Private chats aren&#39;t saved/);

  const emptyChat = chatState({
    route: { name: "chat", id: "local-2", query: new Map() },
    data: {
      chat: {
        summary: { id: "local-2", title: "New chat", kind: "chat" },
        messages: [],
      },
    },
  });
  assert.equal(exportAvailability(emptyChat).available, false);
  const emptyMenu = renderExportMenu(emptyChat);
  assert.match(emptyMenu, /No saved runs in this chat to export yet\./);
  assert.match(emptyMenu, /disabled/);
  assert.equal(renderExportMenu({ route: { name: "settings" }, data: {} }), "");
});

test("a live private run is exportable from memory with the opt-in flag", () => {
  const state = {
    route: { name: "private", id: "private", query: new Map() },
    data: { route: "private" },
    shortcutOverrides: {},
  };
  const availability = exportAvailability(state, "private-live-7");
  assert.equal(availability.available, true);
  assert.equal(availability.target.runId, "private-live-7");
  assert.equal(availability.target.allowLivePrivate, true);
  const args = exportRequestArgs(state, "json", "private-live-7");
  assert.equal(args.args.runId, "private-live-7");
  assert.equal(args.args.allowLivePrivate, true);
  const menu = renderExportMenu(state, "private-live-7");
  assert.doesNotMatch(menu, / disabled/);
});

test("run route exports that single run", () => {
  const state = {
    route: { name: "run", id: "run-abc", query: new Map() },
    data: { detail: { run: { prompt: "Fix the lamp" } } },
    shortcutOverrides: {},
  };
  const availability = exportAvailability(state);
  assert.equal(availability.available, true);
  assert.equal(availability.target.runId, "run-abc");
  assert.equal(availability.target.title, "Fix the lamp");
  const args = exportRequestArgs(state, "json");
  assert.equal(args.args.runId, "run-abc");
  assert.equal(args.args.chatId, null);
});

test("main chat export states its plain-run scope and disables when empty", () => {
  const state = {
    route: { name: "chat", id: "main", query: new Map() },
    data: {
      chat: {
        summary: { id: "main", title: "Main chat", kind: "main" },
        messages: [],
        status_line: "3 recorded runs",
      },
    },
    shortcutOverrides: {},
  };
  const availability = exportAvailability(state);
  assert.equal(availability.available, true);
  assert.equal(availability.target.chatId, "main");
  assert.equal(availability.target.scope, "Plain default-assistant runs");
  const menu = renderExportMenu(state);
  assert.match(menu, /data-export-scope/);
  assert.match(menu, /Plain default-assistant runs/);
  const empty = {
    ...state,
    data: { chat: { ...state.data.chat, status_line: "0 recorded runs" } },
  };
  assert.equal(exportAvailability(empty).available, false);
  assert.match(renderExportMenu(empty), /No saved runs in this chat to export yet\./);
});

test("an active in-memory private run can be exported without persistence", () => {
  const privateState = {
    route: { name: "private", id: "private", query: new Map() },
    data: { route: "private" },
    shortcutOverrides: {},
  };
  const availability = exportAvailability(privateState, "private-run-7");
  assert.equal(availability.available, true);
  assert.equal(availability.target.runId, "private-run-7");
  assert.equal(availability.target.allowLivePrivate, true);
  assert.match(renderExportMenu(privateState, "private-run-7"), /data-action="export-markdown"/);
  const args = exportRequestArgs(privateState, "json", "private-run-7");
  assert.equal(args.args.runId, "private-run-7");
  assert.equal(args.args.allowLivePrivate, true);
});

test("slash commands expose /export markdown and /export json", () => {
  assert.ok(SLASH_COMMANDS.some((item) => item.cmd === "/export markdown"));
  assert.ok(SLASH_COMMANDS.some((item) => item.cmd === "/export json"));
});

test("command palette lists both export commands and disables them honestly", () => {
  const state = chatState();
  const entries = paletteEntries(state);
  const markdown = entries.find((entry) => entry.action === "export-markdown");
  const json = entries.find((entry) => entry.action === "export-json");
  assert.ok(markdown);
  assert.ok(json);
  assert.equal(markdown.disabled, false);
  assert.match(markdown.shortcut, /Shift\+E$/);
  const filtered = filterPaletteEntries(entries, "export");
  assert.equal(filtered.length, 2);
  const html = renderCommandPalette(state, "export", 0);
  assert.match(html, /Export this session as Markdown/);
  assert.match(html, /Export this session as JSON/);
  assert.match(html, /is-selected/);
  const privateState = {
    route: { name: "private", id: "private", query: new Map() },
    data: { route: "private" },
    shortcutOverrides: {},
  };
  const privateEntries = paletteEntries(privateState);
  assert.equal(privateEntries.find((entry) => entry.action === "export-markdown").disabled, true);
  const privateHtml = renderCommandPalette(privateState, "export", 0);
  assert.match(privateHtml, /disabled/);
  assert.match(privateHtml, /Private chats aren&#39;t saved/);
});

test("runSessionExport reports success, cancel and errors", async () => {
  const state = chatState();
  const toasts = [];
  const errors = [];
  const api = {
    exportSession: async (args) => {
      assert.equal(args.format, "markdown");
      return { path: "/tmp/standing-desk.md", filename: "standing-desk.md" };
    },
  };
  const ok = await runSessionExport(state, "markdown", {
    api,
    showToast: (message) => toasts.push(message),
    showError: (error) => errors.push(error),
  });
  assert.equal(ok.ok, true);
  assert.equal(toasts[0], "Exported to /tmp/standing-desk.md");
  const cancelled = await runSessionExport(state, "json", {
    api: { exportSession: async () => ({ cancelled: true }) },
    showToast: (message) => toasts.push(message),
  });
  assert.equal(cancelled.cancelled, true);
  assert.equal(toasts[1], "Export cancelled.");
  const failed = await runSessionExport(state, "json", {
    api: {
      exportSession: async () => {
        throw new Error("daemon offline");
      },
    },
    showError: (error) => errors.push(error),
  });
  assert.equal(failed.ok, false);
  assert.equal(errors.length, 1);
  const unavailable = await runSessionExport(
    { route: { name: "private", id: "private" }, data: {}, shortcutOverrides: {} },
    "markdown",
    { api, showToast: (message) => toasts.push(message), livePrivate: "" },
  );
  assert.equal(unavailable.ok, false);
  assert.match(toasts.at(-1), /Private chats/);
});

test("desktop shell wires the export menu, palette, slash commands and bridge", () => {
  assert.match(readRel("web/src/shell/layout.js"), /renderExportMenu\(state/);
  assert.match(readRel("web/src/shell/keybindings.js"), /openCommandPalette/);
  assert.match(readRel("web/src/shell/keybindings.js"), /export-markdown/);
  assert.match(readRel("web/src/shell/keybindings.js"), /command_palette/);
  assert.match(readRel("web/src/shell/chat-composer-bind.js"), /\/export markdown/);
  assert.match(readRel("web/src/shell/state.js"), /exportSession/);
  assert.match(readRel("src-tauri/src/commands_export.rs"), /pub fn export_session/);
  assert.match(readRel("src-tauri/src/platform.rs"), /choose_save_path/);
});
