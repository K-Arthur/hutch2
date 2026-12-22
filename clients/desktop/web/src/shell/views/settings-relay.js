import { escapeHtml } from "../util.js";

function entitlementOf(account) {
  return account?.entitlement || {};
}

function isStopped(account, ent) {
  if (!account?.linked) return false;
  if (ent.relay_enabled) return false;
  if (ent.status === "active" && ent.stop_reason === "supporter_no_features") return false;
  if (["refunded", "canceled", "past_due", "lapsed", "trial_ended", "inactive"].includes(ent.status)) {
    return true;
  }
  return ent.stopped_at != null && ent.stop_reason != null && ent.stop_reason !== "no_account";
}

function stoppedDate(stoppedAt) {
  if (!stoppedAt) return "";
  const date = new Date(Number(stoppedAt) * 1000);
  if (Number.isNaN(date.getTime())) return "";
  return date.toLocaleDateString("en-US", { day: "numeric", month: "long", year: "numeric" });
}

function cardHead(title, meta = "") {
  return `<div class="relay-card-head"><span class="relay-card-title">${escapeHtml(title)}</span>${
    meta ? `<span class="relay-card-meta">${escapeHtml(meta)}</span>` : ""
  }</div>`;
}

function relayRow({ icon, title, subtitle = "", trailing = "", tone = "" }) {
  return `<div class="relay-row" data-relay-row>
    <div class="relay-row-icon"><hutch-icon name="${escapeHtml(icon)}" size="sm"></hutch-icon></div>
    <div class="relay-row-text">
      <span class="relay-row-title">${escapeHtml(title)}</span>
      ${subtitle ? `<span class="relay-row-sub">${escapeHtml(subtitle)}</span>` : ""}
    </div>
    ${trailing ? `<div class="relay-row-trailing">${trailing}</div>` : ""}
  </div>`;
}

function statusText(text, tone) {
  return `<span class="relay-status ${escapeHtml(tone)}">${escapeHtml(text)}</span>`;
}

function planLabel(account, ent) {
  if (!account?.linked) return "Relay and Sync · not set up";
  if (ent.relay_enabled) return `Relay and Sync · ${ent.plan_name || "active"}`;
  if (ent.supporter) return "Relay and Sync · Supporter";
  if (ent.plan) return `Relay and Sync · ${ent.plan_name || ent.plan}`;
  return "Relay and Sync · not subscribed";
}

function householdRows(account, ent) {
  const household = ent.household || {};
  const devices = Array.isArray(household.devices) ? household.devices : [];
  const desktops = devices.filter((device) => device.kind === "desktop");
  const phones = devices.filter((device) => device.kind === "phone");
  const rows = [];
  if (desktops.length === 0) {
    rows.push(
      relayRow({
        icon: "monitor",
        title: "This computer",
        subtitle: "Hutch running on your home network for free",
        trailing: statusText("Online", "success"),
      }),
    );
  }
  for (const device of desktops) {
    const current = account?.device_id && device.device_id === account.device_id;
    rows.push(
      relayRow({
        icon: "monitor",
        title: current ? `${device.name} · this one` : device.name,
        subtitle: current ? "Hutch running" : "Paired to this household",
        trailing: statusText(current ? "Online" : "Paired", current ? "success" : "muted"),
      }),
    );
  }
  if (phones.length > 0) {
    const names = phones.map((phone) => phone.name).join(", ");
    rows.push(
      relayRow({
        icon: "phone",
        title: `${phones.length} ${phones.length === 1 ? "phone" : "phones"}`,
        subtitle: `${names}. Each approves for its own owner.`,
        trailing: '<hutch-button size="sm" kind="ghost" data-relay-see-phones>See phones</hutch-button>',
      }),
    );
  }
  rows.push(
    relayRow({
      icon: "plus",
      title: "Invite someone to your household",
      subtitle: "They get their own Hutch, chats and approvals. Nothing is shared unless they share it.",
      trailing: '<hutch-button size="sm" kind="secondary" data-relay-invite>Invite</hutch-button>',
    }),
  );
  return rows.join("");
}

