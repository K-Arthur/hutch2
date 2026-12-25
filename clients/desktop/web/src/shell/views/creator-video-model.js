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

export function isVertical(project) {
  const w = Number(project?.canvas?.width || 0);
  const h = Number(project?.canvas?.height || 0);
  return h > w && w > 0;
}

// The daemon stores project assets as a map keyed by asset id (`a1`, `a2`, ...).
// The source file of a project is the asset behind the first video clip.
export function projectSourcePath(project) {
  const assets = project?.assets;
  if (Array.isArray(assets)) return assets[0]?.path || "";
  if (!assets || typeof assets !== "object") return "";
  const clip = extractClips(project).find((item) => item?.asset && assets[item.asset]?.path);
  if (clip) return assets[clip.asset].path;
  return Object.values(assets).find((asset) => asset?.path)?.path || "";
}

// True when edits to `project` would apply to the video the user is looking at.
export function projectMatchesFile(project, file) {
  if (!project?.project_id) return false;
  const source = projectSourcePath(project);
  return !file || !source || source === file;
}
