import { renderPlanningCard, scriptDetail, scriptLines, toolsProblem } from "./views/creator-start.js";
import { scriptWords, startSteps } from "./creator-plan-actions.js";

/**
 * The Start a video flow. It asks the daemon for a plan and stops there:
 * nothing is cut or rendered until the person approves the plan.
 */
export function createStartController(root, ctx, hooks) {
  const api = ctx.api;
  const ui = (ctx.state.creatorUi ||= {});
  let cancelled = false;

  const start = () => (ui.start ||= { selected: [], probes: {}, script: "", styleId: "" });

  async function open() {
    ui.mode = "start";
    ui.start = { selected: [], probes: {}, script: "", styleId: "" };
    await ctx.refreshRoute();
  }

  async function toggleClip(path, on) {
    const s = start();
    s.selected = on ? [...new Set([...s.selected, path])] : s.selected.filter((item) => item !== path);
    if (on && !s.probes[path]) {
      try {
        s.probes[path] = await api.mediaProbe(path);
      } catch (error) {
        hooks.setNotice(`Could not read ${path}: ${error?.message || error}`, "error");
      }
    }
    await ctx.refreshRoute();
  }

  function setScript(text) {
    start().script = text;
    const n = scriptLines(text).length;
    const count = root.querySelector("[data-start-lines]");
    if (count) count.textContent = `${n} line${n === 1 ? "" : "s"}`;
    const row = root.querySelector('[data-preflight="script"] small');
    if (row) row.textContent = scriptDetail(text);
  }

  function setPlatform(id) {
    ui.platforms = { youtube_short: true, instagram_reel: true, tiktok_video: true, ...(ui.platforms || {}) };
    ui.platforms[id] = !ui.platforms[id];
    const btn = root.querySelector(`[data-start-platform="${id}"]`);
    if (!btn) return;
    btn.setAttribute("aria-pressed", String(ui.platforms[id]));
    btn.textContent = `${btn.textContent.replace(/ ✓$/, "")}${ui.platforms[id] ? " ✓" : ""}`;
  }

  function paintPlanning(stage, file) {
    const page = root.querySelector("[data-start-page]");
    if (page) page.innerHTML = renderPlanningCard({ file, steps: startSteps(stage) });
  }

  async function recheckTools() {
    await api.creatorPreflight(true);
    await ctx.refreshRoute();
  }

  async function askPlan() {
    const s = start();
    if (!s.selected.length) throw new Error("Pick at least one clip.");
    cancelled = false;
    const file = s.selected[0].split("/").pop();
    paintPlanning("tools", file);
    const preflight = await api.creatorPreflight(true);
    if (toolsProblem(preflight)) {
      await ctx.refreshRoute();
      throw new Error("Studio can't find the video tools. Nothing was changed.");
    }
    paintPlanning("project", file);
    const video = s.probes[s.selected[0]]?.video;
    const canvas = video?.width && video?.height ? { canvas: { width: video.width, height: video.height, ...(video.fps ? { fps: video.fps } : {}) } } : {};
    const project = await api.mediaProjectCreate({ name: file.replace(/\.[^.]+$/, ""), assets: s.selected.map((path) => ({ path })), ...canvas });
    paintPlanning("planning", file);
    const body = { project_id: project.project_id, words: scriptWords(s.script) };
    if (s.styleId) body.style_profile_id = s.styleId;
    const plan = await api.editPlanCreate(body);
    if (cancelled) return;
    paintPlanning("done", file);
    ui.mode = "";
    ui.selectedProjectId = project.project_id;
    ui.selectedFile = s.selected[0];
    ui.qcId = "";
    ui.start = null;
    await hooks.refresh(`Plan ready: review it before anything is cut. (${plan.edit_plan_id})`);
  }

  async function cancelPlan() {
    cancelled = true;
    ui.mode = "start";
    await ctx.refreshRoute();
  }

  async function normalizeVfr() {
    const s = start();
    const path = s.selected.find((item) => s.probes[item]?.vfr);
    if (!path) return;
    hooks.setNotice(`Making ${path.split("/").pop()} constant frame rate. This can take a while…`);
    const folder = path.includes("/") ? path.slice(0, path.lastIndexOf("/") + 1) : "";
    const stem = path.split("/").pop().replace(/\.[^.]+$/, "");
    const output = `${folder}${stem}-30fps.mp4`;
    await api.creatorNormalizeVfr({ path, output, target_fps: "30" });
    const index = s.selected.indexOf(path);
    s.selected[index] = output;
    s.probes[output] = await api.mediaProbe(output);
    await hooks.refresh("Made a constant 30 fps copy. The original is unchanged.");
  }

  return { open, toggleClip, setScript, setPlatform, recheckTools, askPlan, cancelPlan, normalizeVfr };
}
