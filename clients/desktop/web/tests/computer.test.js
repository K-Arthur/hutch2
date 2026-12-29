import test from "node:test";
import assert from "node:assert/strict";
import { renderComputerAccess, renderComputerSettings, renderScreen } from "../src/shell/views/computer.js";

const diagnostics = { rows: [
  { id: "this_computer", title: "This computer", state: "ok", detail: "linux · X11 session." },
  { id: "desktop", title: "Desktop control", state: "unavailable", detail: "Not in this version." },
  { id: "browser_helper", title: "Browser helper", state: "needs", detail: "Not installed. Install it with `hutch-daemon computer install`." },
  { id: "chrome", title: "Chrome for Testing", state: "checking", detail: "Checking Chrome." },
] };

test("settings list what browser use needs and the browsers open now (Figma AG03, AH06)", () => {
  const html = renderComputerSettings({ diagnostics, sessions: [{ bot_id: "research", busy: false, url: "https://shop.example.com/" }], assistants: [{ id: "research", name: "Research" }] });
  assert.match(html, /data-computer-row="browser_helper"[\s\S]*Needs you/);
  assert.match(html, /Desktop control[\s\S]*Not in this version/);
  assert.match(html, /data-computer-refresh>Check again/);
  assert.match(html, /data-computer-row="chrome" data-computer-state="checking"/);
  assert.match(html, /Research’s browser[\s\S]*On https:\/\/shop\.example\.com\//);
  assert.match(html, /data-computer-stop="research" aria-label="Stop Research’s browser">Stop/);
  assert.match(renderComputerSettings({ diagnostics, sessions: [] }), /None\. An agent’s browser opens/);
  assert.match(renderComputerSettings({ error: "engine offline" }), /Can't read computer use\. engine offline/);
});

const access = {
  agent_id: "research", browser: true, desktop: false, level: 0,
  profile: { exists: true, bytes: 48234496, open: false },
  allowed_sites: [
    { value: "shop.example.com", include_subdomains: true, added_at: "2026-12-20T09:00:00Z", allowed_by_policy: true },
    { value: "docs.python.org", include_subdomains: false, added_at: "2026-12-18T09:00:00Z", allowed_by_policy: true },
  ],
  outside_list: "refused",
};

test("an agent's computer access shows the switches, levels, profile and sites (Figma AG05)", () => {
  const html = renderComputerAccess(access, { name: "Research" });
  assert.match(html, /aria-checked="true" aria-label="Browser for Research" data-computer-browser="true"/);
  assert.match(html, /aria-label="Desktop for Research" disabled/);
  assert.match(html, /Level 0<\/span><strong>Hutch browser/);
  assert.match(html, /data-unavailable="true"[\s\S]*Your desktop/);
  assert.match(html, /46\.0 MB in Hutch’s data folder, never synced\./);
  assert.match(html, /data-computer-clear aria-label="Clear Research’s browser profile">Clear/);
  assert.match(html, /shop\.example\.com<\/span><span class="setting-note">and its subdomains · added 20 Dec/);
  assert.match(html, /docs\.python\.org<\/span><span class="setting-note">exact host · added 18 Dec/);
  assert.match(html, /Any other site is refused/);
});

test("an open browser's profile cannot be cleared, and a read-only agent has no controls", () => {
  assert.match(renderComputerAccess({ ...access, profile: { exists: true, bytes: 10, open: true } }), /data-computer-clear[^>]*disabled/);
  const readOnly = renderComputerAccess(access, { name: "Research" }, false);
  assert.ok(!readOnly.includes("data-computer-clear"));
  assert.match(readOnly, /data-computer-browser="true" disabled/);
  assert.match(renderComputerAccess({ ...access, allowed_sites: [] }), /can open nothing/);
  assert.match(renderComputerAccess({ ...access, policy_unavailable: "workspace is missing" }), /Your policy can’t be read, so the browser opens nothing\. workspace is missing/);
});

test("allowed sites show how each was added and an add site action (Figma AG05)", () => {
  const withSites = {
    ...access,
    allowed_sites: [
      { value: "shop.example.com", include_subdomains: true, added_at: "2026-12-20T09:00:00Z", allowed_by_policy: true },
      { value: "docs.python.org", include_subdomains: false, added_at: "2026-12-18T09:00:00Z", allowed_by_policy: true },
      { value: "outside.example.com", include_subdomains: true, added_at: "2026-12-17T09:00:00Z", allowed_by_policy: false },
    ],
  };
  const html = renderComputerAccess(withSites, { name: "Research" });
  assert.match(html, /data-computer-add-site[^>]*>Add site</);
  assert.match(html, /shop\.example\.com[\s\S]*and its subdomains · added 20 Dec/);
  assert.match(html, /docs\.python\.org[\s\S]*exact host · added 18 Dec/);
  assert.match(html, /outside\.example\.com[\s\S]*stays refused/);
  assert.match(html, /data-computer-remove="shop\.example\.com"/);
  const readOnly = renderComputerAccess(withSites, { name: "Research" }, false);
  assert.ok(!readOnly.includes("data-computer-add-site"));
  assert.ok(!readOnly.includes("data-computer-remove"));
});

test("a run's browser steps say what each was and what came of it (Figma AH05)", () => {
  const html = renderScreen({ rows: [
    { kind: "session", at: "2026-12-28T10:00:00Z", sentence: "The browser started" },
    { kind: "step", at: "2026-12-28T10:00:01Z", tool: "computer_open", class: "network", sentence: "Open http://127.0.0.1/", outcome: "done" },
    { kind: "step", at: "2026-12-28T10:00:05Z", tool: "computer_click", class: "pay", sentence: "Click “Place order”", outcome: "refused" },
    { kind: "step", at: "2026-12-28T10:00:07Z", tool: "computer_tabs", class: "network", sentence: "Open https://shop.example.com/ in a new tab", outcome: "done" },
    { kind: "skipped", at: "2026-12-28T10:00:06Z", sentence: "Skipped: secret field" },
  ] });
  assert.match(html, /Open a page<\/strong><span class="setting-note"> · network/);
  assert.match(html, /Tabs<\/strong><span class="setting-note"> · network/);
  assert.match(html, /data-tone="ok"><\/span>Done/);
  assert.match(html, /Click<\/strong>[\s\S]*data-tone="bad"><\/span>Refused/);
  assert.match(html, /Skipped: secret field/);
  assert.match(renderScreen({ private: true, rows: [] }), /Private run/);
  assert.match(renderScreen({ rows: [] }), /No browser steps/);
});

test("what the computer screens show is escaped", () => {
  const nasty = "<img src=x>";
  const all = [
    renderComputerSettings({ diagnostics: { rows: [{ id: nasty, title: nasty, state: "ok", detail: nasty }] }, sessions: [{ bot_id: nasty, url: nasty }] }),
    renderComputerAccess({ ...access, agent_id: nasty, allowed_sites: [{ value: nasty }] }, { name: nasty }),
    renderScreen({ rows: [{ kind: "step", tool: nasty, class: nasty, sentence: nasty, outcome: nasty }] }),
  ].join("");
  assert.ok(!all.includes("<img"), all);
});
