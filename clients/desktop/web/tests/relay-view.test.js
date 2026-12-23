import test from "node:test";
import assert from "node:assert/strict";
import { renderRelayTab } from "../src/shell/views/settings-relay.js";

function activeAccount() {
  return {
    linked: true,
    device_id: "desktop-1",
    entitlement: {
      active: true,
      relay_enabled: true,
      sync_enabled: true,
      plan: "relay_monthly",
      plan_name: "Relay + Sync monthly",
      price_label: "$9 a month",
      status: "active",
      household: {
        desktops_used: 1,
        desktops_limit: 3,
        phones_used: 1,
        phones_limit: 5,
        devices: [
          { device_id: "desktop-1", kind: "desktop", name: "Sam's computer" },
          { device_id: "phone-1", kind: "phone", name: "Sam's iPhone" },
        ],
      },
    },
  };
}

test("Desktop 19 renders the plan, household and through-the-relay cards", () => {
  const html = renderRelayTab(activeAccount());
  assert.match(html, /data-relay-state="active"/);
  assert.match(html, /Your plan/);
  assert.match(html, /Household/);
  assert.match(html, /What goes through the relay/);
  assert.match(html, /\$9 a month/);
  assert.match(html, /Approvals and job updates/);
  assert.match(html, /Files/);
  assert.match(html, /Never/);
});

test("Desktop 19b renders the lapsed state with what stops and what keeps working", () => {
  const account = activeAccount();
  account.entitlement.active = false;
  account.entitlement.relay_enabled = false;
  account.entitlement.sync_enabled = false;
  account.entitlement.status = "refunded";
  account.entitlement.stopped_at = 1767225600;
  account.entitlement.stop_reason = "refunded";
  const html = renderRelayTab(account);
  assert.match(html, /data-relay-state="stopped"/);
  assert.match(html, /data-relay-lapsed="true"/);
  assert.match(html, /Relay and Sync stopped on/);
  assert.match(html, /Everything on your computers still works/);
  assert.match(html, /Stopped until you renew/);
  assert.match(html, /Phones away from home/);
  assert.match(html, /Still working/);
  assert.match(html, /Jobs, assistants and approvals at your desk/);
  assert.match(html, /Nothing is deleted/);
  assert.equal(html.includes("not built in this build"), false);
});

test("an unlinked computer shows the free home-network plan and gated relay rows off", () => {
  const html = renderRelayTab(null);
  assert.match(html, /data-relay-state="active"/);
  assert.match(html, /connect directly for free/);
  assert.match(html, /Off/);
  assert.match(html, /Never/);
});

function stoppedAccount() {
  const account = activeAccount();
  account.entitlement.active = false;
  account.entitlement.relay_enabled = false;
  account.entitlement.status = "canceled";
  account.entitlement.stopped_at = "2026-12-01T00:00:00Z";
  account.entitlement.stop_reason = "canceled";
  return account;
}

test("Relay offers no Invite control while no daemon route can send an invitation", () => {
  const html = renderRelayTab(activeAccount());
  assert.doesNotMatch(html, /data-relay-invite/);
  assert.doesNotMatch(html, /Invite someone/);
});

test("See phones is the only relay control besides refresh, and it names a real target", () => {
  const html = renderRelayTab(activeAccount());
  const controls = new Set([...html.matchAll(/data-relay-(refresh|see-phones|dismiss|invite)\b/g)].map((m) => m[1]));
  assert.deepEqual([...controls].sort(), ["refresh", "see-phones"]);
});

test("Not now hides the lapsed banner but keeps what stopped and what still works", () => {
  const shown = renderRelayTab(stoppedAccount());
  assert.match(shown, /data-relay-banner/);
  const hidden = renderRelayTab(stoppedAccount(), { dismissed: true });
  assert.doesNotMatch(hidden, /data-relay-banner/);
  assert.match(hidden, /data-relay-stopped-card/);
  assert.match(hidden, /data-relay-working-card/);
  assert.match(hidden, /Nothing is deleted/);
});
