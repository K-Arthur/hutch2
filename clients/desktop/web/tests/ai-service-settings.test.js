import test from "node:test";
import assert from "node:assert/strict";
import { renderModelsTab } from "../src/shell/views/settings-work.js";

const catalog = {
  providers: [
    { id: "ollama", name: "Ollama", kind: "ollama", configured: true, selected: true, status: "connected" },
    { id: "groq", name: "Groq", kind: "other", configured: false, selected: false, status: "no_key" },
    { id: "openrouter", name: "OpenRouter", kind: "other", configured: true, selected: false, status: "connected" },
  ],
  local: { ollama: { running: true, models: [{ id: "qwen3:4b", size: "2.5 GB" }] } },
};

function panel(html, marker) {
  const start = html.indexOf(marker);
  return html.slice(start, html.indexOf("</hutch-panel>", start));
}

test("the AI service tab says what Hutch uses now in plain words", () => {
  const html = renderModelsTab({}, catalog, { word: "Hutch is running", pid: 4321 });
  const now = panel(html, "data-ai-service-now");
  assert.match(now, /AI on this computer/);
  assert.match(now, /qwen3:4b · free · nothing leaves this computer/);
  assert.match(now, /data-ai-state="in-use"/);
  assert.match(now, /Free AI account/);
  assert.match(now, /OpenRouter · you pay them directly/);
  assert.doesNotMatch(now, /zeroclaw|daemon|provider|\bmcp\b/i);
  assert.match(html, /Let Hutch choose/);
});

test("technical names sit under Advanced", () => {
  const html = renderModelsTab({}, catalog, { word: "Hutch is running", pid: 4321 });
  const advanced = panel(html, "data-ai-service-advanced");
  assert.match(advanced, /Providers and routing/);
  assert.match(advanced, /ZeroClaw/);
  assert.match(advanced, /hutch-daemon · process 4321/);
  assert.match(advanced, /MCP servers/);
});

test("with nothing set up, each row offers to set it up", () => {
  const html = renderModelsTab({}, { providers: [], local: {} }, null);
  const now = panel(html, "data-ai-service-now");
  assert.doesNotMatch(now, /data-ai-state=/);
  assert.match(now, /Needs the free Ollama app/);
  assert.match(now, />Add</);
});
