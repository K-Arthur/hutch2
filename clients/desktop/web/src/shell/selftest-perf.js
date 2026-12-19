function wait(ms) {
  return new Promise((resolve) => window.setTimeout(resolve, ms));
}

function assert(condition, message) {
  if (!condition) throw new Error(message);
}

function round(value) {
  return Math.round(Number(value) * 1000) / 1000;
}

async function waitFor(check, timeout = 8000) {
  const start = Date.now();
  while (Date.now() - start < timeout) {
    const value = check();
    if (value) return value;
    await wait(50);
  }
  throw new Error("Timed out waiting for the shell.");
}

export async function invokeConcurrencyTest(api, steps) {
  await waitFor(() => document.querySelector("[data-engine-badge]"));
  const heavyStart = performance.now();
  let heavyDone = false;
  let heavyResolvedAt = 0;
  const heavy = api.listRuns(50).then((value) => {
    heavyDone = true;
    heavyResolvedAt = performance.now();
    return value;
  });
  await wait(80);
  const cheapStart = performance.now();
  const cheapValue = await api.daemonStatus();
  const cheapMs = performance.now() - cheapStart;
  const cheapDuringHeavy = !heavyDone;
  const cheapResolvedAt = performance.now();
  const heavyValue = await heavy;
  const heavyMs = performance.now() - heavyStart;
  assert(Array.isArray(heavyValue), "the heavy list_runs call returned no list");
  assert(cheapValue && typeof cheapValue === "object", "the cheap daemon_status call returned no view");
  assert(cheapDuringHeavy, `the cheap invoke waited ${round(cheapMs)} ms behind the heavy invoke`);
  steps.push(
    `heavy list_runs ${round(heavyMs)} ms; cheap daemon_status ${round(cheapMs)} ms during heavy`,
  );
  return {
    heavy_ms: round(heavyMs),
    heavy_started_at_ms: round(heavyStart),
    heavy_resolved_at_ms: round(heavyResolvedAt),
    cheap_ms: round(cheapMs),
    cheap_started_at_ms: round(cheapStart),
    cheap_resolved_at_ms: round(cheapResolvedAt),
    cheap_started_after_heavy_ms: round(cheapStart - heavyStart),
    cheap_during_heavy: cheapDuringHeavy,
    heavy_state: heavyValue.length ? "list" : "empty-list",
    cheap_state: cheapValue.state || null,
  };
}

function resourceGroup(entry) {
  const name = String(entry.name || "");
  const type = String(entry.initiatorType || "other");
  if (type === "link" || /\.css(?:$|\?)/.test(name)) return "stylesheets";
  if (type === "script" || /\.js(?:$|\?)/.test(name)) return "scripts";
  if (type === "img" || /\.(svg|png|jpe?g|woff2?)(?:$|\?)/.test(name)) return "assets";
  return "other";
}

function summariseEntries(entries) {
  const groups = {};
  for (const entry of entries) {
    const group = resourceGroup(entry);
    const item = (groups[group] ||= { count: 0, duration_ms: 0, max_ms: 0 });
    item.count += 1;
    item.duration_ms += Number(entry.duration || 0);
    item.max_ms = Math.max(item.max_ms, Number(entry.duration || 0));
  }
  for (const item of Object.values(groups)) {
    item.duration_ms = round(item.duration_ms);
    item.max_ms = round(item.max_ms);
  }
  return groups;
}

export async function shellAssetsTest(api, steps) {
  await waitFor(() => document.querySelector("[data-engine-badge]"));
  await wait(60);
  const entries = performance.getEntriesByType("resource").map((entry) => ({
    name: String(entry.name || "").split("/").slice(-1)[0],
    initiatorType: entry.initiatorType,
    start_time_ms: round(entry.startTime),
    response_end_ms: round(entry.responseEnd),
    duration_ms: round(entry.duration),
    transfer_size: entry.transferSize,
    encoded_body_size: entry.encodedBodySize,
    decoded_body_size: entry.decodedBodySize,
  }));
  const groups = summariseEntries(entries);
  const navigation = performance.getEntriesByType("navigation")[0];
  const links = document.querySelectorAll("link[rel='stylesheet']").length;
  const scripts = document.scripts.length;
  assert(links > 0, "the shell loaded no stylesheets");
  assert(scripts > 0, "the shell loaded no scripts");
  steps.push(
    `${entries.length} resource entries: ${groups.scripts?.count || 0} scripts, ${groups.stylesheets?.count || 0} stylesheets, ${groups.assets?.count || 0} assets`,
  );
  return {
    resource_count: entries.length,
    link_stylesheets: links,
    script_elements: scripts,
    groups,
    navigation: navigation
      ? {
          dom_content_loaded_ms: round(navigation.domContentLoadedEventEnd),
          load_event_end_ms: round(navigation.loadEventEnd),
        }
      : null,
    entries,
  };
}

