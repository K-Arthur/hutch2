// Small display formatting helpers shared by coding screens.

export function shortPath(path, keep = 3) {
  const text = String(path || "");
  if (!text) return "";
  const home = text.replace(/^\/home\/[^/]+/, "~");
  const parts = home.split("/").filter(Boolean);
  if (parts.length <= keep) return home;
  return `${home.startsWith("/") ? "/" : ""}…/${parts.slice(-keep).join("/")}`;
}

export function fileName(path) {
  const parts = String(path || "").split("/").filter(Boolean);
  return parts.at(-1) || path || "";
}

export function truncate(text, limit = 72) {
  const value = String(text || "").replace(/\s+/g, " ").trim();
  return value.length > limit ? `${value.slice(0, limit - 1)}…` : value;
}

export function expiryLabel(iso) {
  if (!iso) return "";
  const ms = new Date(iso).getTime() - Date.now();
  if (!Number.isFinite(ms)) return "";
  if (ms <= 0) return "expired";
  const minutes = Math.ceil(ms / 60000);
  return `${minutes} min`;
}

export function countLabel(count, singular, plural = `${singular}s`) {
  return `${count} ${count === 1 ? singular : plural}`;
}
