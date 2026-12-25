import { escapeHtml } from "../util.js";
import {
  DEFAULT_ADAPTERS,
  VIDEOGEN_MODES,
  activeModelFor,
  defaultVideoGenDraft,
  estimateDraftUsd,
  requiresPromotionConfirm,
  spendCapStatus,
} from "./creator-videogen-model.js";

const e = escapeHtml;

function jobBadgeTone(state) {
  if (state === "completed") return "success";
  if (state === "rate_limited") return "warning";
  if (state === "failed") return "error";
  return "primary";
}

function renderJobCard(job) {
  const state = String(job.state || "polling");
  const isFinal = job.request?.resolution === "1080p" || job.request?.resolution === "720p";
  const label =
    state === "completed" ? (isFinal ? "FINAL READY" : "DRAFT READY")
      : state === "rate_limited" ? "429 BACKOFF"
        : state.toUpperCase();
  const detail =
    state === "rate_limited"
      ? `Retry-After backoff · poll #${job.polls || 1}`
      : state === "completed"
        ? `${job.request?.resolution || "480p"} · ${job.duration_s || 5}s · ${job.cache_hit ? "cache hit" : "downloaded"}`
        : `${job.request?.resolution || "480p"} · ${job.request?.duration_s || 5}s · ≥5s interval`;
  const actions =
    state === "completed"
      ? `${!isFinal ? `<button type="button" class="vgen-link-btn" data-vgen-promote-open="${e(job.job_id)}">Promote 1080p</button>` : ""}
         <button type="button" class="vgen-cta-mini" data-vgen-insert="${e(job.job_id)}">Insert B-roll</button>`
      : state !== "cancelled" && state !== "failed"
        ? `<button type="button" class="vgen-link-btn" data-vgen-cancel="${e(job.job_id)}">Cancel</button>`
        : "";
  return `<div class="vgen-job" data-vgen-job="${e(job.job_id)}" data-state="${e(state)}">
    <div class="vgen-job-head">
      <span class="vgen-job-id">${e(job.job_id)} · ${e(job.request?.mode || "t2v")}</span>
      <span class="vgen-badge" data-tone="${jobBadgeTone(state)}">${e(label)}</span>
    </div>
    <p class="vgen-job-meta">${e(detail)}</p>
    <div class="vgen-job-foot">
      <span class="vgen-mono">${e(job.asset_sha256 ? `sha256:${String(job.asset_sha256).slice(0, 10)}` : "No leaked keys")}</span>
      <span class="vgen-job-actions">${actions}</span>
    </div>
  </div>`;
}

/**
 * Generative B-roll drawer matching reviewed Figma `Desktop / 27b` (`764:27950`)
 * and component set `764:27949` (`State=draft_480p` / `State=promote_1080p`).
 */
export function renderVideoGenDrawer(state = {}) {
  const draft = defaultVideoGenDraft(state.draft || {});
  if (!draft.open) return "";
  const adapters = Array.isArray(state.adapters) && state.adapters.length ? state.adapters : DEFAULT_ADAPTERS;
  const jobs = Array.isArray(state.jobs) ? state.jobs : [];
  const promoteMode = Boolean(draft.promoteJobId);
  const model = activeModelFor(draft, adapters);
  const estUsd = state.estimate?.estimate?.usd ?? estimateDraftUsd(draft, adapters);
  const needsConfirm = requiresPromotionConfirm(draft);
  const cap = spendCapStatus(estUsd, state.estimate?.spend || {});
  const capTone = !cap.allowed ? "error" : needsConfirm ? "warning" : "success";
  const adapterOpts = adapters
    .map((a) => `<option value="${e(a.id)}"${a.id === draft.adapter ? " selected" : ""}>${e(a.display_name)}</option>`)
    .join("");
  const modePills = VIDEOGEN_MODES.map(
    ([id, label]) => `<button type="button" class="vgen-mode-pill${draft.mode === id ? " is-active" : ""}" data-vgen-mode="${e(id)}">${e(label)}</button>`,
  ).join("");
  const ctaLabel = promoteMode
    ? `Confirm & render ${draft.resolution} · $${estUsd.toFixed(2)}`
    : `Generate ${draft.resolution} draft · $${estUsd.toFixed(2)}`;
  const noteText = promoteMode
    ? "Reuses draft seed and stamps synthetic_media: true across timeline and YT/IG/TT validators."
    : "Defaults to a 480p 5s draft pass. 720p/1080p requires explicit confirmation and SpendBook cap clearance.";

  return `<aside class="vgen-drawer" data-vgen-drawer role="dialog" aria-label="Generative B-roll drawer" data-stage="${promoteMode ? "promote_1080p" : "draft_480p"}">
    <header class="vgen-head">
      <div>
        <span class="vgen-overline">GENERATIVE B-ROLL · UPGRADE C</span>
        <h2 class="vgen-title">${promoteMode ? "Promote draft → 1080p final" : "Generate B-roll · 480p draft"}</h2>
      </div>
      <button type="button" class="vgen-close" data-vgen-action="close" aria-label="Close generative B-roll drawer">✕</button>
    </header>
    <div class="vgen-body">
      <label class="vgen-field">
        <span class="vgen-label">ADAPTER &amp; MODEL · ${e(model)}</span>
        <select data-vgen-field="adapter" aria-label="Video generation adapter">${adapterOpts}</select>
      </label>
      <div class="vgen-modes" role="group" aria-label="Generation mode">${modePills}</div>
      <label class="vgen-field">
        <span class="vgen-label">PROMPT</span>
        <textarea rows="2" data-vgen-field="prompt" placeholder="Describe the B-roll shot or extension...">${e(draft.prompt)}</textarea>
      </label>
      <div class="vgen-continuity">
        <span class="vgen-mono-accent">CONTINUITY${draft.seed ? ` · seed ${e(String(draft.seed))}` : ""}</span>
        <p class="vgen-meta">REF: ${e(draft.reference_path || "none")} · FIRST: ${e(draft.first_frame_path || "none")} · LAST: ${e(draft.last_frame_path || "none")}</p>
      </div>
      <div class="vgen-meter" data-tone="${capTone}">
        <div class="vgen-meter-head">
          <span>${e(draft.resolution)} · ${e(String(draft.duration_s))}s · ${e(model)}</span>
          <strong class="vgen-mono">$${estUsd.toFixed(2)} est</strong>
        </div>
        <div class="vgen-meter-track"><span class="vgen-meter-fill" style="width:${cap.pct}%"></span></div>
        <p class="vgen-meter-detail">${e(cap.label)}</p>
      </div>
      <div class="vgen-note" data-tone="${promoteMode ? "warning" : "neutral"}">${e(noteText)}</div>
      <div class="vgen-prov-lock">altered_or_synthetic_content: true · locked</div>
      <div class="vgen-jobs">
        <span class="vgen-label">RECENT JOBS</span>
        ${jobs.length ? jobs.slice(0, 3).map(renderJobCard).join("") : '<p class="studio-note">No generative jobs yet.</p>'}
      </div>
    </div>
    <footer class="vgen-foot">
      <button type="button" class="vgen-btn-secondary" data-vgen-action="${promoteMode ? "cancel-promote" : "close"}">Cancel</button>
      <button type="button" class="vgen-btn-primary" data-vgen-action="${promoteMode ? "confirm-promote" : "submit-draft"}"${!cap.allowed ? " disabled" : ""}>${e(ctaLabel)}</button>
    </footer>
  </aside>`;
}
