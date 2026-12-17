import { escapeHtml } from "../util.js";
import { emptyState, pageHeader } from "../rows.js";
import {
  ACTION_CLASSES,
  capGoverned,
  formatCapInput,
  knownSubtotal,
  rollupKind,
  rollupNote,
  rollupText,
  shortUsd,
  signedUsd,
  usd,
} from "../spend-model.js";
import { compareProviderUsage } from "../spend-reconcile.js";

function short(text, limit = 96) {
  const value = String(text ?? "");
  return value.length > limit ? `${value.slice(0, limit)}…` : value;
}

function groupMeta(scope, group) {
  if (scope === "run") {
    return [group.model, group.provider, group.created_at, group.bot_id]
      .filter(Boolean)
      .map((value) => escapeHtml(value))
      .join(" · ");
  }
  if (scope === "provider" && Array.isArray(group.provider_fields) && group.provider_fields.length) {
    return `provider field: ${escapeHtml(group.provider_fields.join(", "))}`;
  }
  if (scope === "bot") return "Bot attribution from run.started or the cost record";
  if (scope === "day") return "UTC day of the cost record";
  return "";
}

function groupRow(scope, group) {
  const text = rollupText(group);
  const kind = rollupKind(group);
  const subtotal = knownSubtotal(group);
  const id = String(group.scope_id ?? "unknown");
  const label =
    scope === "run"
      ? `<a class="spend-group-id" href="#/runs/${encodeURIComponent(id)}">${escapeHtml(
          short(group.prompt || id),
        )}</a>`
      : `<span class="spend-group-id">${escapeHtml(id)}</span>`;
  const meta = groupMeta(scope, group);
  return `<div class="spend-group-row" data-spend-group="${escapeHtml(scope)}" data-scope-id="${escapeHtml(
    id,
  )}" data-pricing-available="${group.pricing_available === true}" data-unpriced-records="${Number(
    group.unpriced_records || 0,
  )}" data-cost-records="${Number(group.cost_records || 0)}" data-known-subtotal="${
    subtotal === null ? "" : escapeHtml(String(subtotal))
  }" data-spend-kind="${kind}">
    <div class="spend-group-main">${label}${meta ? `<span class="spend-group-meta">${meta}</span>` : ""}</div>
    <div class="spend-group-side">
      <span class="spend-group-total ${kind}" data-group-total title="${escapeHtml(rollupNote(group))}">${escapeHtml(text)}</span>
      ${kind === "unknown" ? `<span class="spend-group-note">Unknown cost, not zero</span>` : ""}
    </div>
  </div>`;
}

function groupList(scope, groups, emptyMessage) {
  if (!Array.isArray(groups) || groups.length === 0) {
    return `<p class="spend-inline-empty" data-spend-empty="${escapeHtml(scope)}">${escapeHtml(emptyMessage)}</p>`;
  }
  return `<div class="spend-group-list">${groups.map((group) => groupRow(scope, group)).join("")}</div>`;
}

function panel(title, body, extra = "") {
  return `<hutch-panel>${extra}<span slot="header" class="panel-title">${escapeHtml(title)}</span>${body}</hutch-panel>`;
}


function renderTodaySummary(spend) {
  const todayKey = new Date().toISOString().slice(0, 10);
  const day = (Array.isArray(spend?.days) ? spend.days : []).find((d) =>
    String(d.scope_id || "").startsWith(todayKey),
  );
  const cap = spend?.caps?.available === true ? spend?.caps?.caps?.per_day_usd : null;
  const known = day && day.pricing_available === true && day.spent_usd !== null && day.spent_usd !== undefined;
  const todayText = !day || Number(day.cost_records || 0) === 0
    ? "No spend today"
    : known
      ? shortUsd(day.spent_usd)
      : "Unknown";
  const pct = known && cap ? Math.min(100, Math.round((Number(day.spent_usd) / Number(cap)) * 100)) : 0;
  const headline = cap !== null && cap !== undefined
    ? `${todayText} of your ${shortUsd(cap)} daily cap`
    : `${todayText} · No daily cap set`;
  return panel(
    "Today",
    `<div class="spend-today-wrap">
      <div class="spend-today-head">
        <strong data-spend-today>${escapeHtml(headline)}</strong>
        ${known && cap ? `<span class="spend-cap-pct">${pct}%</span>` : ""}
      </div>
      ${known && cap ? `<div class="spend-cap-bar" role="img" aria-label="${pct}% of daily cap used"><div class="spend-cap-fill" style="width:${pct}%"></div></div>` : ""}
    </div>`,
  );
}

