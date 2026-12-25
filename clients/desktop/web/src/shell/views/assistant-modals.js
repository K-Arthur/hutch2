import { avatar, escapeHtml as esc } from "../util.js";
import { api } from "../state.js";

const FACES = [
  { id: "hutch", label: "Hutch", resident: "capsule" },
  { id: "mail", label: "Mail", resident: "bean" },
  { id: "research", label: "Research", resident: "drop" },
  { id: "code", label: "Code", resident: "hex" },
  { id: "money", label: "Money", resident: "shield" },
  { id: "orb", label: "Orb", resident: "orb" },
  { id: "pebble", label: "Pebble", resident: "pebble" },
  { id: "triangle", label: "Triangle", resident: "triangle" },
];

const RESIDENT_BY_FACE = Object.fromEntries(FACES.map((face) => [face.id, face.resident]));

function residentForFace(face) {
  return RESIDENT_BY_FACE[face] || face || "capsule";
}

const STARTER_CAPABILITIES = [
  { id: "workspace.read", label: "Read workspace files", desc: "Inspect docs, code, and notes in your folder" },
  { id: "web.search", label: "Search the web", desc: "Look up public references and current docs" },
  { id: "workspace.write", label: "Edit files & drafts", desc: "Write drafts and edit code with diff review" },
  { id: "shell.exec", label: "Run terminal checks", desc: "Execute tests, linters, and build scripts" },
];

function facePickerHtml(selectedFace, botName) {
  return `<div class="face-picker-grid" role="radiogroup" aria-label="Choose a Colony face">${FACES.map((f) => {
    const active = selectedFace === f.id ? " is-selected" : "";
    const checked = selectedFace === f.id ? "true" : "false";
    return `<button type="button" class="face-pick-btn${active}" role="radio" aria-checked="${checked}" data-pick-face="${esc(f.id)}" aria-label="${esc(f.label)}" title="${esc(f.label)}">
      ${avatar(f.resident, "idle", "md", true, botName || f.label)}
    </button>`;
  }).join("")}</div>`;
}

export function openEditAssistantModal(bot, { onSaved }) {
  document.getElementById("assistant-modal-host")?.remove();
  const host = document.createElement("div");
  host.id = "assistant-modal-host";
  host.className = "modal-backdrop";
  const isDefault = bot.id === "default" || bot.default;
  let face = bot.face && RESIDENT_BY_FACE[bot.face] ? bot.face : "hutch";
  let name = bot.name || (isDefault ? "Hutch" : "Assistant");
  let description = bot.description || "";
  let model = bot.model || "";

  const render = () => {
    const title = isDefault ? "Edit your main assistant" : `Edit ${name || "assistant"}`;
    host.innerHTML = `<div class="modal-card modal-card--wide" role="dialog" aria-modal="true" aria-label="${esc(title)}">
      <div class="modal-head">
        <h2 class="modal-title">${esc(title)}</h2>
        <button type="button" class="modal-close" data-close-modal aria-label="Close">×</button>
      </div>
      <div class="modal-body assistant-edit-body">
        <div class="assistant-preview-banner">
          ${avatar(residentForFace(face), "idle", "lg", true, name || "Hutch")}
          <div>
            <div class="assistant-preview-name">${esc(name || "Hutch")}</div>
            <div class="assistant-preview-role">${esc(description || "Your workspace assistant")}</div>
          </div>
        </div>
        <label class="modal-field"><span>Name</span>
          <input type="text" data-edit-field="name" value="${esc(name)}" placeholder="Assistant name">
          <small>Short names work best. You can type @${esc(name || "Hutch")} in any chat.</small>
        </label>
        <div class="modal-field"><span>Colony face</span>${facePickerHtml(face, name)}</div>
        <label class="modal-field"><span>What it does</span>
          <textarea rows="3" data-edit-field="description" placeholder="Role, strengths, and boundaries">${esc(description)}</textarea>
        </label>
        <label class="modal-field"><span>Preferred model (optional)</span>
          <input type="text" data-edit-field="model" value="${esc(model)}" placeholder="Leave blank for workspace default">
        </label>
        <p class="modal-error" data-edit-error hidden></p>
      </div>
      <div class="modal-foot modal-foot--split">
        ${isDefault ? '<button type="button" class="modal-link-btn" data-reset-hutch>Reset to Hutch</button>' : "<span></span>"}
        <div class="modal-foot-actions">
          <hutch-button size="sm" variant="ghost" data-close-modal>Cancel</hutch-button>
          <hutch-button size="sm" variant="primary" data-save-edit>Save changes</hutch-button>
        </div>
      </div>
    </div>`;
  };

  render();
  document.body.appendChild(host);
  host.addEventListener("keydown", (event) => {
    if (event.key === "Escape") { event.preventDefault(); host.remove(); }
  });
  host.addEventListener("input", (e) => {
    const k = e.target?.dataset?.editField;
    if (k === "name") { name = e.target.value; host.querySelector(".assistant-preview-name").textContent = name || "Hutch"; }
    if (k === "description") { description = e.target.value; host.querySelector(".assistant-preview-role").textContent = description || "Your workspace assistant"; }
    if (k === "model") model = e.target.value;
  });
  host.addEventListener("click", async (e) => {
    if (e.target === host || e.target.closest("[data-close-modal]")) { host.remove(); return; }
    const faceBtn = e.target.closest("[data-pick-face]");
    if (faceBtn) { face = faceBtn.dataset.pickFace; render(); return; }
    if (e.target.closest("[data-reset-hutch]")) {
      name = "Hutch";
      face = "hutch";
      description = "Your main personal assistant for research, coding, writing, and routines.";
      render();
      return;
    }
    if (e.target.closest("[data-save-edit]")) {
      const errEl = host.querySelector("[data-edit-error]");
      try {
        await api.botUpdate(bot.id, {
          name: name.trim() || "Hutch",
          face,
          description: description.trim(),
          model: model.trim() || null,
        });
        host.remove();
        onSaved?.(bot.id);
      } catch (err) {
        errEl.hidden = false;
        errEl.textContent = err?.message || String(err);
      }
    }
  });
}

