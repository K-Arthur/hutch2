import { extractClips } from "./views/creator-video-model.js";

// "Reframe 9:16": the daemon's set_reframe op is per clip, so centre every video
// clip first and flip the canvas last. If an op fails midway the clips are merely
// centred on the old canvas, never the other way round.
export function reframeOps(project) {
  const ids = extractClips(project)
    .map((clip) => clip?.id || clip?.clip_id)
    .filter(Boolean);
  if (!ids.length) throw new Error("This project has no video clips to reframe.");
  const fps = project?.canvas?.fps || "30/1";
  return [
    ...ids.map((clip_id) => ({ type: "set_reframe", clip_id, mode: "center" })),
    { type: "set_canvas", width: 1080, height: 1920, fps },
  ];
}
