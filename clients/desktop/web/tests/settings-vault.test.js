import test from "node:test";
import assert from "node:assert/strict";

import { renderVaultTab } from "../src/shell/views/settings-vault.js";
import { renderSettings } from "../src/shell/views/settings.js";

const STATUS = {
  key_present: true,
  key_source: "key_file",
  active_key_id: "mk-0123456789ab",
  cipher: "XChaCha20-Poly1305",
  record_count: 1,
  audit_verified: true,
};

const VAULT = {
  available: true,
  status: STATUS,
  records: [
    {
      id: "openai",
      label: "OpenAI",
      kind: "provider_key",
      owner: "user",
      reference: "vault:user/openai",
      revision: 2,
      revoked: false,
      grants: [],
    },
  ],
  audit: [{ action: "create", actor: "user", record: "openai", outcome: "ok" }],
  capabilities: [{ id: "cap-abc", principal: "bot:alpha", allowed_refs: ["vault:bot/alpha/key"], expires_at: 99 }],
  errors: {},
};

test("the vault tab lists metadata, uses a masked write-only value field and warns when keyless", () => {
  const html = renderVaultTab(VAULT, "", {});
  assert.match(html, /data-vault-settings/);
  assert.match(html, /Master key loaded/);
  assert.match(html, /type="password" name="value"/);
  assert.match(html, /vault:user\/openai/);
  assert.match(html, /data-vault-revoke="openai"/);
  assert.match(html, /data-vault-delete="openai"/);
  assert.match(html, /data-vault-verify/);
  assert.match(html, /data-vault-rotate/);
  assert.doesNotMatch(html, /sk-live/);
  const locked = renderVaultTab({ ...VAULT, status: { ...STATUS, key_present: false, key_error: "the vault master key is not configured" } }, "", {});
  assert.match(locked, /Master key unavailable/);
  assert.match(locked, /disabled>Store secret/);
  const degraded = renderVaultTab({ available: false, reason: "daemon not connected" }, "", {});
  assert.match(degraded, /data-vault-available="false"/);
  assert.match(degraded, /daemon not connected/);
  const failed = renderVaultTab(VAULT, "", { error: "vault_unavailable: nope" });
  assert.match(failed, /role="alert"/);
  assert.match(failed, /vault_unavailable/);
});

test("Settings exposes the Vault tab and only loads vault data for that tab", () => {
  const tabs = renderSettings({}, {}, "dark", { providers: [], memory: {}, data_location: {} }, {}, "", { tab: "vault", vault: VAULT, vaultError: "" });
  assert.match(tabs, /href="#\/settings\/vault"[^>]*aria-current="page">Vault</);
  assert.match(tabs, /data-settings-tab="vault"(?![^>]*hidden)/);
  assert.match(tabs, /data-vault-settings/);
  const other = renderSettings({}, {}, "dark", { providers: [], memory: {}, data_location: {} }, {}, "", { tab: "general", vault: VAULT, vaultError: "" });
  assert.match(other, /data-settings-tab="vault" hidden/);
});
