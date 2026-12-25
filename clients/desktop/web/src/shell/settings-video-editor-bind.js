import { escapeHtml } from "./util.js";
import { renderLearnedDialog, renderVideoEditorTab } from "./views/settings-video-editor.js";
import {
  applyLearned,
  defaultProfile,
  formToProfile,
  learnedRules,
  profileToForm,
  withHardNo,
} from "./views/settings-video-editor-model.js";

function setPath(target, path, value) {
  const [group, key] = path.split(".");
  if (key === undefined) target[group] = value;
  else (target[group] ||= {})[key] = value;
}

/** Settings > Video editor. Edits live in a form object until Save; hard-no changes repaint the tab in place. */
export function bindVideoEditor(main, ctx) {
  let tab = main.querySelector("[data-video-editor]");
  if (!tab) return;
  const data = ctx.data?.videoEditor || {};
  let profile = data.profile || null;
  const prefs = () => ctx.state.preferences?.creator || {};
  const form = profileToForm(profile, prefs());
  let learned = null;

  const base = () => profile || defaultProfile();
  const notice = (text, tone = "") => {
    const el = tab.querySelector("[data-ve-notice]");
    if (!el) return;
    el.hidden = !text;
    el.textContent = text;
    el.dataset.tone = tone;
  };

  function repaint(focus) {
    tab.outerHTML = renderVideoEditorTab({ profile: formToProfile(base(), form), prefs: prefs() });
    tab = main.querySelector("[data-video-editor]");
    if (focus) tab.querySelector(focus)?.focus();
  }

  async function savePref(patch) {
    const result = await ctx.api.preferencesPatch({ creator: patch });
    ctx.state.preferences = result;
    if (patch.max_parallel_renders) {
      const note = tab.querySelector("[data-ve-jobs-note]");
      const running = ctx.data?.videoEditor?.runningJobs || 0;
      const differs = running && running !== patch.max_parallel_renders;
      if (note) note.textContent = `How many renders may run together, 1 to 4. Applies the next time Hutch starts.${differs ? ` Running now: ${running}.` : ""}`;
    }
  }

  async function save() {
    const payload = formToProfile(base(), form);
    const saved = await ctx.api.styleProfileSave(profile?.profile_id || "", payload);
    const confirmed = await ctx.api.styleProfileConfirm(saved.profile_id);
    ctx.state.videoEditorNotice = `Saved as v${confirmed.version} and confirmed.`;
    await ctx.refreshRoute();
  }

  async function pickReference() {
    const videos = await ctx.api.mediaWorkspaceVideos();
    if (!videos.length) throw new Error("There are no videos in the workspace to learn from.");
    const choice = tab.querySelector("[data-ve-reference-pick]");
    if (choice) return choice.focus();
    const options = videos.map((v) => `<option value="${escapeHtml(v.path)}">${escapeHtml(v.name)}</option>`).join("");
    tab.querySelector('[data-ve-action="add-reference"]').insertAdjacentHTML(
      "afterend",
      `<span class="ve-add"><select data-ve-reference-pick aria-label="Reference video">${options}</select><button type="button" class="row-action" data-ve-action="analyze">Learn from it</button></span>`,
    );
    return tab.querySelector("[data-ve-reference-pick]").focus();
  }

  async function analyze() {
    const path = tab.querySelector("[data-ve-reference-pick]")?.value;
    if (!path) return;
    const paths = [...new Set([...(base().reference_videos || []).map((r) => r.path), path])];
    notice("Measuring the video. This takes a few seconds…");
    const result = await ctx.api.styleProfileAnalyze({ paths, save: false, profile_id: base().profile_id });
    const rules = learnedRules(result.profile, formToProfile(base(), form));
    learned = { proposed: result.profile, rules, selected: rules.map((r) => r.id), version: (profile?.version || 0) + 1 };
    notice("");
    showLearned();
  }

  function showLearned() {
    main.querySelector("[data-learned-scrim]")?.remove();
    tab.insertAdjacentHTML("beforeend", renderLearnedDialog(learned));
    main.querySelector("[data-learned-scrim] [role=dialog]")?.focus();
  }

  async function saveLearned() {
    const current = formToProfile(base(), form);
    const merged = applyLearned(current, learned.proposed, learned.selected);
    merged.reference_videos = learned.proposed.reference_videos;
    const saved = await ctx.api.styleProfileSave(profile?.profile_id || "", merged);
    const confirmed = await ctx.api.styleProfileConfirm(saved.profile_id);
    learned = null;
    ctx.state.videoEditorNotice = `Saved as v${confirmed.version} and confirmed.`;
    await ctx.refreshRoute();
  }

  function removeReference(path) {
    const next = { ...base(), reference_videos: (base().reference_videos || []).filter((r) => r.path !== path) };
    profile = next;
    repaint();
  }

  async function guarded(task) {
    try {
      await task();
    } catch (error) {
      notice(error?.message || String(error), "error");
    }
  }

  function onClick(event) {
    const t = event.composedPath().find((node) => node?.dataset && Object.keys(node.dataset).some((k) => k.startsWith("ve") || k.startsWith("learned")));
    if (!t) return;
    const d = t.dataset;
    if (d.veAction === "save") return guarded(save);
    if (d.veAction === "add-reference") return guarded(pickReference);
    if (d.veAction === "analyze") return guarded(analyze);
    if (d.veAction === "add-rule") return addRule();
    if (d.veRemoveRule) return removeRule(d.veRemoveRule);
    if (d.veSeverity) return toggleSeverity(d.veSeverity);
    if (d.veRemoveRef) return removeReference(d.veRemoveRef);
    if (d.veAction === undefined && d.vePref === "draft_first") return guarded(() => toggleDraft(t));
    if (d.learnedAction === "save") return guarded(saveLearned);
    if (d.learnedAction === "edit") return main.querySelector("[data-learned-scrim]")?.remove();
  }

  function addRule() {
    const rule = tab.querySelector("[data-ve-new-rule]")?.value;
    if (!rule) return;
    form.hard_no = withHardNo(form.hard_no, rule, "block");
    repaint("[data-ve-new-rule], [data-ve-action='add-rule']");
  }

  function removeRule(id) {
    form.hard_no = form.hard_no.filter((r) => r.id !== id);
    repaint("[data-ve-new-rule]");
  }

  function toggleSeverity(id) {
    form.hard_no = form.hard_no.map((r) => (r.id === id ? { ...r, severity: r.severity === "warn" ? "block" : "warn" } : r));
    repaint(`[data-ve-severity="${id}"]`);
  }

  async function toggleDraft(button) {
    const on = button.getAttribute("aria-checked") !== "true";
    await savePref({ draft_first: on });
    form.generation.draft_first = on;
    button.setAttribute("aria-checked", String(on));
  }

  function onChange(event) {
    const t = event.target;
    if (t.dataset?.veField) {
      setPath(form, t.dataset.veField, t.value);
    } else if (t.dataset?.vePref === "max_parallel_renders") {
      guarded(() => savePref({ max_parallel_renders: Math.min(4, Math.max(1, Number(t.value) || 2)) }));
    } else if (t.dataset?.learnedRule) {
      const id = t.dataset.learnedRule;
      learned.selected = t.checked ? [...learned.selected, id] : learned.selected.filter((x) => x !== id);
    }
  }

  main.addEventListener("click", onClick);
  main.addEventListener("change", onChange);
  window.addEventListener("hashchange", function leave() {
    window.removeEventListener("hashchange", leave);
    main.removeEventListener("click", onClick);
    main.removeEventListener("change", onChange);
  });
}
