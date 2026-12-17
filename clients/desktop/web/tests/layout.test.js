import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";

const ROOT = path.resolve("clients/desktop");

function readRel(rel) {
  return fs.readFileSync(path.join(ROOT, rel), "utf8");
}

test("chat composer is fixed at bottom and only chat-thread scrolls", () => {
  const composerCss = readRel("web/src/shell/shell-composer.css");
  const viewsCss = readRel("web/src/shell/shell-views.css");
  const drawerCss = readRel("web/src/shell/shell-drawer.css");
  const chromeCss = readRel("web/src/shell/shell-chrome.css");
  const privateCss = readRel("web/src/shell/shell-private.css");
  const privateView = readRel("web/src/shell/private-chat.js");

  assert.doesNotMatch(composerCss, /^\.composer-wrap\s*\{/m);
  const composerView = readRel("web/src/components/composer.js");
  assert.match(composerView, /min-height:\s*var\(--composer-height\)/);
  assert.match(composerView, /max-height:\s*min\(var\(--composer-max-height\),\s*30vh\)/);
  assert.match(composerView, /syncInputHeight\(\)/);
  assert.match(composerView, /\.composer\s*\{[^}]*position:\s*relative/s);
  assert.match(composerView, /\.send-tip\s*\{[^}]*position:\s*absolute[^}]*bottom:\s*calc\(100% \+ var\(--space-8\)\)/s);
  const approvalCard = readRel("web/src/components/approval-card.js");
  assert.match(approvalCard, /\.preview\s*\{[^}]*background:\s*var\(--color-surface-sunken\)[^}]*color:\s*var\(--color-text-primary\)/s);
  assert.doesNotMatch(approvalCard, /\.preview\s*\{[^}]*--color-web-card/s);
  const bubble = readRel("web/src/components/bubble.js");
  assert.match(bubble, /\.paper\s*\{[^}]*background:\s*var\(--color-surface-sunken\)[^}]*color:\s*var\(--color-text-primary\)/s);
  assert.doesNotMatch(bubble, /\.paper\s*\{[^}]*--color-web-card/s);
  const chatBindings = readRel("web/src/shell/chat-bindings.js");
  assert.match(chatBindings, /composerDrafts/);
  assert.match(chatBindings, /drafts\[draftKey\]\s*=/);
  assert.match(viewsCss, /\.chat-view\s*\{[^}]*overflow:\s*hidden/s);
  assert.match(viewsCss, /\.chat-thread\s*\{[^}]*min-height:\s*0[^}]*overflow-y:\s*auto/s);
  assert.match(viewsCss, /\.composer-wrap\s*\{[^}]*flex:\s*none/s);
  assert.doesNotMatch(viewsCss, /\.composer-wrap\s*\{[^}]*position:\s*sticky/s);
  assert.match(drawerCss, /\.chat-shell-split\s*\{[^}]*overflow:\s*hidden/s);
  assert.match(chromeCss, /\.shell-main\[data-layout="split"\]\s*\{[^}]*overflow:\s*hidden/s);

  assert.match(privateView, /class="private-scroll"/);
  assert.match(privateView, /class="private-composer-wrap"/);
  assert.match(privateCss, /\.private-chat\s*\{[^}]*overflow:\s*hidden/s);
  assert.match(privateCss, /\.private-scroll\s*\{[^}]*min-height:\s*0[^}]*overflow-y:\s*auto/s);
  assert.match(privateCss, /\.private-composer-wrap\s*\{[^}]*flex:\s*none/s);
});

test("split-pane views constrain outer container and scroll inner panes", () => {
  const peopleCss = readRel("web/src/shell/shell-people.css");
  const appearanceCss = readRel("web/src/shell/shell-appearance.css");
  const feedCss = readRel("web/src/shell/shell-feed.css");
  const filesCss = readRel("web/src/shell/shell-files.css");

  assert.match(peopleCss, /\.assistants-layout\s*\{[^}]*overflow:\s*hidden/s);
  assert.match(peopleCss, /\.assistant-list\s*\{[^}]*overflow-y:\s*auto/s);
  assert.match(peopleCss, /\.assistant-detail\s*\{[^}]*overflow-y:\s*auto/s);
  assert.match(appearanceCss, /\.settings-layout\s*\{[^}]*overflow:\s*hidden/s);
  assert.match(appearanceCss, /\.settings-content\s*\{[^}]*overflow-y:\s*auto/s);
  assert.match(feedCss, /\.feed-layout\s*\{[^}]*overflow:\s*hidden/s);
  assert.match(feedCss, /\.feed-main\s*\{[^}]*overflow-y:\s*auto/s);
  assert.match(filesCss, /\.file-layout\s*\{[^}]*overflow:\s*hidden/s);
  assert.match(filesCss, /\.file-article\s*\{[^}]*overflow-y:\s*auto/s);
});

test("no fixture stores or seed references remain in runtime source", () => {
  assert.equal(fs.existsSync(path.join(ROOT, "src-tauri/fixtures/seed.json")), false);
  assert.equal(fs.existsSync(path.join(ROOT, "src-tauri/src/fixtures")), false);
  assert.equal(fs.existsSync(path.join(ROOT, "web/src/shell/spend-fixtures.js")), false);

  const mainRs = readRel("src-tauri/src/main.rs");
  const commandsRs = readRel("src-tauri/src/commands.rs");
  const spendJs = readRel("web/src/shell/views/spend.js");
  assert.doesNotMatch(mainRs, /FixtureStore|mod fixtures|seed\.json/);
  assert.doesNotMatch(commandsRs, /FixtureStore|use_fixtures|seed\.json/);
  assert.doesNotMatch(spendJs, /spend-fixtures|spend-fixture-preview|KEY_LIMIT_FIXTURES/);
});
