import { attempt, failures } from "./load-attempt.js";

/** Content calendar: the plan overview plus the selected post's pre-flight and the saved defaults. */
export async function loadStudioScreen(api, state) {
  const { renderStudio } = await import("./views/studio.js");
  const { selectedItem, activePlan } = await import("./views/studio-model.js");
  const overview = await api.studioView();
  const ui = state.studioUi || {};
  const picked = selectedItem(overview, ui);
  const plan = activePlan(overview, ui);
  const [preflightLoad, settingsLoad] = await Promise.all([
    picked && plan ? attempt(api.studioPreflight(plan.plan_id, picked.item_id), null) : { value: null, error: "" },
    attempt(api.studioSettingsGet(), null),
  ]);
  let preflight;
  if (preflightLoad.error) preflight = { error: preflightLoad.error };
  else if (preflightLoad.value) preflight = { report: preflightLoad.value };
  const settings = settingsLoad.value || undefined;
  return {
    data: { studio: overview, preflight, settings },
    html: renderStudio(overview, ui, { preflight, settings }),
  };
}

/** Video & timeline studio: projects, jobs, workspace videos and the open project. */
export async function loadCreatorScreen(route, api, state) {
  const { renderCreatorVideo } = await import("./views/creator-video.js");
  const { loadPlanData } = await import("./screens-creator-plan.js");
  const { projectWithOpenPlan } = await import("./creator-plan-actions.js");
  const [statusLoad, projectsLoad, jobsLoad, videosLoad, plansLoad] = await Promise.all([
    attempt(api.mediaStatus(), { available: false }),
    attempt(api.mediaProjectsList(), []),
    attempt(api.mediaJobsList(), []),
    attempt(api.mediaWorkspaceVideos(), []),
    attempt(api.editPlansList(), []),
  ]);
  const projects = Array.isArray(projectsLoad.value) ? projectsLoad.value : projectsLoad.value?.projects || [];
  const jobs = Array.isArray(jobsLoad.value) ? jobsLoad.value : jobsLoad.value?.jobs || [];
  const videos = Array.isArray(videosLoad.value) ? videosLoad.value : [];
  const ui = (state.creatorUi ||= {});
  if (route.query?.get("file")) ui.selectedFile = route.query.get("file");
  if (route.id) ui.selectedProjectId = route.id;
  const waiting = projectWithOpenPlan(plansLoad.value, projects);
  if (!ui.selectedProjectId && waiting) ui.selectedProjectId = waiting;
  const activeProjectId = ui.selectedProjectId || projects[0]?.project_id || "";
  let activeProject = null;
  if (activeProjectId) {
    const detail = await attempt(api.mediaProjectGet(activeProjectId), null);
    activeProject = detail.value;
  }
  const planData = await loadPlanData(api, state, { project: activeProject, status: statusLoad.value, ui, plans: plansLoad });
  const creator = {
    status: statusLoad.value,
    projects,
    activeProject,
    jobs,
    videos,
    ...planData,
    errors: { ...failures({ status: statusLoad, projects: projectsLoad, jobs: jobsLoad }), ...planData.errors },
  };
  return { data: { creator }, html: renderCreatorVideo(creator, ui) };
}

/** Settings > Creator & Social: accounts, OAuth apps, staging, defaults and encoder support. */
export async function loadCreatorSettings(api) {
  const [accounts, mediaStatus, caps, apps, staging, settings] = await Promise.all([
    attempt(api.studioAccountsList(), []),
    attempt(api.mediaStatus(), {}),
    attempt(api.mediaCapabilities(), {}),
    attempt(api.studioOauthApps(), { apps: [] }),
    attempt(api.studioStagingGet(), null),
    attempt(api.studioSettingsGet(), null),
  ]);
  return {
    accounts: Array.isArray(accounts.value) ? accounts.value : [],
    mediaStatus: mediaStatus.value || {},
    capabilities: caps.value || {},
    apps: Array.isArray(apps.value?.apps) ? apps.value.apps : [],
    staging: staging.value || undefined,
    settings: settings.value || undefined,
    errors: failures({ accounts, media: mediaStatus, capabilities: caps, apps, staging, settings }),
  };
}

/** Settings > Video editor: the style profile Studio plans with. Read fresh from the daemon. */
export async function loadVideoEditorSettings(api, state = {}) {
  const [list, mediaStatus] = await Promise.all([attempt(api.styleProfilesList(), []), attempt(api.mediaStatus(), {})]);
  const profiles = Array.isArray(list.value) ? list.value : [];
  const first = profiles[0];
  const detail = first ? await attempt(api.styleProfileGet(first.profile_id), first) : { value: null, error: "" };
  const notice = state.videoEditorNotice || "";
  delete state.videoEditorNotice;
  return {
    profile: detail.value || null,
    profiles,
    notice,
    runningJobs: Number(mediaStatus.value?.max_jobs) || 0,
    errors: failures({ list, detail }),
  };
}
