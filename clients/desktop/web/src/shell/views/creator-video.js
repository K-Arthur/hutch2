import { escapeHtml } from "../util.js";

const SAFE_ZONES = [
  ["none", "Safe zone: Off"],
  ["youtube_short", "Shorts 9:16"],
  ["instagram_reel", "Reels 9:16"],
  ["tiktok", "TikTok 9:16"],
  ["vertical_universal", "Universal 9:16"],
];

export function formatTimeUs(us) {
  const secs = Math.max(0, Number(us || 0) / 1_000_000);
  const mins = Math.floor(secs / 60);
  const rem = secs - mins * 60;
  return `${String(mins).padStart(2, "0")}:${rem.toFixed(1).padStart(4, "0")}`;
}

export function extractClips(project) {
  const tracks = Array.isArray(project?.tracks) ? project.tracks : [];
  const videoTrack = tracks.find((t) => t.kind === "video") || tracks[0];
  return Array.isArray(videoTrack?.clips) ? videoTrack.clips : [];
}

export function extractCaptions(project) {
  const tracks = Array.isArray(project?.tracks) ? project.tracks : [];
  const subTrack = tracks.find((t) => t.kind === "subtitle" || t.kind === "captions");
  if (Array.isArray(subTrack?.cues)) return subTrack.cues;
  if (Array.isArray(subTrack?.clips)) {
    return subTrack.clips
      .filter((c) => c.text)
      .map((c) => ({ start_us: c.timeline_start_us || 0, end_us: c.timeline_end_us || 0, text: c.text }));
  }
  return [];
}

export function totalDurationUs(project) {
  const clips = extractClips(project);
  if (!clips.length) return 0;
  return clips.reduce((sum, clip) => {
    const start = Number(clip.source_in_us ?? clip.in_us ?? 0);
    const end = Number(clip.source_out_us ?? clip.out_us ?? 0);
    return sum + Math.max(0, end - start);
  }, 0);
}

function isVertical(project) {
  const w = Number(project?.canvas?.width || 0);
  const h = Number(project?.canvas?.height || 0);
  return h > w && w > 0;
}

function activeJobHtml(job) {
  const state = String(job.state || "queued");
  const pct = Math.max(0, Math.min(100, Number(job.percent ?? (state === "completed" ? 100 : 0))));
  const fps = job.fps ? ` · ${Number(job.fps).toFixed(1)} fps` : "";
  const eta = Number(job.eta_seconds) > 0 ? ` · ETA ${Math.round(job.eta_seconds)}s` : "";
  const enc = job.encoder ? ` · ${job.encoder}` : "";
  const lufs = job.verification?.lufs != null ? ` · ${Number(job.verification.lufs).toFixed(1)} LUFS` : "";
  const active = state === "queued" || state === "probing" || state === "rendering";
  const tone = state === "completed" ? "success" : state === "failed" ? "error" : state === "cancelled" ? "warning" : active ? "primary" : "neutral";
  const meta =
    state === "completed"
      ? `100% · ${job.verification?.ok ? "verified" : "done"}${lufs}${enc}`
      : state === "failed"
        ? escapeHtml(job.error?.message || job.error || "failed")
        : state === "cancelled"
          ? "cancelled · temp files cleaned"
          : `${Math.round(pct)}%${fps}${eta}${enc}`;
  const cancelBtn = active
    ? `<button type="button" class="creator-link-danger" data-creator-cancel-job="${escapeHtml(job.job_id)}">Cancel</button>`
    : "";
  const previewBtn =
    state === "completed" && job.output
      ? `<button type="button" class="creator-link-btn" data-creator-preview-path="${escapeHtml(job.output)}">Preview</button>`
      : "";
  return `<div class="creator-job" data-job-id="${escapeHtml(job.job_id)}" data-job-state="${escapeHtml(state)}">
    <div class="creator-job-head">
      <span class="creator-job-name">${escapeHtml(job.output || job.job_id)}</span>
      <hutch-badge tone="${tone}" label="${escapeHtml(state)}"></hutch-badge>
    </div>
    <div class="creator-progress" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${Math.round(pct)}">
      <span class="creator-progress-fill" data-state="${escapeHtml(state)}" style="width:${pct}%"></span>
    </div>
    <div class="creator-job-meta">
      <span class="creator-job-telemetry">${meta}</span>
      <span class="creator-job-actions">${previewBtn}${cancelBtn}</span>
    </div>
  </div>`;
}

