import "../components/index.js";
import { renderAccessibility, renderGateView } from "./accessibility.js";
import { renderAvatars } from "./avatars.js";
import { renderColors } from "./colors.js";
import { renderCards } from "./components-cards.js";
import { renderChat } from "./components-chat.js";
import { renderControls } from "./components-controls.js";
import { renderComponents } from "./components.js";
import { renderGateReport, runDesignGate } from "./design-gate.js";
import { renderScales } from "./scales.js";
import { renderType } from "./type.js";
import { escapeHtml, loadTokens } from "./util.js";

const app = document.getElementById("app");
const params = new URLSearchParams(location.search);
let view = params.get("view") || window.__HUTCH_MEASURE_VIEW__ || "all";
let mode = params.get("mode") || "dark";
let reduce = params.get("reduce") === "1";

const VIEWS = [
  ["all", "All"],
  ["colors", "Colours"],
  ["type", "Type"],
  ["scales", "Scales"],
  ["components", "Components"],
  ["avatars", "Avatars"],
  ["accessibility", "Accessibility"],
  ["gate", "Gate"],
];

function toolbar() {
  const active = ["controls", "chat", "cards"].includes(view) ? "components" : view;
  const viewButtons = VIEWS.map(([id, label]) => `<button class="toolbar-btn" type="button"
    data-view="${id}" ${active === id ? 'aria-current="page"' : ""}>${label}</button>`).join("");
  const modeButtons = [["dark", "Dark"], ["light", "Light"], ["both", "Both modes"]]
    .map(([id, label]) => `<button class="toolbar-btn" type="button"
      data-mode="${id}" aria-pressed="${mode === id}">${label}</button>`).join("");
  return `<div class="topbar">
    <div class="brand">
      <span class="brand-title">Hutch — Design Foundation</span>
      <span class="brand-sub">S2.1 gallery · generated from Figma</span>
    </div>
    <nav class="view-nav" aria-label="Gallery views">${viewButtons}</nav>
    <div class="view-nav" role="group" aria-label="Colour mode">
      ${modeButtons}
      <button class="toolbar-btn" type="button" data-reduce="toggle" aria-pressed="${reduce}">Reduce motion</button>
    </div>
  </div>`;
}

function hasGate() {
  return view === "all" || view === "accessibility" || view === "gate";
}

function renderView(tokens) {
  if (view === "colors") return renderColors(tokens, mode);
  if (view === "type") return renderType(tokens);
  if (view === "scales") return renderScales(tokens);
  if (view === "components") return renderComponents(tokens, mode);
  if (view === "controls") return renderControls(tokens, mode);
  if (view === "chat") return renderChat(tokens, mode);
  if (view === "cards") return renderCards(tokens, mode);
  if (view === "avatars") return renderAvatars(tokens, mode);
  if (view === "accessibility") return renderAccessibility(tokens, mode);
  if (view === "gate") return renderGateView(tokens, mode);
  return [
    renderColors(tokens, mode),
    renderType(tokens),
    renderScales(tokens),
    renderComponents(tokens, mode),
    renderAvatars(tokens, mode),
    renderAccessibility(tokens, mode),
  ].join("");
}

function wireChat() {
  const demo = app.querySelector("[data-chat-demo]");
  if (!demo) return;
  demo.addEventListener("keydown", (event) => {
    if (event.defaultPrevented) return;
    const target = event.target;
    if (target.closest?.("button, a, input, textarea, select, hutch-button, hutch-composer, hutch-approval-card")) {
      return;
    }
    const card = demo.querySelector("hutch-approval-card");
    if (!card) return;
    if (event.key === "Enter" && (event.metaKey || event.ctrlKey)) card.decide("approve_class");
    else if (event.key === "Enter") card.decide("approve_once");
    else if (event.key === "Escape") card.decide("deny");
    else return;
    event.preventDefault();
  });
}

function updateUrl() {
  const next = new URLSearchParams({ view, mode });
  if (reduce) next.set("reduce", "1");
  try {
    history.replaceState(null, "", `${location.pathname}?${next}`);
  } catch (error) {
    console.warn("Could not update the gallery URL", error);
  }
}

async function renderAll() {
  document.documentElement.dataset.theme = mode === "light" ? "light" : "dark";
  if (reduce) document.documentElement.dataset.reduceMotion = "true";
  else delete document.documentElement.dataset.reduceMotion;
  const tokens = await loadTokens();
  app.innerHTML = `${toolbar()}<div class="view">${renderView(tokens)}</div>`;
  app.dataset.galleryReady = "true";
  app.removeAttribute("data-gate-ready");
  wireChat();
  if (hasGate()) {
    await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    const report = await runDesignGate(tokens);
    const target = app.querySelector("[data-gate-report]");
    if (target) {
      target.innerHTML = renderGateReport(report);
      app.dataset.gateReady = "true";
    }
  }
  updateUrl();
}

app.addEventListener("click", (event) => {
  const control = event.target.closest?.("[data-view], [data-mode], [data-reduce]");
  if (!control) return;
  if (control.dataset.view) view = control.dataset.view;
  if (control.dataset.mode) mode = control.dataset.mode;
  if (control.dataset.reduce) reduce = !reduce;
  renderAll().catch(showError);
});

app.addEventListener("hutch-approval", (event) => {
  const card = event.target;
  const live = card.parentElement?.querySelector("[data-decision-live]");
  if (live) live.textContent = `Decision: ${event.detail.decision}`;
});

app.addEventListener("hutch-composer-send", (event) => {
  const composer = event.target;
  const live = composer.parentElement?.querySelector("[data-send-live]");
  if (live) live.textContent = `Sent: ${event.detail.text}`;
});

function showError(error) {
  console.error(error);
  app.innerHTML = `<div class="demo"><p class="fail">The gallery could not render.</p>
    <p class="section-note">${escapeHtml(error.message || String(error))}</p></div>`;
}

renderAll().catch(showError);