export function openAddAssistantModal({ onCreated, onDescribeInChat }) {
  document.getElementById("assistant-modal-host")?.remove();
  const host = document.createElement("div");
  host.id = "assistant-modal-host";
  host.className = "modal-backdrop";
  let step = 0; // 0 = choose how, 1 = identity, 2 = what it can use, 3 = review
  let name = "";
  let face = "research";
  let description = "";
  const caps = new Set(["workspace.read", "web.search"]);
  let model = "";

  const renderStepBody = () => {
    if (step === 0) {
      return `<div class="wizard-choice-grid">
        <button type="button" class="wizard-choice-card" data-choose="describe">
          <strong>Describe in chat</strong>
          <span>Tell Hutch what you want this assistant to handle and iterate in conversation.</span>
        </button>
        <button type="button" class="wizard-choice-card" data-choose="wizard">
          <strong>Set it up step by step</strong>
          <span>Pick a name, Colony face, starting capabilities, and model limits now.</span>
        </button>
      </div>
      <div data-ready-made-slot></div>`;
    }
    if (step === 1) {
      return `<label class="modal-field"><span>Assistant name</span>
          <input type="text" data-wiz-field="name" value="${esc(name)}" placeholder="e.g. Research Scout">
        </label>
        <div class="modal-field"><span>Colony face</span>${facePickerHtml(face, name)}</div>
        <label class="modal-field"><span>Role & focus</span>
          <textarea rows="3" data-wiz-field="description" placeholder="What should this assistant specialize in?">${esc(description)}</textarea>
        </label>`;
    }
    if (step === 2) {
      return `<div class="wizard-cap-list">${STARTER_CAPABILITIES.map((c) => {
        const checked = caps.has(c.id) ? " checked" : "";
        return `<label class="wizard-cap-row">
          <input type="checkbox" data-wiz-cap="${esc(c.id)}"${checked}>
          <span><strong>${esc(c.label)}</strong><span class="settings-hint">${esc(c.desc)}</span></span>
        </label>`;
      }).join("")}</div>
      <label class="modal-field"><span>Preferred model (optional)</span>
        <input type="text" data-wiz-field="model" value="${esc(model)}" placeholder="Leave blank for workspace default">
      </label>`;
    }
    return `<div class="assistant-preview-banner">
        ${avatar(residentForFace(face), "idle", "lg", true, name || "Assistant")}
        <div>
          <div class="assistant-preview-name">${esc(name || "Untitled assistant")}</div>
          <div class="assistant-preview-role">${esc(description || "Custom workspace assistant")}</div>
        </div>
      </div>
      <div class="limit-grid">
        <div class="limit-row"><span>Capabilities</span><strong>${caps.size} enabled</strong></div>
        <div class="limit-row"><span>Model</span><strong>${esc(model || "Workspace default")}</strong></div>
      </div>`;
  };

  const render = () => {
    const titles = ["Add an assistant", "Name & personality", "What it can use", "Review & create"];
    const stepHint = step > 0 ? `<span class="modal-step-pill">Step ${step} of 3</span>` : "";
    const foot = step === 0
      ? '<div class="modal-foot"><hutch-button size="sm" variant="ghost" data-close-modal>Cancel</hutch-button></div>'
      : `<div class="modal-foot modal-foot--split">
          <hutch-button size="sm" variant="ghost" data-wiz-back>Back</hutch-button>
          <div class="modal-foot-actions">
            ${step < 3
              ? '<hutch-button size="sm" variant="primary" data-wiz-next>Continue</hutch-button>'
              : '<hutch-button size="sm" variant="primary" data-wiz-create>Create assistant</hutch-button>'}
          </div>
        </div>`;
    host.innerHTML = `<div class="modal-card modal-card--wide" role="dialog" aria-modal="true" aria-label="Add an assistant">
      <div class="modal-head">
        <div><h2 class="modal-title">${titles[step]}</h2>${stepHint}</div>
        <button type="button" class="modal-close" data-close-modal aria-label="Close">×</button>
      </div>
      <div class="modal-body">${renderStepBody()}<p class="modal-error" data-wiz-error hidden></p></div>
      ${foot}
    </div>`;
  };

  let reviewing = false;
  let adding = false;
  const hydrateReadyMade = async () => {
    if (!host.querySelector("[data-ready-made-slot]")) return;
    const mod = await import("./ready-made.js");
    let html;
    try {
      html = mod.readyMadeListHtml(await api.readyMadeList());
    } catch (err) {
      html = mod.readyMadeListHtml(null, err?.message || String(err));
    }
    const slot = host.querySelector("[data-ready-made-slot]");
    if (step === 0 && slot) slot.innerHTML = html;
  };
  const addReadyMade = async (button) => {
    if (adding) return;
    adding = true;
    const errEl = host.querySelector("[data-wiz-error]");
    errEl.hidden = true;
    button.setAttribute("disabled", "");
    try {
      const mod = await import("./ready-made.js");
      const result = await mod.addAndReview(api, button.dataset.readyMadeAdd);
      if (result.reviews.length) {
        reviewing = true;
        await mod.runReviews(host, { name: result.name, reviews: result.reviews, api });
      }
      host.remove();
      onCreated?.({ id: result.botId, name: result.name });
    } catch (err) {
      reviewing = false;
      adding = false;
      button.removeAttribute("disabled");
      errEl.hidden = false;
      errEl.textContent = err?.message || String(err);
    }
  };

  render();
  document.body.appendChild(host);
  hydrateReadyMade();
  host.addEventListener("input", (e) => {
    const k = e.target?.dataset?.wizField;
    if (k === "name") name = e.target.value;
    if (k === "description") description = e.target.value;
    if (k === "model") model = e.target.value;
  });
  host.addEventListener("change", (e) => {
    const cap = e.target?.dataset?.wizCap;
    if (cap) {
      if (e.target.checked) caps.add(cap);
      else caps.delete(cap);
    }
  });
  host.addEventListener("click", async (e) => {
    if (reviewing) return;
    if (e.target === host || e.target.closest("[data-close-modal]")) { host.remove(); return; }
    const readyMadeAdd = e.target.closest("[data-ready-made-add]");
    if (readyMadeAdd) { await addReadyMade(readyMadeAdd); return; }
    const choose = e.target.closest("[data-choose]")?.dataset?.choose;
    if (choose === "describe") {
      host.remove();
      onDescribeInChat?.("Help me create a new specialized assistant: ask me what it should do, which files or tools it needs, and what limits to set.");
      return;
    }
    if (choose === "wizard") { step = 1; render(); return; }
    const faceBtn = e.target.closest("[data-pick-face]");
    if (faceBtn) { face = faceBtn.dataset.pickFace; render(); return; }
    if (e.target.closest("[data-wiz-back]")) { step = Math.max(0, step - 1); render(); hydrateReadyMade(); return; }
    if (e.target.closest("[data-wiz-next]")) {
      if (step === 1 && !name.trim()) {
        const errEl = host.querySelector("[data-wiz-error]");
        errEl.hidden = false;
        errEl.textContent = "Give the assistant a name first.";
        return;
      }
      step = Math.min(3, step + 1);
      render();
      return;
    }
    if (e.target.closest("[data-wiz-create]")) {
      const errEl = host.querySelector("[data-wiz-error]");
      try {
        const created = await api.botCreate({
          name: name.trim(),
          face,
          description: description.trim(),
          capabilities: Array.from(caps),
          model: model.trim() || null,
        });
        host.remove();
        onCreated?.(created);
      } catch (err) {
        errEl.hidden = false;
        errEl.textContent = err?.message || String(err);
      }
    }
  });
}
