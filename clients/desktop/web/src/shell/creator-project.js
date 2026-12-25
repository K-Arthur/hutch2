import { projectSourcePath } from "./views/creator-video-model.js";

// Projects made from the Video Studio are named after their source file. Reuse
// one when it really was built from `file` (verified through its asset path),
// so choosing a video again does not pile up duplicate projects.
export async function findProjectForFile(api, projects, file) {
  const name = file.split("/").pop();
  for (const entry of Array.isArray(projects) ? projects : []) {
    if (entry?.name !== name) continue;
    const detail = await api.mediaProjectGet(entry.project_id);
    if (projectSourcePath(detail) === file) return detail;
  }
  return null;
}
