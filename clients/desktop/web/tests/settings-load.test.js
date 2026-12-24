import test from "node:test";
import assert from "node:assert/strict";
import { renderSettings } from "../src/shell/views/settings.js";

function page(extras = {}) {
  return renderSettings(
    { version: "1.0.0" },
    { state: "running" },
    "dark",
    { memory: {}, data_location: "/data", export_root: "/data/export", keychain_service: "hutch" },
    {},
    "",
    { tab: "rules", preferences: {}, standingRules: [], channels: {}, modelsCatalog: {}, pairedPhones: [], assistants: [], ...extras },
  );
}

function tab(html, id) {
  const start = html.indexOf(`data-settings-tab="${id}"`);
  assert.notEqual(start, -1, `no ${id} tab`);
  const end = html.indexOf("</section>", start);
  return html.slice(start, end);
}

test("settings renders at all with this fixture", () => {
  assert.match(page(), /data-settings-view/);
});

test("a standing rules list that failed to load shows the error and no empty-list text", () => {
  const html = page({ loadErrors: { rules: "Standing rules could not be read: rule store is locked" } });
  const rules = tab(html, "rules");
  assert.match(rules, /role="alert"[^>]*>[^<]*Can't load standing rules[^<]*rule store is locked/);
  assert.ok(!/No standing rules|no rules/i.test(rules), "must not also claim there are none");
});

test("a failed phones, channels or account load replaces that tab's empty state with the error", () => {
  const html = page({
    loadErrors: {
      phone: "Paired phones could not be read: x",
      channels: "Channels could not be read: y",
      relay: "The Relay account could not be read: z",
    },
  });
  assert.match(tab(html, "phone"), /Can't load paired phones[^<]*x/);
  assert.match(tab(html, "channels"), /Can't load channels[^<]*y/);
  assert.match(tab(html, "relay"), /Can't load the Relay account[^<]*z/);
});

test("a failed model catalog is a warning above the model and connection controls, which stay usable", () => {
  const html = page({ loadErrors: { models: "The model list could not be read: q" } });
  for (const id of ["models", "connections"]) {
    assert.match(tab(html, id), /Can't load the model list[^<]*q/);
  }
  assert.match(tab(html, "models"), /settings-select|data-pref-input/);
});

test("tabs that loaded fine show no error", () => {
  const html = page({ loadErrors: { rules: "x" } });
  assert.ok(!/data-load-error="phone"/.test(html));
  assert.ok(!/data-load-error="channels"/.test(html));
});
