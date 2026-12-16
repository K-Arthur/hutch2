import test from "node:test";
import assert from "node:assert/strict";
import { SLASH_COMMANDS, detectComposerTrigger } from "../src/shell/composer-popovers.js";
import { clearPrivateSession, createPrivateSession } from "../src/shell/private-chat.js";

test("detectComposerTrigger parses slash commands and @ mentions cleanly", () => {
  assert.deepEqual(detectComposerTrigger("/mo", 3), { kind: "slash", query: "mo" });
  assert.deepEqual(detectComposerTrigger("/model extra", 12), null);
  assert.deepEqual(detectComposerTrigger("Ask @scout", 10), { kind: "mention", query: "scout" });
  assert.deepEqual(detectComposerTrigger("hello world", 11), null);
  assert.ok(SLASH_COMMANDS.some((c) => c.cmd === "/private"));
  assert.ok(SLASH_COMMANDS.some((c) => c.cmd === "/model"));
});

test("private chat session stays in memory and resets completely", () => {
  const state = { privateSession: createPrivateSession("default") };
  assert.equal(state.privateSession.id, "private");
  assert.equal(state.privateSession.assistantId, "default");
  assert.deepEqual(state.privateSession.messages, []);
  state.privateSession.messages.push({ kind: "user", text: "secret" });
  clearPrivateSession(state);
  assert.equal(state.privateSession, null);
});
