function assert(condition, message) {
  if (!condition) throw new Error(message);
}

function wait(ms) {
  return new Promise((resolve) => window.setTimeout(resolve, ms));
}

async function waitFor(check, timeout = 12000, interval = 50) {
  const start = Date.now();
  while (Date.now() - start < timeout) {
    const value = await check();
    if (value) return value;
    await wait(interval);
  }
  throw new Error("Timed out waiting for the HTML preview.");
}

function textOf(node) {
  return (node?.textContent || "").replace(/\s+/g, " ").trim();
}

async function goto(hash) {
  if (window.location.hash !== hash) window.location.hash = hash;
  await wait(120);
}

function parsePreviewUrl(src) {
  const parsed = new URL(src);
  const parts = parsed.pathname.split("/").filter(Boolean);
  return {
    origin: parsed.origin,
    hostname: parsed.hostname,
    token: parts[1] || "",
    path: parts.slice(2).join("/"),
  };
}

function assertFrame(frame) {
  assert(frame, "preview frame is missing");
  assert(frame.getAttribute("sandbox") === "allow-scripts allow-same-origin", "unexpected sandbox");
  assert(frame.getAttribute("referrerpolicy") === "no-referrer", "unexpected referrerpolicy");
  const allow = frame.getAttribute("allow") || "";
  for (const none of ["camera", "microphone", "geolocation", "fullscreen", "payment"]) {
    assert(allow.includes(`${none} 'none'`), `allow is missing ${none} 'none'`);
  }
  const sandbox = frame.getAttribute("sandbox") || "";
  for (const forbidden of [
    "allow-top-navigation",
    "allow-popups",
    "allow-forms",
    "allow-modals",
    "allow-downloads",
  ]) {
    assert(!sandbox.includes(forbidden), `sandbox includes ${forbidden}`);
  }
}

function assertReport(report, page, expected) {
  assert(report.page === page, `expected ${page} report, got ${report.page}`);
  const checks = report.checks || {};
  assert(checks.tauri === "undefined", "window.__TAURI__ is visible in the preview frame");
  assert(checks.tauriInternals === "undefined", "__TAURI_INTERNALS__ is visible in the preview frame");
  assert(checks.tauriInvoke === "undefined", "Tauri invoke is visible in the preview frame");
  assert(checks.parentAccess === "blocked", "preview can read the parent Desktop DOM");
  assert(checks.parentOrigin === "blocked", "preview can read the parent Desktop origin");
  assert(checks.localFetch === "ok", `same-origin fetch failed: ${checks.localFetch}`);
  assert(checks.externalFetch === "blocked", `external fetch was not blocked: ${checks.externalFetch}`);
  assert(checks.imageWidth > 0, `local image did not load: ${checks.imageWidth}`);
  assert(checks.appText === expected.appText, `JS DOM text was ${checks.appText}`);
  assert(checks.heading === expected.heading, `heading was ${checks.heading}`);
  assert(checks.color === expected.color, `CSS color was ${checks.color}`);
  assert(checks.nextHref === (expected.nextHref || "second.html"), `relative link was ${checks.nextHref}`);
  assert(String(checks.csp || "").includes("connect-src 'self'"), "served CSP is missing connect-src 'self'");
  assert(String(checks.csp || "").includes("form-action 'none'"), "served CSP is missing form-action 'none'");
}

