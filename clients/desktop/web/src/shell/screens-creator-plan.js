import { attempt, failures } from "./load-attempt.js";
import { newestPlanFor } from "./creator-plan-actions.js";

const NOTHING = Promise.resolve({ value: null, error: "" });

/**
 * What the Video studio needs beyond the project: the newest edit plan, the
 * delivery report the person is looking at, and, only when it matters, the tools
 * check and styles. Every value is read from the daemon each time.
 */
export async function loadPlanData(api, state, { project, status, ui, plans }) {
  const wantTools = ui.mode === "start" || status?.available === false;
  const [qc, preflight, styles] = await Promise.all([
    ui.qcId && ui.qcProjectId === project?.project_id ? attempt(api.mediaQcGet(ui.qcId), null) : NOTHING,
    wantTools ? attempt(api.creatorPreflight(false), null) : NOTHING,
    ui.mode === "start" ? attempt(api.styleProfilesList(), []) : NOTHING,
  ]);
  return {
    plan: newestPlanFor(plans.value, project?.project_id),
    qc: qc.value || null,
    preflight: preflight.value || null,
    styles: Array.isArray(styles.value) ? styles.value : [],
    prefs: state.preferences?.creator || {},
    errors: failures({ plans, qc, preflight }),
  };
}
