import test from "node:test";
import assert from "node:assert/strict";
import {
  SLASH_COMMANDS,
  detectComposerTrigger,
  renderCapPopover,
  renderMentionPopover,
  renderModelPopover,
} from "../src/shell/composer-popovers.js";

test("detectComposerTrigger parses slash commands and @ mentions cleanly", () => {
  assert.deepEqual(detectComposerTrigger("/mo", 3), { kind: "slash", query: "mo" });
  assert.deepEqual(detectComposerTrigger("/model extra", 12), null);
  assert.deepEqual(detectComposerTrigger("Ask @scout", 10), { kind: "mention", query: "scout" });
  assert.deepEqual(detectComposerTrigger("hello world", 11), null);
  assert.ok(SLASH_COMMANDS.some((c) => c.cmd === "/private"));
  assert.ok(SLASH_COMMANDS.some((c) => c.cmd === "/model"));
});

test("composer popovers render real catalogs and safe markup", () => {
  const mention = renderMentionPopover(
    [{ id: "mail", name: "Mail", resident: "bean", role: "Email" }],
    "ma",
  );
  assert.match(mention, /data-pick-mention="mail"/);
  assert.match(mention, /Mail/);

  const model = renderModelPopover(
    {
      providers: [
        {
          id: "openrouter",
          name: "OpenRouter",
          configured: true,
          models: ["deepseek/model"],
        },
      ],
      local: { ollama: { models: [{ id: "qwen3", size: "4 GB" }] }, lmstudio: { models: [] } },
    },
    { selectedModel: "qwen3", runMode: "local_only", query: "" },
  );
  assert.match(model, /data-pick-model="qwen3"/);
  assert.match(model, /data-pick-model="deepseek\/model"/);
  assert.match(model, /data-pick-run-mode="local_only" aria-pressed="true"/);

  const cap = renderCapPopover("0.50");
  assert.match(cap, /data-pick-cap="0.50" aria-pressed="true"/);
});
