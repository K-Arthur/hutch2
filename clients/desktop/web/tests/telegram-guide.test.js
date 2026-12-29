import test from "node:test";
import assert from "node:assert/strict";
import { renderTelegramGuide } from "../src/shell/settings-telegram-guide.js";

test("the Telegram guide walks through BotFather in four plain steps", () => {
  const html = renderTelegramGuide({});
  assert.equal((html.match(/class="tg-step"/g) || []).length, 4);
  assert.match(html, /@BotFather/);
  assert.match(html, /data-tg-open/);
  assert.match(html, /name="token"[^>]*type="password"|type="password"[^>]*name="token"/);
  assert.match(html, /data-tg-find/);
  assert.match(html, /Approvals never happen in Telegram/);
  assert.match(html, /WhatsApp isn(&#39;|')t offered yet/);
  const visible = html.replace(/<details class="tg-advanced">[\s\S]*<\/details>/, "");
  assert.doesNotMatch(visible, /daemon|zeroclaw|provider|keychain:/i);
  assert.match(html, /<details class="tg-advanced">[\s\S]*keychain:hutch\/telegram\/bot-token/);
});

test("a saved setup keeps its code and shows who it is paired with", () => {
  const html = renderTelegramGuide({ enabled: true, token_in_keychain: true, paired_user_id: "222" });
  assert.match(html, /Saved\. Paste it again only to change it/);
  assert.match(html, /Paired with Telegram account 222/);
  assert.match(html, /name="paired_user_id" value="222"/);
});