function renderActiveView(account, ent) {
  const household = ent.household || {};
  const computers = household.desktops_used || 0;
  const phones = household.phones_used || 0;
  const price = ent.price_label || "$9 a month";
  const approvals = ent.relay_enabled ? "On" : "Off";
  const sync = ent.sync_enabled ? "On" : "Off";
  return `<div class="relay-tab" data-relay-tab data-relay-state="active" data-relay-linked="${
    account?.linked ? "true" : "false"
  }" data-relay-plan="${escapeHtml(ent.plan || "")}" data-relay-active-view>
    <hutch-panel flush>
      <div class="relay-card" data-relay-plan-card>
        ${cardHead("Your plan")}
        <div class="relay-divider"></div>
        <div class="relay-row">
          <div class="relay-row-icon"><hutch-icon name="server" size="sm"></hutch-icon></div>
          <div class="relay-row-text">
            <span class="relay-row-title">${escapeHtml(planLabel(account, ent))}</span>
            <span class="relay-row-sub">For your whole household when you’re away. At home, your devices connect directly for free.</span>
          </div>
          <div class="relay-row-trailing relay-plan-actions">
            <span class="relay-price">${escapeHtml(price)}</span>
            <hutch-button size="sm" kind="secondary" data-relay-refresh>Manage</hutch-button>
          </div>
        </div>
      </div>
    </hutch-panel>
    <hutch-panel flush>
      <div class="relay-card" data-relay-household>
        ${cardHead("Household", `${computers} ${computers === 1 ? "computer" : "computers"} · ${phones} ${
          phones === 1 ? "phone" : "phones"
        }`)}
        <div class="relay-divider"></div>
        ${householdRows(account, ent)}
      </div>
    </hutch-panel>
    <hutch-panel flush>
      <div class="relay-card" data-relay-through>
        ${cardHead("What goes through the relay")}
        <div class="relay-divider"></div>
        ${relayRow({
          icon: "shield",
          title: "Approvals and job updates",
          subtitle: "So your phone works away from home",
          trailing: statusText(approvals, "muted"),
        })}
        ${relayRow({
          icon: "refresh",
          title: "Chats and Activity between your computers",
          subtitle: "Your own computers only, end-to-end encrypted",
          trailing: statusText(sync, "muted"),
        })}
        ${relayRow({
          icon: "folder",
          title: "Files",
          subtitle: "Files stay on the computer that has them, unless you share a link.",
          trailing: statusText("Never", "muted"),
        })}
      </div>
    </hutch-panel>
  </div>`;
}

function renderStoppedView(account, ent) {
  const date = stoppedDate(ent.stopped_at);
  const headline = date ? `Relay and Sync stopped on ${date}` : "Relay and Sync stopped";
  return `<div class="relay-tab" data-relay-tab data-relay-state="stopped" data-relay-lapsed="true" data-relay-linked="${
    account?.linked ? "true" : "false"
  }" data-relay-plan="${escapeHtml(ent.plan || "")}">
    <div class="relay-banner" role="status" data-relay-banner>
      <div class="relay-banner-head">
        <hutch-icon name="alert" size="sm"></hutch-icon>
        <strong>${escapeHtml(headline)}</strong>
      </div>
      <p>Everything on your computers still works, and phones on your home network still connect. Away from home, your phones can’t reach your computers until you renew.</p>
      <div class="relay-banner-actions">
        <hutch-button size="sm" kind="primary" data-relay-refresh>Renew for $9 a month</hutch-button>
        <hutch-button size="sm" kind="ghost" data-relay-dismiss>Not now</hutch-button>
      </div>
    </div>
    <hutch-panel flush>
      <div class="relay-card" data-relay-stopped-card>
        ${cardHead("Stopped until you renew")}
        <div class="relay-divider"></div>
        ${relayRow({
          icon: "phone",
          title: "Phones away from home",
          subtitle: "Approvals wait on your computer until you’re home or you renew",
          trailing: statusText("Stopped", "warning"),
        })}
        ${relayRow({
          icon: "message",
          title: "Channels",
          subtitle: "Telegram and email can’t start work",
          trailing: statusText("Stopped", "warning"),
        })}
        ${relayRow({
          icon: "link",
          title: "Share links",
          subtitle: "Links don’t open while the relay is stopped. They come back when you renew.",
          trailing: statusText("Stopped", "warning"),
        })}
      </div>
    </hutch-panel>
    <hutch-panel flush>
      <div class="relay-card" data-relay-working-card>
        ${cardHead("Still working")}
        <div class="relay-divider"></div>
        ${relayRow({
          icon: "cpu",
          title: "Jobs, assistants and approvals at your desk",
          trailing: statusText("Working", "success"),
        })}
        ${relayRow({
          icon: "compass",
          title: "Feed, routines and local models",
          trailing: statusText("Working", "success"),
        })}
        ${relayRow({
          icon: "home",
          title: "Phones and computers on your home network",
          trailing: statusText("Working", "success"),
        })}
      </div>
    </hutch-panel>
    <p class="relay-footnote" data-relay-nothing-deleted>Nothing is deleted. Your chats, Activity and files stay on each computer.</p>
  </div>`;
}

export function renderRelayTab(account = null) {
  const ent = entitlementOf(account);
  if (isStopped(account, ent)) return renderStoppedView(account, ent);
  return renderActiveView(account, ent);
}