function renderSevenDayChart(spend) {
  const days = Array.isArray(spend?.days) ? spend.days.slice(0, 7).slice().reverse() : [];
  if (!days.length) return "";
  const values = days.map((d) => (d.pricing_available === true && d.spent_usd !== null ? Number(d.spent_usd) : 0));
  const maxVal = Math.max(0.0001, ...values);
  const cols = days.map((d, idx) => {
    const val = values[idx];
    const h = Math.max(4, Math.round((val / maxVal) * 100));
    const label = String(d.scope_id || "").slice(5) || `D${idx + 1}`;
    return `<div class="spend-day-col" title="${escapeHtml(`${d.scope_id}: ${rollupText(d)}`)}">
      <div class="spend-day-track"><div class="spend-day-bar" style="height:${h}%"></div></div>
      <span class="spend-day-label">${escapeHtml(label)}</span>
    </div>`;
  }).join("");
  return panel("Last 7 days", `<div class="spend-days-chart">${cols}</div>`);
}

function renderTotal(spend) {
  const totals = spend?.totals;
  if (!totals || Number(totals.cost_records || 0) === 0) {
    return panel(
      "Total spend",
      `<p class="spend-inline-empty" data-spend-total-empty>No cost records in the store yet. A grouping with no records stays empty; none are zero-filled.</p>`,
    );
  }
  const kind = rollupKind(totals);
  const subtotal = knownSubtotal(totals);
  return panel(
    "Total spend",
    `<div class="spend-total-row" data-spend-total data-spend-kind="${kind}" data-pricing-available="${
      totals.pricing_available === true
    }" data-unpriced-records="${Number(totals.unpriced_records || 0)}" data-cost-records="${Number(
      totals.cost_records || 0,
    )}" data-known-subtotal="${subtotal === null ? "" : escapeHtml(String(subtotal))}">
      <span class="spend-total-value ${kind}" data-total-text>${escapeHtml(rollupText(totals))}</span>
      <span class="spend-total-note">${escapeHtml(rollupNote(totals))}</span>
    </div>
    <p class="spend-trace-note" data-provider-grouping>Provider grouping uses ${escapeHtml(
      spend.provider_grouping || "serving_endpoint, fallback provider",
    )}. Every figure is Hutch-computed from stored cost records; private cost ticks are included in the figures and private runs are never listed. Nothing is estimated.</p>`,
  );
}

function capRow(key, label, current, value, available) {
  const id = `cap-${key.replace(/[^a-zA-Z0-9_-]/g, "-")}`;
  return `<div class="spend-cap-row" data-cap-row="${escapeHtml(key)}">
    <label class="spend-cap-label" for="${id}">${escapeHtml(label)}</label>
    <span class="spend-cap-current" data-cap-current="${escapeHtml(key)}">${escapeHtml(current)}</span>
    <input class="spend-cap-input" id="${id}" type="text" inputmode="decimal" autocomplete="off"
      data-cap-input="${escapeHtml(key)}" value="${escapeHtml(formatCapInput(value))}"
      placeholder="No cap" aria-label="${escapeHtml(label)} in USD" ${available ? "" : "disabled"} />
  </div>`;
}

