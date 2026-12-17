import { applyTheme, setTheme } from "./theme.js";

export const DEFAULT_APPEARANCE = {
  theme: "system",
  contrast: "system",
  text_size: "default",
  density: "comfortable",
  motion: "system",
};

export function normalizeAppearance(raw = {}) {
  const pick = (val, allowed, fallback) => (allowed.has(val) ? val : fallback);
  return {
    theme: pick(raw.theme, new Set(["system", "light", "dark"]), DEFAULT_APPEARANCE.theme),
    contrast: pick(raw.contrast, new Set(["system", "standard", "more"]), DEFAULT_APPEARANCE.contrast),
    text_size: pick(raw.text_size, new Set(["small", "default", "large"]), DEFAULT_APPEARANCE.text_size),
    density: pick(raw.density, new Set(["comfortable", "compact"]), DEFAULT_APPEARANCE.density),
    motion: pick(raw.motion, new Set(["system", "reduced", "full"]), DEFAULT_APPEARANCE.motion),
  };
}

export function resolveContrast(choice, prefersMore = false) {
  if (choice === "more") return "more";
  if (choice === "standard") return "standard";
  return prefersMore ? "more" : "standard";
}

export function resolveMotion(choice, prefersReduced = false) {
  if (choice === "reduced") return "reduced";
  if (choice === "full") return "full";
  return prefersReduced ? "reduced" : "full";
}

export function applyAppearance(raw = {}) {
  const prefs = normalizeAppearance(raw);
  if (typeof document === "undefined") return prefs;
  if (typeof window !== "undefined") {
    if (prefs.theme !== document.documentElement.dataset.themeChoice) {
      setTheme(prefs.theme);
    } else {
      applyTheme(prefs.theme);
    }
  }
  const prefersMore =
    typeof window !== "undefined" &&
    window.matchMedia?.("(prefers-contrast: more)")?.matches;
  const prefersReduced =
    typeof window !== "undefined" &&
    window.matchMedia?.("(prefers-reduced-motion: reduce)")?.matches;
  const root = document.documentElement;
  root.dataset.contrast = resolveContrast(prefs.contrast, Boolean(prefersMore));
  root.dataset.contrastChoice = prefs.contrast;
  root.dataset.textSize = prefs.text_size;
  root.dataset.density = prefs.density;
  root.dataset.motion = resolveMotion(prefs.motion, Boolean(prefersReduced));
  root.dataset.motionChoice = prefs.motion;
  return prefs;
}
