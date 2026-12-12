const KEY = "hutch.theme";
const CHOICES = new Set(["system", "light", "dark"]);

export function themeChoice() {
  try {
    const stored = localStorage.getItem(KEY);
    return CHOICES.has(stored) ? stored : "system";
  } catch {
    return "system";
  }
}

export function systemTheme() {
  return window.matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark";
}

export function resolvedTheme(choice = themeChoice()) {
  if (choice === "light" || choice === "dark") return choice;
  return systemTheme();
}

export function applyTheme(choice = themeChoice()) {
  const resolved = resolvedTheme(choice);
  document.documentElement.dataset.theme = resolved;
  document.documentElement.dataset.themeChoice = choice;
  document.documentElement.style.colorScheme = resolved;
  return resolved;
}

export function setTheme(choice) {
  const next = CHOICES.has(choice) ? choice : "system";
  try {
    localStorage.setItem(KEY, next);
  } catch {
    // A blocked storage write leaves the in-memory theme in place.
  }
  const resolved = applyTheme(next);
  window.dispatchEvent(new CustomEvent("hutch-theme", { detail: { choice: next, resolved } }));
  return resolved;
}

export function watchSystem(handler) {
  const media = window.matchMedia("(prefers-color-scheme: light)");
  media.addEventListener("change", () => {
    if (themeChoice() === "system") {
      applyTheme("system");
      handler(resolvedTheme("system"));
    }
  });
}
