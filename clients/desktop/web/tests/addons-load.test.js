import test from "node:test";
import assert from "node:assert/strict";
import { renderAddons } from "../src/shell/views/addons.js";

const empty = { skills: [], mcp_servers: [] };

test("add-ons whose catalog could not be read say so instead of listing none", () => {
  const html = renderAddons(empty, null, "The skills list could not be read: engine not connected");
  assert.match(html, /role="alert"[^>]*>[^<]*Can't load add-ons[^<]*engine not connected/);
  assert.ok(!html.includes("No skills installed yet"));
  assert.ok(!html.includes("No specialist tool servers"));
  assert.ok(!html.includes("Nothing added yet"), "the badge must not claim nothing is installed");
});

test("a catalog that loaded and is empty still says nothing is installed", () => {
  const html = renderAddons(empty, null, "");
  assert.match(html, /No skills installed yet/);
  assert.match(html, /Nothing added yet/);
  assert.ok(!html.includes("Can't load add-ons"));
});