function renderCaps(spend) {
  const capsView = spend?.caps;
  const available = capsView?.available === true;
  const caps = capsView?.caps || { per_run_usd: null, per_day_usd: null, per_action_class_usd: {} };
  const governed = capGoverned(spend || {});
  const rows = [
    capRow("per_run_usd", "Per-run cap (USD)", governed.per_run, caps.per_run_usd, available),
    capRow("per_day_usd", "Per-day cap (USD)", governed.per_day, caps.per_day_usd, available),
  ];
  for (const actionClass of ACTION_CLASSES) {
    rows.push(
      capRow(
        `class:${actionClass}`,
        `Action class · ${actionClass} (USD)`,
        governed.action_classes[actionClass],
        caps.per_action_class_usd?.[actionClass] ?? null,
        available,
      ),
    );
  }
  const unavailable = available
    ? ""
    : `<p class="spend-cap-error" data-caps-unavailable role="status">${escapeHtml(
        capsView?.unavailable_reason || "The policy configuration is unavailable; caps are read-only.",
      )}</p>`;
  const body = `${unavailable}
    <p class="spend-trace-note">Each cap sits beside the current spend it governs. Edits go through the channel to policy.json; the policy engine reads the file when a check opens and recomputes spend from the store.</p>
    <div class="spend-cap-list">${rows.join("")}</div>
    <div class="spend-cap-actions">
      <hutch-button kind="primary" size="sm" data-action="save-caps" ${
        available ? "" : "disabled"
      }>Save caps</hutch-button>
      <span class="spend-cap-status" data-cap-save-status role="status" aria-live="polite"></span>
    </div>
    <p class="spend-cap-error" data-cap-error role="alert" hidden></p>`;
  return panel("Budget caps", body);
}

function reconcileBadge(status) {
  if (status === "matched") return `<hutch-badge tone="success" label="Matched"></hutch-badge>`;
  if (status === "mismatch") return `<hutch-badge tone="error" label="Mismatch"></hutch-badge>`;
  if (status === "pending") return `<hutch-badge state="waiting" label="Pending"></hutch-badge>`;
  return `<hutch-badge tone="neutral" label="${escapeHtml(status)}"></hutch-badge>`;
}

function differenceText(result) {
  if (result.status === "mismatch") return signedUsd(result.difference_usd);
  if (result.status === "matched") return signedUsd(result.difference_usd ?? 0);
  if (result.status === "pending") {
    const elapsed =
      result.stable_for_ms === null || result.stable_for_ms === undefined
        ? ""
        : ` Stable for ${Math.floor(Number(result.stable_for_ms) / 1000)} s.`;
    return `Not compared yet — waiting for a 45 s stable window.${elapsed}`;
  }
  return "Not compared";
}

function reconcileRow(label, result) {
  const provider =
    result.provider_usd === null || result.provider_usd === undefined
      ? "Not recorded"
      : usd(result.provider_usd);
  return `<div class="spend-reconcile-row" data-reconcile-row data-reconcile-status="${escapeHtml(
    result.status,
  )}" data-reconcile-id="${escapeHtml(label)}">
    <div class="spend-reconcile-head">
      ${reconcileBadge(result.status)}
      <span class="spend-reconcile-label">${escapeHtml(label)}</span>
    </div>
    <div class="spend-reconcile-fields">
      <div><span>Hutch rollup</span><span data-reconcile-hutch>${escapeHtml(usd(result.hutch_usd))}</span></div>
      <div><span>Provider figure</span><span data-reconcile-provider>${escapeHtml(provider)}</span></div>
      <div><span>Difference</span><span data-reconcile-difference>${escapeHtml(
        differenceText(result),
      )}</span></div>
      ${
        result.settled_by
          ? `<div><span>Settled by</span><span>${escapeHtml(result.settled_by)}</span></div>`
          : ""
      }
    </div>
    ${
      result.status === "mismatch"
        ? `<p class="spend-mismatch-note">A mismatch is shown as a mismatch and never absorbed into Hutch's figure. Hutch's computed rollup remains the cost of record.</p>`
        : ""
    }
  </div>`;
}

