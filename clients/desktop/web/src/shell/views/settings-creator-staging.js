import { escapeHtml } from "../util.js";
import { stagingChips } from "../settings-creator-model.js";

const e = escapeHtml;
const TIERS = [
  ["export", "Export bundle"],
  ["s3", "S3 / R2 bucket"],
];

export function stagingTier(view, ui = {}) {
  return ui.stagingTier || (view?.configured ? "s3" : "export");
}

function tierToggle(tier) {
  const buttons = TIERS.map(
    ([id, label]) =>
      `<button type="button" role="radio" aria-checked="${id === tier}" class="studio-seg-option" data-creator-staging-tier="${id}">${label}</button>`,
  ).join("");
  return `<div class="studio-seg cs-tier-seg" role="radiogroup" aria-label="Instagram media staging">${buttons}</div>`;
}

function field(name, label, value, placeholder) {
  return `<label class="cs-field"><span>${label}</span><input type="text" data-staging-field="${name}" value="${e(value || "")}" placeholder="${e(placeholder)}" autocomplete="off" spellcheck="false"></label>`;
}

function exportBody(view) {
  const note = view?.configured
    ? `Instagram posts currently stage through your bucket. Switching to Export bundle needs the saved bucket settings and access key removed.
       <button type="button" class="creator-link-danger" data-creator-staging-remove>Remove staging settings and key</button>`
    : "Hutch writes the post as an Export bundle and you upload the media yourself. To publish to Instagram directly, switch to your own S3 or R2 bucket.";
  return `<p class="cs-note">${note}</p>`;
}

function chipsHtml(view) {
  return stagingChips(view)
    .map((chip) => `<span class="cs-chip" data-tone="${chip.tone}">${e(chip.text)}</span>`)
    .join("");
}

function s3Body(view) {
  const configured = Boolean(view?.configured);
  return `<div class="cs-fields">
      ${field("endpoint", "Endpoint", view?.endpoint, "https://<account>.r2.cloudflarestorage.com")}
      ${field("bucket", "Bucket", view?.bucket, "my-staging-bucket")}
      ${field("region", "Region", view?.region, "auto")}
      ${field("key_prefix", "Key prefix", view?.key_prefix, "staged/")}
    </div>
    <div class="cs-staging-row">
      <div class="cs-chips">${chipsHtml(view)}</div>
      <div class="cs-staging-actions">
        <hutch-button kind="secondary" size="sm" data-creator-staging-key>${configured ? "Replace key" : "Add key"}</hutch-button>
        <hutch-button kind="primary" size="sm" data-creator-staging-test${configured ? "" : " disabled"}>Test staging</hutch-button>
      </div>
    </div>
    <p class="cs-note">Objects use random UUID keys, are served by ${Math.round((view?.ttl_seconds || 900) / 60)}-minute presigned URLs and are deleted after publish. Use a private bucket.</p>`;
}

/** Instagram media staging card (Figma Settings 28b): Export bundle, or your own S3 / R2 bucket. */
export function stagingCardHtml(view, ui = {}) {
  const tier = stagingTier(view, ui);
  return `<div class="cs-staging" data-creator-staging data-tier="${tier}">
    <div class="cs-staging-head"><span class="studio-overline">INSTAGRAM MEDIA STAGING</span>${tierToggle(tier)}</div>
    ${tier === "s3" ? s3Body(view) : exportBody(view)}
  </div>`;
}
