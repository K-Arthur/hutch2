// Binds the live browser panel beside a chat: controller controls, live
// frames from the daemon's SSE (through the app bridge), and the person's
// mouse/keyboard input while they have control. Nothing is stored.
import { abcClient, problemText } from "./abc-api.js";
import {
  actionLine,
  computerSummary,
  keyPayload,
  pointInFrame,
  renderComputerBanner,
  renderComputerPanel,
  statusOf,
} from "./views/computer-panel.js";

function metaLine(actions) {
  const count =
    Number.isInteger(actions) && actions >= 0
      ? ` · ${actions} action${actions === 1 ? "" : "s"} · this run`
      : "";
  return `Level 0 · Hutch browser${count}`;
}

function mouseMessage(eventType, point, extra = {}) {
  return { type: "input_mouse", eventType, x: point.x, y: point.y, button: "left", ...extra };
}

export function bindComputerPanel(main, ctx, seed = {}) {
  const slot = main.querySelector("[data-computer-slot]");
  const bannerSlot = main.querySelector("[data-computer-banner-slot]");
  if (!slot && !bannerSlot) return { sync() {}, dispose() {} };
  const client = abcClient(ctx.api);
  const view = {
    agentId: seed.agentId || seed.session?.bot_id || null,
    agentName: seed.agentName || "Agent",
    session: seed.session ? { ...seed.session } : null,
    action: "",
    actions: null,
    frame: null,
    metadata: null,
    watching: false,
    pending: false,
    error: "",
  };
  let disposed = false;
  let unlisten = null;
  let pointerDown = false;

  function setError(message) {
    view.error = message || "";
    const node = slot?.querySelector("[data-computer-error]");
    if (!node) return;
    node.textContent = view.error;
    node.hidden = !view.error;
  }

  function setFrame() {
    if (!slot) return;
    const img = slot.querySelector("[data-computer-frame]");
    const empty = slot.querySelector("[data-computer-frame-empty]");
    if (!img) return;
    if (view.frame) {
      img.src = `data:image/jpeg;base64,${view.frame}`;
      img.hidden = false;
      if (empty) empty.hidden = true;
    } else {
      img.hidden = true;
      if (empty) empty.hidden = false;
    }
  }

  function updateDetails() {
    if (!slot || !view.session) return;
    const state = view.session.state || "agent_controlled";
    const name = view.agentName || view.session.bot_id;
    const status = statusOf(state, view.session.busy);
    const word = slot.querySelector("[data-computer-state]");
    if (word) {
      word.innerHTML = `<span class="routine-dot" data-tone="${status.tone}"></span>${status.word}`;
    }
    const action = slot.querySelector("[data-computer-action]");
    if (action) action.textContent = actionLine(state, name, view.action);
    const meta = slot.querySelector("[data-computer-meta]");
    if (meta) meta.textContent = metaLine(view.actions);
    const url = slot.querySelector("[data-computer-url]");
    if (url) url.textContent = view.session.url || "No page yet";
  }

  function syncTopbar() {
    const data = ctx.state?.data;
    if (data?.computer) data.computer.session = view.session;
    ctx.refreshTopbar?.();
  }

  function paint() {
    if (disposed) return;
    if (slot) {
      slot.innerHTML = renderComputerPanel({
        session: view.session,
        agentName: view.agentName,
        action: view.action,
        actions: view.actions,
      });
      slot.hidden = !view.session;
      setFrame();
      setError(view.error);
    }
    if (bannerSlot) {
      bannerSlot.innerHTML = renderComputerBanner(view.session, view.agentName);
    }
    syncTopbar();
  }

  function ensureWatch() {
    if (view.watching || !view.session?.bot_id || disposed) return;
    view.watching = true;
    ctx.api.computerWatch(view.agentId || view.session.bot_id).catch((error) => {
      view.watching = false;
      view.error = problemText(error);
      paint();
    });
  }

  function closePanel() {
    view.session = null;
    view.frame = null;
    view.metadata = null;
    view.error = "";
    view.watching = false;
    ctx.api.computerUnwatch?.().catch(() => {});
    paint();
  }

  function applySession(next) {
    if (!next || !next.bot_id) return;
    if (view.agentId && next.bot_id !== view.agentId) return;
    if (next.state === "closed") {
      closePanel();
      return;
    }
    view.agentId = next.bot_id;
    view.session = { ...(view.session || {}), ...next };
    paint();
    ensureWatch();
  }

  function onEvent(payload) {
    if (disposed || !payload || payload.agentId !== view.agentId) return;
    if (payload.event === "state") {
      applySession(payload.data);
      return;
    }
    if (payload.event === "frame") {
      view.frame = payload.data?.data || null;
      view.metadata = payload.data?.metadata || null;
      setFrame();
      return;
    }
    if (payload.event === "url" && payload.data?.url && view.session) {
      view.session.url = payload.data.url;
      updateDetails();
      return;
    }
    if (payload.event === "error" || payload.event === "disconnected") {
      view.error = payload.data?.message || "The live view is not available.";
      setError(view.error);
    }
  }

  async function control(action) {
    if (view.pending || !view.agentId) return;
    view.pending = true;
    try {
      const id = view.agentId;
      if (action === "stop") {
        await client.computerStop(id);
        closePanel();
      } else {
        const result =
          action === "takeover"
            ? await client.computerTakeover(id)
            : action === "handback"
              ? await client.computerHandback(id)
              : action === "resume"
                ? await client.computerResume(id)
                : action === "pause"
                  ? await client.computerPause(id)
                  : null;
        if (result) applySession(result);
      }
    } catch (error) {
      view.error = problemText(error);
      setError(view.error);
    } finally {
      view.pending = false;
    }
  }

  function onControlClick(event) {
    const target = event.composedPath?.().find((item) => item?.dataset?.computerControl)
      || event.target?.closest?.("[data-computer-control]");
    if (!target) return;
    control(target.dataset.computerControl);
  }

  function sendInput(message) {
    if (disposed || view.session?.state !== "take_over" || !view.agentId) return;
    client.computerInput(view.agentId, message).catch((error) => setError(problemText(error)));
  }

  function framePoint(event) {
    const img = slot?.querySelector("[data-computer-frame]");
    if (!img || img.hidden) return null;
    return pointInFrame(img.getBoundingClientRect(), view.metadata, event.clientX, event.clientY);
  }

  function onPointerDown(event) {
    if (view.session?.state !== "take_over") return;
    const point = framePoint(event);
    if (!point) return;
    event.preventDefault();
    slot.querySelector("[data-computer-preview]")?.focus();
    pointerDown = true;
    sendInput(mouseMessage("mouseMoved", point, { button: "none", clickCount: 0 }));
    sendInput(mouseMessage("mousePressed", point, { clickCount: 1 }));
  }

  function onPointerUp(event) {
    if (!pointerDown || view.session?.state !== "take_over") return;
    pointerDown = false;
    const point = framePoint(event);
    if (point) sendInput(mouseMessage("mouseReleased", point, { clickCount: 1 }));
  }

  function onWheel(event) {
    if (view.session?.state !== "take_over") return;
    const point = framePoint(event);
    if (!point) return;
    event.preventDefault();
    sendInput(mouseMessage("mouseWheel", point, { button: "none", deltaX: event.deltaX, deltaY: event.deltaY }));
  }

  function onKeyDown(event) {
    if (event.key === "Escape") {
      event.preventDefault();
      event.target?.blur?.();
      return;
    }
    if (view.session?.state !== "take_over" || event.key === "F5" || event.key === "F12") return;
    if (["Shift", "Control", "Alt", "Meta"].includes(event.key)) return;
    event.preventDefault();
    sendInput(keyPayload(event, "keyDown"));
  }

  function onKeyUp(event) {
    if (view.session?.state !== "take_over") return;
    if (["Shift", "Control", "Alt", "Meta"].includes(event.key)) return;
    const payload = keyPayload(event, "keyUp");
    if (payload.type === "input_keyboard") sendInput(payload);
  }

  function onContextMenu(event) {
    if (view.session?.state !== "take_over") return;
    const point = framePoint(event);
    if (!point) return;
    event.preventDefault();
    sendInput(mouseMessage("mousePressed", point, { button: "right", clickCount: 1 }));
    sendInput(mouseMessage("mouseReleased", point, { button: "right", clickCount: 1 }));
  }

  main.addEventListener("click", onControlClick);
  slot?.addEventListener("pointerdown", onPointerDown);
  slot?.addEventListener("pointerup", onPointerUp);
  slot?.addEventListener("wheel", onWheel, { passive: false });
  slot?.addEventListener("keydown", onKeyDown);
  slot?.addEventListener("keyup", onKeyUp);
  slot?.addEventListener("contextmenu", onContextMenu);
  ctx.api.onComputerEvent?.(onEvent).then((stop) => {
    if (disposed) stop?.();
    else unlisten = stop;
  }).catch(() => {});
  if (view.session) {
    paint();
    ensureWatch();
  } else {
    paint();
  }

  return {
    /** Applies the latest run records (computer.session.state and actions). */
    sync(records = []) {
      if (disposed) return;
      const summary = computerSummary(records);
      if (records.length > 0) {
        view.action = summary.action;
        view.actions = summary.actions;
      }
      if (!view.session && summary.botId && summary.state && summary.state !== "closed") {
        view.agentId = summary.botId;
        view.session = {
          bot_id: summary.botId,
          state: summary.state,
          url: summary.url,
          run_id: summary.runId,
          busy: false,
        };
        paint();
        ensureWatch();
        return;
      }
      if (view.session) {
        if (summary.url) view.session.url = summary.url;
        if (summary.state && summary.state !== view.session.state) {
          if (summary.state === "closed") {
            closePanel();
            return;
          }
          view.session.state = summary.state;
          paint();
          return;
        }
        updateDetails();
      }
    },
    dispose() {
      if (disposed) return;
      disposed = true;
      main.removeEventListener("click", onControlClick);
      slot?.removeEventListener("pointerdown", onPointerDown);
      slot?.removeEventListener("pointerup", onPointerUp);
      slot?.removeEventListener("wheel", onWheel);
      slot?.removeEventListener("keydown", onKeyDown);
      slot?.removeEventListener("keyup", onKeyUp);
      slot?.removeEventListener("contextmenu", onContextMenu);
      if (typeof unlisten === "function") unlisten();
      unlisten = null;
      if (view.watching) ctx.api.computerUnwatch?.().catch(() => {});
      view.watching = false;
      view.frame = null;
    },
  };
}