export function renderJobList(jobs) {
  const list = Array.isArray(jobs) ? jobs : [];
  if (!list.length) {
    return `<p class="studio-note">No render jobs yet. Run Render export to stream live SSE progress here.</p>`;
  }
  return list.slice(0, 8).map(activeJobHtml).join("");
}

function timelineHtml(project) {
  const clips = extractClips(project);
  const cues = extractCaptions(project);
  const total = Math.max(1, totalDurationUs(project));
  const segs = clips.length
    ? clips
        .map((clip, index) => {
          const start = Number(clip.source_in_us ?? clip.in_us ?? 0);
          const end = Number(clip.source_out_us ?? clip.out_us ?? 0);
          const dur = Math.max(100_000, end - start);
          const pct = Math.max(6, Math.round((dur / total) * 100));
          const label = `${clip.clip_id || `clip_${index + 1}`} · ${formatTimeUs(start)}–${formatTimeUs(end)}`;
          return `<div class="creator-seg" style="flex:${pct} 0 0" title="${escapeHtml(label)}">
            <span>${escapeHtml(label)}</span>
          </div>`;
        })
        .join("")
    : `<div class="creator-seg is-empty"><span>Select a workspace video to populate the timeline</span></div>`;
  const cueStrip = cues.length
    ? cues
        .slice(0, 8)
        .map((cue) => `<div class="creator-cue" title="${escapeHtml(cue.text)}">${escapeHtml(cue.text)}</div>`)
        .join("")
    : `<span class="studio-note">No caption cues yet. Use Generate captions to add a synced track.</span>`;
  return `<section class="studio-panel creator-timeline" aria-label="Timeline and caption tracks">
    <div class="creator-ruler">
      <span>00:00.0</span>
      <span>${formatTimeUs(total * 0.25)}</span>
      <span>${formatTimeUs(total * 0.5)}</span>
      <span>${formatTimeUs(total * 0.75)}</span>
      <span>${formatTimeUs(total)}</span>
    </div>
    <div class="creator-lane" data-creator-timeline-lane>${segs}</div>
    <div class="creator-caption-lane" data-creator-caption-lane>${cueStrip}</div>
    <div class="creator-timeline-foot">
      <span>Video track · ${clips.length} clip${clips.length === 1 ? "" : "s"} · rev ${escapeHtml(String(project?.revision ?? 0))}</span>
      <span>Captions · ${cues.length} cue${cues.length === 1 ? "" : "s"}</span>
    </div>
  </section>`;
}

function videosRailHtml(videos, projects, selectedFile, selectedProjectId) {
  const projOpts = (projects || [])
    .map(
      (p) =>
        `<option value="${escapeHtml(p.project_id)}"${p.project_id === selectedProjectId ? " selected" : ""}>${escapeHtml(
          p.name || p.project_id,
        )}</option>`,
    )
    .join("");
  const projectPicker = projects?.length
    ? `<label class="creator-field"><span>Active project</span><select data-creator-project-select>${projOpts}</select></label>`
    : "";
  const items = (videos || [])
    .map(
      (v) => `<button type="button" class="creator-video-item${v.path === selectedFile ? " is-selected" : ""}" data-creator-open-video="${escapeHtml(
        v.path,
      )}">
        <span class="creator-video-name">${escapeHtml(v.name)}</span>
        <span class="creator-video-meta">${escapeHtml(v.kind)} · ${escapeHtml(v.size)}</span>
      </button>`,
    )
    .join("");
  return `<section class="studio-panel">
    <span class="studio-overline">WORKSPACE VIDEOS</span>
    ${projectPicker}
    <div class="creator-video-list">${items || '<p class="studio-note">No videos found in the workspace (.mp4, .mov, .webm, .mkv).</p>'}</div>
  </section>`;
}

function captionPreviewHtml(project) {
  const cues = extractCaptions(project);
  const rows = cues.length
    ? cues
        .slice(0, 6)
        .map(
          (c) => `<div class="creator-cue-row"><span class="creator-cue-tc">${formatTimeUs(c.start_us)}</span><span>${escapeHtml(c.text)}</span></div>`,
        )
        .join("")
    : `<p class="studio-note">No captions attached yet.</p>`;
  return `<section class="studio-panel">
    <span class="studio-overline">CAPTION TRACK</span>
    <div class="creator-cue-list" data-creator-cue-list>${rows}</div>
  </section>`;
}

