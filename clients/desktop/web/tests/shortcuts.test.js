import test from "node:test";
import assert from "node:assert/strict";
import {
  SHORTCUT_CATALOG,
  comboFromEvent,
  effectiveBindings,
  findConflict,
  findMatchedAction,
  formatCombo,
} from "../src/shell/shortcuts.js";

test("catalog includes all expected Figma 47 shortcuts and overrides work", () => {
  assert.equal(SHORTCUT_CATALOG.length, 31);
  assert.ok(SHORTCUT_CATALOG.some((item) => item.id === "command_palette"));
  assert.ok(SHORTCUT_CATALOG.some((item) => item.id === "export_markdown"));
  const bindings = effectiveBindings({ search: "Mod+P", talk: null });
  assert.equal(bindings.search, "Mod+P");
  assert.equal(bindings.talk, null);
  assert.equal(bindings.new_chat, "Mod+N");
});

test("formatCombo switches cleanly between macOS and Linux/Windows", () => {
  assert.equal(formatCombo("Mod+K", true), "⌘K");
  assert.equal(formatCombo("Alt+Mod+ArrowDown", true), "⌥⌘↓");
  assert.equal(formatCombo("Mod+Enter", true), "⌘↵");
  assert.equal(formatCombo("Mod+K", false), "Ctrl+K");
  assert.equal(formatCombo("Alt+Mod+ArrowDown", false), "Alt+Ctrl+↓");
  assert.equal(formatCombo("Mod+Enter", false), "Ctrl+Enter");
});

test("findConflict detects duplicate combos while ignoring self", () => {
  const bindings = effectiveBindings({});
  const clash = findConflict("search", "Mod+N", bindings);
  assert.equal(clash?.id, "new_chat");
  assert.equal(findConflict("search", "Mod+K", bindings), null);
});

test("safety rule: Mod+Enter never fires approve_once from composer or inputs", () => {
  const bindings = effectiveBindings({});
  const makeEvent = (target, composedPath) => ({
    key: "Enter",
    metaKey: true,
    ctrlKey: false,
    altKey: false,
    shiftKey: false,
    target,
    composedPath: () => composedPath,
  });

  const textareaEvent = makeEvent({ tagName: "TEXTAREA" }, [{ tagName: "TEXTAREA" }]);
  assert.equal(findMatchedAction(textareaEvent, bindings), null);

  const composerEvent = makeEvent({ tagName: "HUTCH-COMPOSER" }, [{ tagName: "HUTCH-COMPOSER" }]);
  assert.equal(findMatchedAction(composerEvent, bindings), null);

  const approvalNode = { tagName: "HUTCH-APPROVAL-CARD" };
  const approvalEvent = makeEvent(approvalNode, [approvalNode]);
  const matched = findMatchedAction(approvalEvent, bindings);
  assert.equal(matched?.action, "approve_once");
  assert.equal(matched?.approvalNode, approvalNode);
});

test("captured combos use the catalog order so conflict detection matches defaults", () => {
  const event = { key: "N", altKey: false, shiftKey: true, metaKey: false, ctrlKey: true };
  assert.equal(comboFromEvent(event), "Mod+Shift+N");
  const altDown = { key: "ArrowDown", altKey: true, shiftKey: false, metaKey: true, ctrlKey: false };
  assert.equal(comboFromEvent(altDown), "Alt+Mod+ArrowDown");
});
