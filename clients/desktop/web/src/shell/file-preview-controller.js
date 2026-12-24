import { buildReloadUrl, externalPreviewUrl, isAllowedPreviewUrl, previewErrorMessage, previewRelativeDisplay, previewToolbarState, stripReloadParam } from "./file-preview.js";

function element(root, selector) {
  return root.querySelector(selector);
}

export function createPreviewController(root, fileId, api) {
  const frame = element(root, "[data-preview-frame]");
  const source = element(root, "[data-preview-source]");
  const placeholder = element(root, "[data-preview-placeholder]");
  const message = element(root, "[data-preview-message]");
  const statusLine = element(root, "[data-preview-status]");
  const pathLine = element(root, "[data-preview-path]");
  const buttons = {
    back: element(root, '[data-preview-action="back"]'),
    forward: element(root, '[data-preview-action="forward"]'),
    reload: element(root, '[data-preview-action="reload"]'),
    browser: element(root, '[data-preview-action="browser"]'),
  };
  const modeButtons = {
    preview: element(root, '[data-preview-mode="preview"]'),
    source: element(root, '[data-preview-mode="source"]'),
  };
  let disposed = false;
  let mode = "preview";
  let previewId = "";
  let entryUrl = "";
  let entryPath = "";
  let origin = "";
  let history = [];
  let cursor = -1;
  let lastValidatedUrl = "";
  let lastRequestedUrl = "";
  let readySinceLoad = false;
  let expectingFrame = false;
  let hasLoadedOnce = false;
  let pendingNotice = "";
  let reloadCounter = 0;
  let deleted = false;
  let sourceLoaded = false;
  let loadTimer = 0;
  let openSequence = 0;
  const closePreview = (id) => id && Promise.resolve(api.filePreviewClose?.(id)).catch(() => {});

  const setState = (state) => {
    root.dataset.previewState = state;
  };
  const setStatus = (text, tone = "") => {
    if (!statusLine) return;
    statusLine.textContent = text;
    if (tone) statusLine.dataset.tone = tone;
    else delete statusLine.dataset.tone;
  };
  const setMessage = (text, tone = "") => {
    if (!message) return;
    message.hidden = !text;
    message.textContent = text || "";
    if (tone) message.dataset.tone = tone;
    else delete message.dataset.tone;
  };
  const setPlaceholder = (text) => {
    if (!placeholder) return;
    placeholder.hidden = !text;
    placeholder.textContent = text || "";
  };
  const resetFrame = () => {
    if (!frame) return;
    frame.hidden = true;
    frame.src = "about:blank";
  };
  const setPath = (url) => {
    if (!pathLine) return;
    pathLine.textContent = url && previewId ? previewRelativeDisplay(url, previewId) : "Local file";
    pathLine.title = pathLine.textContent;
  };
  const updateToolbar = () => {
    const state = previewToolbarState({
      mode,
      previewOpen: Boolean(previewId),
      cursor,
      length: history.length,
      deleted,
      canRetry: Boolean(root.dataset.previewState) && root.dataset.previewState !== "loading",
    });
    Object.entries(buttons).forEach(([name, button]) => {
      if (button) button.disabled = Boolean(state[name]);
    });
    modeButtons.preview?.setAttribute("aria-pressed", String(mode === "preview"));
    modeButtons.source?.setAttribute("aria-pressed", String(mode === "source"));
  };
  const applyOpenError = (result) => {
    closePreview(previewId);
    previewId = "";
    entryUrl = "";
    entryPath = "";
    origin = "";
    history = [];
    cursor = -1;
    lastValidatedUrl = "";
    deleted = false;
    const text = previewErrorMessage(result || {});
    setState(result?.code || "unavailable");
    setPlaceholder("");
    resetFrame();
    if (source) source.hidden = true;
    setMessage(text, "warning");
    setStatus(text, "warning");
    setPath("");
    updateToolbar();
  };
  const loadFrame = (rawUrl, { cacheBust = false, notice = "" } = {}) => {
    if (disposed || mode !== "preview" || !rawUrl || !frame) return;
    const normalized = stripReloadParam(rawUrl);
    if (!isAllowedPreviewUrl(normalized, origin, previewId)) return;
    const target = cacheBust ? buildReloadUrl(normalized, ++reloadCounter) : normalized;
    window.clearTimeout(loadTimer);
    readySinceLoad = false;
    expectingFrame = true;
    lastRequestedUrl = normalized;
    pendingNotice = notice;
    if (source) source.hidden = true;
    setMessage("");
    setPlaceholder("");
    frame.hidden = false;
    frame.src = target;
    setState("loading");
    setStatus(notice || "Loading local preview…");
    setPath(normalized);
    updateToolbar();
  };
  const resetToSafePage = () => {
    setStatus("Preview reset: that page left the local preview.", "warning");
    loadFrame(lastValidatedUrl, { notice: "Reset to the last safe local page." });
  };
  const handleBlockedLoad = () => {
    if (disposed || mode !== "preview" || readySinceLoad) return;
    if (!expectingFrame && hasLoadedOnce && lastValidatedUrl) {
      resetToSafePage();
      return;
    }
    expectingFrame = false;
    if (frame) frame.hidden = true;
    setPlaceholder("");
    setMessage("The preview did not load. The file may have moved or been deleted.", "warning");
    setState("stopped");
    setStatus("The preview stopped or did not load.", "warning");
    updateToolbar();
  };
  const onReady = (rawUrl) => {
    const normalized = stripReloadParam(rawUrl);
    if (!isAllowedPreviewUrl(normalized, origin, previewId)) return;
    window.clearTimeout(loadTimer);
    readySinceLoad = true;
    expectingFrame = false;
    hasLoadedOnce = true;
    lastValidatedUrl = normalized;
    lastRequestedUrl = normalized;
    if (history[cursor] !== normalized) {
      history = history.slice(0, cursor + 1);
      history.push(normalized);
      cursor = history.length - 1;
    }
    setState("loaded");
    if (frame) frame.hidden = false;
    setPlaceholder("");
    if (source) source.hidden = true;
    setMessage("");
    setPath(normalized);
    const notice = pendingNotice;
    pendingNotice = "";
    setStatus(notice || "Preview loaded.", notice ? "success" : "");
    updateToolbar();
  };
  const loadSource = async () => {
    if (disposed || !source) return;
    source.hidden = false;
    if (frame) frame.hidden = true;
    setPlaceholder("");
    setMessage("");
    if (!sourceLoaded) {
      source.textContent = "Loading source…";
      setStatus("Loading source…");
    }
    try {
      const result = await api.filePreviewSource(fileId);
      if (disposed) return;
      if (!result?.ok) {
        source.hidden = true;
        source.textContent = "";
        const text = previewErrorMessage(result || {});
        setState(result?.code || "unavailable");
        setMessage(text, "warning");
        setStatus(text, "warning");
        updateToolbar();
        return;
      }
      source.textContent = result.text || "";
      sourceLoaded = true;
      setState("source");
      setStatus("Source view · HTML is shown as text and never executed here.");
      updateToolbar();
    } catch (error) {
      if (disposed) return;
      const text = error?.message || String(error);
      setState("unavailable");
      setMessage(text, "warning");
      setStatus(text, "warning");
    }
  };
  const startPreview = async () => {
    const ticket = ++openSequence;
    setState("loading");
    setStatus("Loading local preview…");
    setPlaceholder("Loading local preview…");
    setMessage("");
    if (source) source.hidden = true;
    if (frame) {
      frame.hidden = true;
      frame.removeAttribute("src");
    }
    updateToolbar();
    try {
      const result = await api.filePreviewOpen(fileId);
      if (disposed || ticket !== openSequence) return closePreview(result?.ok && result.preview_id);
      if (!result?.ok) {
        applyOpenError(result || {});
        return;
      }
      previewId = result.preview_id;
      entryUrl = result.url;
      entryPath = result.path || "";
      try {
        origin = new URL(entryUrl).origin;
      } catch {
        applyOpenError({ code: "unavailable", message: "The preview address was not usable." });
        return;
      }
      history = [entryUrl];
      cursor = 0;
      lastValidatedUrl = entryUrl;
      deleted = false;
      if (!isAllowedPreviewUrl(entryUrl, origin, previewId)) {
        applyOpenError({ code: "unavailable", message: "The preview address was not allowed." });
        return;
      }
      if (mode === "source") {
        sourceLoaded = false;
        await loadSource();
      } else {
        loadFrame(entryUrl, { notice: "Loading local preview…" });
      }
      updateToolbar();
    } catch (error) {
      if (disposed) return;
      applyOpenError({ code: "unavailable", message: error?.message || String(error) });
    }
  };
  const setMode = (next) => {
    if (next === mode || disposed) return;
    mode = next;
    window.clearTimeout(loadTimer);
    if (mode === "source") {
      resetFrame();
      setMessage("");
      sourceLoaded = false;
      loadSource();
    } else {
      if (source) source.hidden = true;
      setMessage("");
      if (previewId && !deleted) {
        loadFrame(lastValidatedUrl || entryUrl, { notice: "Loading local preview…" });
      } else if (!deleted) {
        startPreview();
      }
    }
    updateToolbar();
  };
  const handleFrameLoad = () => {
    if (disposed || mode !== "preview" || !frame || !frame.getAttribute("src")) return;
    if (frame.src === "about:blank") return;
    window.clearTimeout(loadTimer);
    if (readySinceLoad) return;
    loadTimer = window.setTimeout(handleBlockedLoad, 300);
  };
  const openExternal = (rawUrl) => {
    const safe = externalPreviewUrl(rawUrl);
    if (!safe) {
      setStatus("Blocked an unsafe external link.", "warning");
      return;
    }
    Promise.resolve(api.previewOpenExternal(safe))
      .then(() => {
        if (!disposed) setStatus("Opened external link in your browser.", "success");
      })
      .catch((error) => {
        if (!disposed) setStatus(error?.message || String(error) || "The external browser could not be opened.", "warning");
      });
  };
  const handleMessage = (event) => {
    if (disposed || !frame || event.source !== frame.contentWindow) return;
    const data = event.data;
    if (!data || data.__hutchPreview !== 1) return;
    if (data.type === "ready" && typeof data.url === "string") onReady(data.url);
    else if (data.type === "external-link" && typeof data.url === "string") openExternal(data.url);
    else if (data.type === "blocked-link") {
      setStatus("Blocked a link type that previews do not allow.", "warning");
    }
  };
  const go = (delta) => {
    if (mode !== "preview" || !previewId) return;
    const next = cursor + delta;
    if (next < 0 || next >= history.length) return;
    cursor = next;
    const target = history[cursor];
    loadFrame(target, { notice: `Showing ${previewRelativeDisplay(target, previewId)}` });
    updateToolbar();
  };
  const reloadCurrent = () => {
    if (deleted) return;
    if (mode === "source") {
      sourceLoaded = false;
      loadSource();
      return;
    }
    if (previewId) {
      loadFrame(lastValidatedUrl || entryUrl, { cacheBust: true, notice: "Reloading preview…" });
      return;
    }
    startPreview();
  };
  const openBrowser = () => {
    if (!previewId || deleted) return;
    Promise.resolve(api.previewOpenInBrowser(previewId))
      .then(() => {
        if (!disposed) setStatus("Opened in your browser.", "success");
      })
      .catch((error) => {
        if (!disposed) setStatus(error?.message || String(error) || "The browser could not be opened.", "warning");
      });
  };
  const handlePreviewChanged = (payload) => {
    if (disposed || !payload || payload.preview_id !== previewId) return;
    const changed = Array.isArray(payload.changed) ? payload.changed : [];
    const missing = Array.isArray(payload.missing) ? payload.missing : [];
    if (entryPath && missing.includes(entryPath)) {
      deleted = true;
      window.clearTimeout(loadTimer);
      resetFrame();
      if (source) source.hidden = true;
      setPlaceholder("");
      setMessage("This file is no longer on disk. Reload is disabled.", "warning");
      setState("deleted");
      setStatus("This file is no longer on disk.", "warning");
      updateToolbar();
      return;
    }
    if (mode === "source") {
      sourceLoaded = false;
      loadSource();
      setStatus(`Updated ${changed.join(", ") || "files"} — source reloaded.`, "success");
      return;
    }
    const label = changed.length
      ? `Updated ${changed.join(", ")} — preview reloaded.`
      : "Files changed — preview reloaded.";
    loadFrame(lastValidatedUrl || entryUrl, { cacheBust: true, notice: label });
  };
  const dispose = () => {
    if (disposed) return;
    disposed = true;
    openSequence += 1;
    window.clearTimeout(loadTimer);
    if (frame) {
      frame.removeEventListener("load", handleFrameLoad);
      resetFrame();
    }
    if (previewId) {
      const id = previewId;
      previewId = "";
      closePreview(id);
    }
  };
  frame?.addEventListener("load", handleFrameLoad);
  return {
    start() {
      updateToolbar();
      startPreview();
    },
    action(name) {
      if (name === "back") go(-1);
      else if (name === "forward") go(1);
      else if (name === "reload") reloadCurrent();
      else if (name === "browser") openBrowser();
    },
    mode: setMode,
    handleMessage,
    handlePreviewChanged,
    dispose,
  };
}
