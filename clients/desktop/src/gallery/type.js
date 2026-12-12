import { escapeHtml, section, shortStyleName, specimen, styleSpecs } from "./util.js";

const GROUP_ORDER = [
  "type/system",
  "type/title",
  "type/body",
  "type/label",
  "type/meta",
  "type/micro",
  "type/mono",
  "type/web",
  "type/canvas",
  "type/site",
];

function groupName(figmaName) {
  const parts = figmaName.split("/");
  return parts.length > 1 ? `${parts[0]}/${parts[1]}` : figmaName;
}

export function renderType(tokens) {
  const groups = new Map();
  for (const [key, style] of Object.entries(tokens.typography.allStyles)) {
    const name = groupName(style.figmaName);
    if (!groups.has(name)) groups.set(name, []);
    groups.get(name).push([key, style]);
  }
  const ordered = [...groups.entries()].sort(([a], [b]) => {
    const ai = GROUP_ORDER.indexOf(a);
    const bi = GROUP_ORDER.indexOf(b);
    if (ai === -1 && bi === -1) return a.localeCompare(b);
    if (ai === -1) return 1;
    if (bi === -1) return -1;
    return ai - bi;
  });
  const body = ordered
    .map(([name, styles]) => `<div class="type-group">
      <h3 class="type-group-title">${escapeHtml(name)} · ${styles.length}</h3>
      ${styles
        .map(([key, style]) => `<div class="type-specimen">
          <p class="${key}">${escapeHtml(specimen(style.figmaName))}</p>
          <div class="type-specs">
            <span>${escapeHtml(style.figmaName)}</span>
            <span>${escapeHtml(styleSpecs(style))}</span>
            <span>.${escapeHtml(key)}</span>
          </div>
        </div>`)
        .join("")}
    </div>`)
    .join("");
  return section(
    "type",
    "01 Foundation · type",
    "Text styles",
    `${Object.keys(tokens.typography.allStyles).length} local text styles. Product UI uses Geist and Geist Mono; ` +
      "the website and canvas styles name Barlow Semi Condensed (the website track). The app bundles Geist, " +
      "so website specimens fall back where Barlow is not present.",
    `<div class="type-groups">${body}</div>`,
  );
}