export async function previewTest(api, ctx, steps) {
  const data = await api.selftestData();
  const fileId = data.preview_file_id || "";
  assert(fileId, "HUTCH_SELFTEST_PREVIEW_FILE_ID is required for html-preview");
  const reports = [];
  const messages = [];
  const changeEvents = [];
  let unlistenChanges = null;
  const onMessage = (event) => {
    const payload = event.data;
    if (payload && payload.__hutchPreviewSelftest === 1) reports.push(payload);
    if (payload && payload.__hutchPreview === 1) messages.push(payload);
  };
  window.addEventListener("message", onMessage);
  try {
    await goto(`#/files/${fileId}`);
    const root = await waitFor(() => document.querySelector("[data-file-preview]"));
    const frame = await waitFor(() => root.querySelector("[data-preview-frame]"));
    const pathLine = root.querySelector("[data-preview-path]");
    const statusLine = root.querySelector("[data-preview-status]");
    try {
      await waitFor(() => root.dataset.previewState === "loaded");
    } catch (error) {
      const banner = document.querySelector(".form-error");
      throw new Error(
        `${error.message} state="${root.dataset.previewState}" status="${textOf(statusLine)}" banner="${textOf(banner)}" iframe="${frame.getAttribute("src") || ""}"`,
      );
    }
    assertFrame(frame);
    const preview = parsePreviewUrl(frame.src);
    assert(preview.hostname === "127.0.0.1", `preview origin is ${preview.hostname}`);
    assert(/^[0-9a-f]{32}$/.test(preview.token), "preview token has the wrong shape");
    assert(preview.path === "index.html", `entry path is ${preview.path}`);
    assert(textOf(pathLine).includes("index.html"), `path display is ${textOf(pathLine)}`);
    assert(messages.some((item) => item.type === "ready"), "bridge ready message was not received");
    steps.push("sandboxed iframe loaded on a token-gated loopback origin");

    const initialReport = await waitFor(() =>
      reports.find((item) => item.page === "index" && item.checks?.externalFetch !== undefined),
    );
    const initial = {
      color: "rgb(15, 23, 42)",
      heading: "Local fixture",
      appText: "Updated by app.js",
    };
    assertReport(initialReport, "index", initial);
    steps.push("localhost CSS, JS DOM update, local image, relative fetch and sandbox isolation verified");

    const sendFrameCommand = (command) => {
      const target = root.querySelector("[data-preview-frame]");
      target.contentWindow.postMessage({ __hutchPreviewSelftestCmd: command }, "*");
    };
    sendFrameCommand("click-external");
    await waitFor(() => textOf(statusLine).includes("browser launch disabled by HUTCH_NO_BROWSER"), 8000);
    assert(parsePreviewUrl(root.querySelector("[data-preview-frame]").src).path === "index.html", "external link navigated the frame");
    steps.push("external http(s) link was intercepted and routed to the guarded system opener");

    await api.selftestMarker("preview-live-edit");
    if (!unlistenChanges && api.onPreviewChanged) {
      unlistenChanges = await api.onPreviewChanged((payload) => changeEvents.push(payload));
    }
    let editedReport;
    try {
      editedReport = await waitFor(
        () =>
          reports.find(
            (item) =>
              item.page === "index" &&
              item.checks?.color === "rgb(185, 28, 28)" &&
              item.checks?.heading === "Edited fixture" &&
              item.checks?.appText === "Updated by edited app.js",
          ),
        10000,
      );
    } catch (error) {
      const seen = reports.map((item) => `${item.page}:${item.checks?.color}:${item.checks?.heading}`);
      throw new Error(
        `${error.message} status="${textOf(statusLine)}" state="${root.dataset.previewState}" changes=${JSON.stringify(changeEvents)} reports=${JSON.stringify(seen)}`,
      );
    }
    assertReport(editedReport, "index", {
      color: "rgb(185, 28, 28)",
      heading: "Edited fixture",
      appText: "Updated by edited app.js",
    });
    await waitFor(() => textOf(statusLine).includes("preview reloaded"), 4000);
    steps.push("editing HTML, CSS and JS on disk live-reloaded the preview after debounce");

    sendFrameCommand("click-next");
    const second = await waitFor(() => reports.find((item) => item.page === "second"));
    assertReport(second, "second", {
      color: "rgb(185, 28, 28)",
      heading: "Second page",
      appText: "Updated by edited app.js",
      nextHref: "index.html",
    });
    await waitFor(() => textOf(pathLine).includes("second.html"));
    steps.push("relative link navigated inside the preview to second.html");

    const back = root.querySelector('[data-preview-action="back"]');
    const forward = root.querySelector('[data-preview-action="forward"]');
    assert(back && !back.disabled, "Back did not enable after navigating");
    assert(forward && forward.disabled, "Forward should disable at the end of history");
    back.click();
    await waitFor(() => textOf(pathLine).includes("index.html"));
    assert(back.disabled, "Back should disable at the first page");
    assert(forward && !forward.disabled, "Forward did not enable after going back");
    forward.click();
    await waitFor(() => textOf(pathLine).includes("second.html"));
    steps.push("Back and Forward moved through the validated preview history");

    const sourceButton = root.querySelector('[data-preview-mode="source"]');
    sourceButton.click();
    const source = root.querySelector("[data-preview-source]");
    await waitFor(() => root.dataset.previewState === "source" && !source.hidden);
    assert(textOf(source).includes("<!doctype html>"), "source view is missing the HTML source");
    assert(textOf(source).includes("Edited fixture"), "source view is stale after the live edit");
    assert(root.querySelector("[data-preview-frame]").hidden, "iframe stayed visible in source view");
    steps.push("Source view showed escaped HTML text with no live iframe");

    root.querySelector('[data-preview-mode="preview"]').click();
    await waitFor(() => root.dataset.previewState === "loaded");
    await waitFor(() => textOf(pathLine).includes("second.html"));
    steps.push("Preview returned to the last validated local page");

    await goto("#/files");
    await waitFor(() => !document.querySelector("[data-file-preview]"));
    steps.push("leaving the file closed the preview and removed the inline frame");
    return {
      file_id: fileId,
      preview_host: preview.hostname,
      entry_path: preview.path,
      reports: reports.map((item) => ({
        page: item.page,
        tauri: item.checks.tauri,
        tauri_internals: item.checks.tauriInternals,
        tauri_invoke: item.checks.tauriInvoke,
        parent_access: item.checks.parentAccess,
        parent_origin: item.checks.parentOrigin,
        local_fetch: item.checks.localFetch,
        external_fetch: item.checks.externalFetch,
        color: item.checks.color,
        heading: item.checks.heading,
        app_text: item.checks.appText,
        image_width: item.checks.imageWidth,
      })),
      messages: messages.map((item) => ({ type: item.type })),
    };
  } finally {
    window.removeEventListener("message", onMessage);
    if (unlistenChanges) {
      try {
        unlistenChanges();
      } catch {
        // Listener teardown after selftest failure is harmless.
      }
    }
  }
}