function renderReconciliation(spend) {
  const live = spend?.provider_reconciliation || {
    active: false,
    reason: "Connect OpenRouter or record a run with provider billing metadata to compare figures.",
  };
  let liveBody;
  if (live.active === true && Array.isArray(live.records) && live.records.length) {
    liveBody = live.records
      .map((record) => {
        const result = compareProviderUsage({ ...record, now: record.now || new Date().toISOString() });
        return reconcileRow(record.bot_id || record.label || "Bot", result);
      })
      .join("");
  } else {
    liveBody = `<div class="spend-inactive" data-reconcile-live="inactive">
      <hutch-badge tone="neutral" label="No comparison yet"></hutch-badge>
      <p>${escapeHtml(live.reason || "No live provider usage is recorded.")}</p>
      <p class="spend-trace-note">Hutch's computed rollup is the cost of record. A provider's figure is a cross-check only; any mismatch is surfaced directly.</p>
    </div>`;
  }
  return panel("OpenRouter reconciliation", `<div class="spend-reconcile-live" data-reconcile-live-section>${liveBody}</div>`);
}

function keyLimitTable(records) {
  const rows = records
    .map(
      (record) => `<div class="spend-key-row" data-key-limit-row>
        <span class="spend-key-bot">${escapeHtml(record.bot_id || "unknown")}</span>
        <span class="spend-key-ref">${escapeHtml(record.key_ref || "no key ref")}</span>
        <span>Provider limit ${escapeHtml(usd(record.provider_spend_limit_usd))}</span>
        <span>Enforced by ${escapeHtml(record.limit_enforced_by || "unknown")}</span>
        <span>Hutch cap ${escapeHtml(
          record.hutch_cap_usd === null || record.hutch_cap_usd === undefined
            ? "No cap"
            : usd(record.hutch_cap_usd),
        )}</span>
      </div>`,
    )
    .join("");
  return `<div class="spend-key-list">${rows}</div>`;
}

function renderKeyLimits(spend) {
  const live = spend?.provider_key_limits || {
    active: false,
    records: [],
    reason: "The provider key limits route is unavailable.",
  };
  const records = Array.isArray(live.records) ? live.records : [];
  let liveBody;
  if (live.active === true && records.length) {
    liveBody = `${keyLimitTable(records)}
      <p class="spend-trace-note">From provider configuration records (${escapeHtml(
        live.source || "/v1/providers/keys",
      )}). A provider-side limit is a configured backstop beside Hutch's caps, not live usage.</p>`;
  } else if (live.active === true) {
    liveBody = `<p class="spend-inactive" data-key-limits-live="empty">No per-bot provisioning keys are configured. Provider-side limits sit beside Hutch's caps as a backstop, never a replacement.</p>`;
  } else {
    liveBody = `<p class="spend-inactive" data-key-limits-live="unavailable">${escapeHtml(
      live.reason || "The provider key limits route is unavailable.",
    )}</p>`;
  }
  return panel("Provider key limits", liveBody);
}

export function renderSpend(spend, error = "") {
  const available = !error && spend?.available === true;
  const unavailable = !available
    ? `<div data-spend-unavailable>${emptyState(
        "Spend could not be read",
        error || spend?.unavailable_reason || "The engine service is not connected.",
      )}</div>`
    : "";
  const header = pageHeader(
    "Spend",
    "Today, by assistant and service, with limits. Every figure is computed by Hutch from the transcript store; unknown cost is never zero.",
    `<a class="row-action" href="#/runs">Receipts</a>`,
  );
  const views = available
    ? `${renderTodaySummary(spend)}
      ${renderSevenDayChart(spend)}
      <div class="spend-grid">
        ${panel("By assistant", groupList("bot", spend.bots, "No assistant spend recorded."))}
        ${panel("By AI service", groupList("provider", spend.providers, "No provider spend recorded."))}
        ${panel("By day", groupList("day", spend.days, "No day spend recorded."))}
        ${panel("By run", groupList("run", spend.runs, "No run spend recorded."))}
      </div>
      ${renderTotal(spend)}`
    : "";
  return `<section class="spend-view" data-spend-view data-spend-available="${
    available ? "true" : "false"
  }" data-save-state="idle">
    ${header}
    ${unavailable}
    ${views}
    <div class="spend-caps-grid">
      ${renderCaps(spend)}
      ${renderKeyLimits(spend)}
    </div>
    ${renderReconciliation(spend)}
  </section>`;
}