const PRESENCE_SELECTOR = [
  "[data-presence-avatar]",
  "[data-presence-badge]",
  "[data-presence-mark-slot]",
  "[data-presence-bot]",
].join(",");
const DAEMON_SELECTOR = [
  "[data-engine-badge]",
  "[data-engine-word]",
  "[data-engine-detail]",
  "[data-engine-log]",
  "[data-engine-slot]",
  "[data-brief-slot]",
  "hutch-composer",
].join(",");

function mutationSummary(records, allowedSelector) {
  const violations = [];
  const mutated = new Set();
  let addedElements = 0;
  let removedElements = 0;
  let attributeChanges = 0;
  let textChanges = 0;
  let childListChanges = 0;
  for (const record of records) {
    const node = record.target?.nodeType === Node.TEXT_NODE ? record.target.parentElement : record.target;
    const match = node?.closest ? node.closest(allowedSelector) : null;
    const label = match
      ? `${match.tagName?.toLowerCase() || "node"}${match.className ? `.${String(match.className).split(/\s+/)[0]}` : ""}`
      : `${node?.tagName?.toLowerCase() || "unknown"}${node?.id ? `#${node.id}` : ""}`;
    if (!match) {
      violations.push({
        type: record.type,
        attribute: record.attributeName || null,
        target: label,
      });
    } else {
      mutated.add(match);
    }
    if (record.type === "attributes") attributeChanges += 1;
    else if (record.type === "characterData") textChanges += 1;
    else {
      childListChanges += 1;
      for (const added of record.addedNodes || []) if (added.nodeType === Node.ELEMENT_NODE) addedElements += 1;
      for (const removed of record.removedNodes || []) if (removed.nodeType === Node.ELEMENT_NODE) removedElements += 1;
    }
  }
  return {
    total: records.length,
    attribute_changes: attributeChanges,
    text_changes: textChanges,
    child_list_changes: childListChanges,
    added_elements: addedElements,
    removed_elements: removedElements,
    mutated_elements: mutated.size,
    violations,
  };
}

function watchMutations() {
  const records = [];
  const observer = new MutationObserver((items) => records.push(...items));
  observer.observe(document.getElementById("shell") || document.body, {
    subtree: true,
    childList: true,
    attributes: true,
    characterData: true,
  });
  return {
    records,
    stop() {
      records.push(...observer.takeRecords());
      observer.disconnect();
    },
  };
}

export async function renderCountsTest(api, steps) {
  await waitFor(() => document.querySelector("[data-engine-badge]"));
  await wait(150);
  const before = { ...window.hutch.renders };
  const routeBefore = window.location.hash;

  const presenceWatch = watchMutations();
  const presenceMarker = api.selftestMarker("render-counts-presence");
  await presenceMarker;
  await waitFor(() => window.hutch.renders.presence > before.presence, 15000);
  await wait(250);
  presenceWatch.stop();
  const presence = mutationSummary(presenceWatch.records, PRESENCE_SELECTOR);

  const daemonWatch = watchMutations();
  const current = await api.daemonStatus();
  const nextState = current.state === "running" ? "stopped" : "running";
  const nextWord = `Render count probe (${nextState})`;
  await api.selftestDaemonEmit({
    ...current,
    state: nextState,
    word: nextWord,
    channel: current.channel !== false,
  });
  await waitFor(
    () => document.querySelector("[data-engine-badge]")?.dataset.daemonState === nextState,
    5000,
  );
  await wait(150);
  daemonWatch.stop();
  const daemon = mutationSummary(daemonWatch.records, DAEMON_SELECTOR);
  const after = { ...window.hutch.renders };
  const deltas = {
    sidebar: after.sidebar - before.sidebar,
    topbar: after.topbar - before.topbar,
    route: after.route - before.route,
    presence: after.presence - before.presence,
    daemon: after.daemon - before.daemon,
  };
  assert(deltas.sidebar === 0, `presence/daemon updates re-rendered the sidebar ${deltas.sidebar} times`);
  assert(deltas.topbar === 0, `presence/daemon updates re-rendered the topbar ${deltas.topbar} times`);
  assert(deltas.route === 0, `presence/daemon updates re-rendered the route ${deltas.route} times`);
  assert(presence.total > 0, "the presence update changed no DOM");
  assert(daemon.total > 0, "the daemon-status update changed no DOM");
  assert(presence.violations.length === 0, `presence touched unrelated DOM: ${JSON.stringify(presence.violations)}`);
  assert(daemon.violations.length === 0, `daemon status touched unrelated DOM: ${JSON.stringify(daemon.violations)}`);
  steps.push(
    `presence: ${presence.mutated_elements} changed elements, ${presence.total} mutations, 0 sidebar/topbar/route renders`,
  );
  steps.push(
    `daemon status: ${daemon.mutated_elements} changed elements, ${daemon.total} mutations, 0 sidebar/topbar/route renders`,
  );
  return {
    route: routeBefore,
    render_deltas: deltas,
    render_totals: after,
    presence,
    daemon,
    sidebar_elements: document.querySelector("#sidebar-slot")?.querySelectorAll("*").length || 0,
    main_elements: document.querySelector("#shell-main")?.querySelectorAll("*").length || 0,
  };
}
