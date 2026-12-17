/* Thin bridge to Tauri commands and the run-watch event. */
(function (root) {
  "use strict";

  function bridge() {
    const tauri = root.__TAURI__;
    if (tauri && tauri.core && typeof tauri.core.invoke === "function") {
      return { invoke: tauri.core.invoke.bind(tauri.core), event: tauri.event || null };
    }
    return null;
  }

  function mock() {
    return root.__HUTCH_MOCK__ || null;
  }

  async function invoke(name, args) {
    const direct = bridge();
    if (direct) return direct.invoke(name, args || {});
    const preview = mock();
    if (preview && typeof preview.invoke === "function") {
      return preview.invoke(name, args || {});
    }
    throw new Error("unavailable:the Tauri bridge is unavailable");
  }

  async function listenRunWatch(handler) {
    const direct = bridge();
    if (direct && direct.event && typeof direct.event.listen === "function") {
      return direct.event.listen("run-watch", (event) => handler(event.payload));
    }
    const preview = mock();
    if (preview && typeof preview.listen === "function") {
      return preview.listen("run-watch", handler);
    }
    return function noop() {};
  }

  function parseError(error) {
    let text = "";
    if (typeof error === "string") text = error;
    else if (error && typeof error.message === "string") text = error.message;
    else if (error && typeof error.code === "string") text = error.code + ":" + (error.message || "");
    else text = String(error || "unknown");
    const split = text.indexOf(":");
    if (split <= 0) return { code: text, message: text };
    return { code: text.slice(0, split), message: text.slice(split + 1) };
  }

  function humanError(error) {
    const parsed = parseError(error);
    const code = parsed.code;
    if (code === "unreachable") return "Your computer is unreachable. Actions wait until it is back.";
    if (code === "unpaired") return "This phone is not paired with a computer yet.";
    if (code === "run_active") return "A job is already running. Wait for it to finish or stop it.";
    if (code === "run_terminal") return "This run has already ended.";
    if (code === "run_not_found") return "That run is no longer available on your computer.";
    if (code === "unauthorized") return "The channel token is no longer accepted. Pair this phone again.";
    if (code === "invalid_request" || code === "prompt_empty" || code === "prompt_required") {
      return parsed.message || "Write a message first.";
    }
    if (code === "device_not_found") return "This phone was already removed from your computer.";
    if (code === "secure_storage") return "Secure storage is unavailable right now.";
    return "That did not go through. Try again.";
  }

  root.HutchApi = { invoke, listenRunWatch, parseError, humanError };
})(typeof window !== "undefined" ? window : globalThis);