export function renderCreatorVideo(creator = {}, ui = {}) {
  const projects = creator.projects || [];
  const project = creator.activeProject || null;
  const videos = creator.videos || [];
  const jobs = creator.jobs || [];
  const selectedFile = ui.selectedFile || project?.assets?.[0]?.path || videos[0]?.path || "";
  const vert = isVertical(project);
  const safeZone = ui.safeZone || (vert ? "vertical_universal" : "none");
  const safeOptions = SAFE_ZONES.map(
    ([val, label]) => `<option value="${val}"${val === safeZone ? " selected" : ""}>${label}</option>`,
  ).join("");
  const engineWarn =
    creator.status && creator.status.available === false
      ? `<p class="form-error" role="alert">The hutch-media engine is unavailable. Build hutch-media and verify FFmpeg n9.1 to enable editing and rendering.</p>`
      : "";
  const aspectLabel = vert ? "9:16" : "16:9";
  const canvasLabel = project?.canvas ? `${project.canvas.width}×${project.canvas.height}` : "native";

  return `<div class="creator-view" data-creator-view data-project-id="${escapeHtml(project?.project_id || "")}" data-selected-file="${escapeHtml(selectedFile)}">
    <div class="studio-head">
      <div>
        <h1 class="screen-heading" tabindex="-1">Video &amp; timeline studio</h1>
        <p class="studio-subtitle">${escapeHtml(selectedFile || "No video selected")} · ${escapeHtml(canvasLabel)} · Sandboxed HTTP Range 206 · Decoder released on switch</p>
      </div>
      <div class="studio-head-actions">
        <div class="studio-tabs" role="tablist" aria-label="Files and Video studio">
          <a class="studio-tab" role="tab" aria-selected="false" href="#/files">Files</a>
          <a class="studio-tab is-current" role="tab" aria-selected="true" href="#/creator">Video studio</a>
        </div>
        <hutch-button kind="secondary" size="sm" data-creator-action="new-project">New project</hutch-button>
        <hutch-button kind="primary" size="sm" data-creator-action="schedule-post">Schedule in calendar</hutch-button>
      </div>
    </div>
    ${engineWarn}
    <p class="studio-notice" data-creator-notice role="status"></p>
    <div class="creator-grid">
      <div class="creator-main-col">
        <section class="studio-panel creator-player-card">
          <div class="creator-player-head">
            <span class="studio-mono" data-creator-active-label>${escapeHtml(selectedFile || "Choose a video from the workspace")}</span>
            <div class="creator-player-badges">
              <select class="settings-select" data-creator-safezone aria-label="Platform safe zone overlay">${safeOptions}</select>
              <hutch-badge tone="primary" label="${aspectLabel}"></hutch-badge>
            </div>
          </div>
          <div class="creator-stage${vert ? " is-vertical" : ""}" data-creator-stage>
            <video class="creator-video" data-creator-video controls playsinline preload="metadata"></video>
            <div class="creator-safe-overlay" data-creator-safe-overlay data-zone="${escapeHtml(safeZone)}"${safeZone === "none" ? " hidden" : ""}><span>${escapeHtml(safeZone.replace(/_/g, " "))}</span></div>
            <p class="creator-stage-empty" data-creator-stage-empty${selectedFile ? " hidden" : ""}>Select a local video to preview with chunked Range streaming.</p>
          </div>
          <div class="creator-transport">
            <button type="button" class="row-action" data-creator-action="toggle-play">Play / Pause</button>
            <button type="button" class="row-action" data-creator-action="toggle-mute">Mute</button>
            <span class="studio-mono" data-creator-timecode>00:00.0 / 00:00.0</span>
            <span class="creator-decoder-pill" data-creator-decoder>Decoder: idle</span>
          </div>
        </section>
        <section class="creator-actions-bar" role="toolbar" aria-label="Video quick actions">
          <hutch-button kind="secondary" size="sm" data-creator-action="trim-silence">Trim silence</hutch-button>
          <hutch-button kind="secondary" size="sm" data-creator-action="generate-captions">Generate captions</hutch-button>
          <hutch-button kind="secondary" size="sm" data-creator-action="reframe-916">Reframe 9:16</hutch-button>
          <hutch-button kind="secondary" size="sm" data-creator-action="undo">Undo</hutch-button>
          <hutch-button kind="primary" size="sm" data-creator-action="render-export">Render export</hutch-button>
        </section>
        ${timelineHtml(project)}
      </div>
      <aside class="creator-rail" aria-label="Workspace videos and render queue">
        ${videosRailHtml(videos, projects, selectedFile, project?.project_id || "")}
        <section class="studio-panel">
          <span class="studio-overline">RENDER QUEUE · LIVE SSE</span>
          <div class="creator-job-list" data-creator-job-list>${renderJobList(jobs)}</div>
        </section>
        ${captionPreviewHtml(project)}
      </aside>
    </div>
  </div>`;
}
