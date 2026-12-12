let cache = null;

export async function loadTokens() {
  if (!cache) {
    const response = await fetch(new URL("../tokens/tokens.json", import.meta.url));
    if (!response.ok) throw new Error(`Could not load tokens.json (${response.status})`);
    cache = await response.json();
  }
  return cache;
}

export function escapeHtml(value) {
  return String(value)
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");
}

export function section(id, eyebrow, title, note, body) {
  return `<section class="section" id="${id}">
    <div class="section-head">
      <p class="eyebrow">${escapeHtml(eyebrow)}</p>
      <h2 class="section-title">${escapeHtml(title)}</h2>
      ${note ? `<p class="section-note">${note}</p>` : ""}
    </div>
    ${body}
  </section>`;
}

export function scoped(mode, body) {
  if (mode !== "both") return body;
  return `<div class="mode-pair">
    <div class="mode-scope" data-theme="dark"><p class="mode-label">Dark</p>${body}</div>
    <div class="mode-scope" data-theme="light"><p class="mode-label">Light</p>${body}</div>
  </div>`;
}

export function figmaStyleName(key, style) {
  return style.figmaName || key;
}

export function shortStyleName(figmaName) {
  return figmaName.replace(/^type\//, "").replaceAll("/", " / ");
}

export function styleSpecs(style) {
  return `${style.fontFamily} · ${style.fontSize} · ${style.fontWeight} · ${style.lineHeight} · ${style.letterSpacing}`;
}

export function specimen(figmaName) {
  if (figmaName.includes("mono")) return "hutch run 42 · $0.03 · 9.7s";
  if (figmaName.includes("display")) return "Hutch asks first";
  if (figmaName.includes("title")) return "A job chat, clearly";
  if (figmaName.includes("body") || figmaName.includes("reading")) {
    return "The assistant reads the message and shows what it found.";
  }
  if (figmaName.includes("label")) return "Allow once";
  if (figmaName.includes("meta")) return "09:41 · Mail · waiting";
  if (figmaName.includes("micro")) return "NOT SENT";
  return "Hutch asks first";
}

export function swatch(name, value) {
  return `<div class="swatch">
    <div class="swatch-color" style="background:${escapeHtml(value)}"></div>
    <span class="token-name">${escapeHtml(name)}</span>
    <span class="token-value">${escapeHtml(value)}</span>
  </div>`;
}

export function iconCell(name) {
  return `<div class="icon-cell"><hutch-icon name="${escapeHtml(name)}" size="lg"></hutch-icon><span>${escapeHtml(name)}</span></div>`;
}
