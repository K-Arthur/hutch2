import { api } from "./state.js";

export function stageNow(name) {
  api.shellStage(name, performance.timeOrigin + performance.now()).catch(() => {});
}

export function stageAfterPaint(name) {
  window.requestAnimationFrame(() =>
    window.requestAnimationFrame(() => stageNow(name)),
  );
}

export function reportSkeletonStage() {
  if (window.__hutchSkeletonAt) {
    api.shellStage("skeleton", window.__hutchSkeletonAt).catch(() => {});
    window.__hutchSkeletonAt = 0;
  } else if (!window.__hutchSkeletonStaged) {
    stageAfterPaint("skeleton");
  }
}
