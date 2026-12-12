import { escapeHtml, section, swatch } from "./util.js";

function colorGroup(title, entries) {
  return `<div class="color-group">
    <h3 class="type-group-title">${title}</h3>
    <div class="color-grid">${entries.map(([name, value]) => swatch(name, value)).join("")}</div>
  </div>`;
}

function modeColors(tokens, mode) {
  const roles = Object.entries(tokens.color[mode]);
  const extras = Object.entries(tokens.color.extras[mode]);
  return `<div class="color-groups">
    ${colorGroup(`C5 roles · ${roles.length}`, roles)}
    ${colorGroup(`Figma extras · ${extras.length}`, extras)}
  </div>`;
}

export function renderColors(tokens, mode) {
  const body = mode === "both"
    ? `<div class="mode-pair">
        <div class="mode-scope" data-theme="dark"><p class="mode-label">Dark</p>${modeColors(tokens, "dark")}</div>
        <div class="mode-scope" data-theme="light"><p class="mode-label">Light</p>${modeColors(tokens, "light")}</div>
      </div>`
    : modeColors(tokens, mode);
  const web = colorGroup(
    `Website palette · ${Object.keys(tokens.color.web).length} (single mode)`,
    Object.entries(tokens.color.web),
  );
  const component = colorGroup(
    "Component colours",
    Object.entries(tokens.color.component || {}),
  );
  return section(
    "colors",
    "01 Foundation · colour",
    "Colour variables",
    "Dark and Light are the same variables, regenerated from the finished Figma file. " +
      "The 31 app variables are the 24 C5 roles plus 7 Figma extras; the website palette is separate. " +
      "Every difference from the C5 snapshot is recorded in <span class=\"mono\">design/evidence/token-diff.md</span>.",
    body + web + component,
  );
}
