// Bots (Figma R01, R03, R06, R07, R08, U10): installed bot packages, the
// install review, an offered update and a refused file. Data:
// GET /v1/bot-packages, POST /v1/bot-packages/review and /v1/bot-packages.
import { escapeHtml as esc } from "../util.js";

function date(iso) {
  const value = new Date(iso || "");
  return Number.isNaN(value.getTime()) ? "" : value.toLocaleDateString();
}

function card(pkg) {
  const update = pkg.update_available
    ? `<div class="abc-banner" role="status">Version ${esc(pkg.update_available)} is waiting. Your agents keep version ${esc(pkg.version)} until you accept it.
      <hutch-button kind="secondary" size="sm" data-action="bot-update" data-package-id="${esc(pkg.package_id)}">Review and accept</hutch-button></div>`
    : "";
  const chat = pkg.conversation_id
    ? `<a class="row-action" href="#/conversations/${esc(pkg.conversation_id)}">Open its conversation</a>`
    : "";
  return `<article class="abc-bot" aria-labelledby="bot-${esc(pkg.package_id)}">
    <h2 id="bot-${esc(pkg.package_id)}" class="abc-card-name">${esc(pkg.name)} <span class="abc-pill">v${esc(pkg.version)}</span></h2>
    <p class="abc-card-sub">Installed ${esc(date(pkg.installed_at))} · publisher key <code>${esc(pkg.publisher_key.slice(0, 8))}…${esc(pkg.publisher_key.slice(-4))}</code></p>
    <p class="abc-card-sub">Agents: ${pkg.agent_ids.map((id) => `<a href="#/agents/${esc(id)}">${esc(id)}</a>`).join(", ")}</p>
    ${update}
    <div class="abc-actions">${chat}<button type="button" class="row-action" data-action="bot-remove" data-package-id="${esc(pkg.package_id)}">Remove</button></div>
  </article>`;
}

export function renderBots(list, error = null) {
  const packages = list?.packages || [];
  const intro = `<p class="abc-intro">A bot packages one or more agents with the conversation they open and the permissions they need, so you can share a setup that works. Bots are files you hand to someone. Hutch has no store and uploads nothing.</p>`;
  const actions = `<div class="abc-actions"><hutch-button kind="secondary" data-action="bot-install-file">Install from file</hutch-button><hutch-button kind="primary" data-action="bot-new">New bot</hutch-button></div>`;
  const failure = error ? `<div class="abc-banner abc-banner--error" role="alert">${esc(error)}</div>` : "";
  if (!packages.length && !error) {
    return `<div class="abc-page">${intro}<section class="abc-empty" aria-labelledby="bots-empty-title">
      <h2 id="bots-empty-title" class="abc-empty-title">No bots yet</h2>
      <p class="abc-empty-body">Package agents you have into a signed file, or install a file someone sent you. You see every permission before anything is created.</p>
      ${actions}</section></div>`;
  }
  return `<div class="abc-page">${intro}${failure}${actions}
    <div class="abc-bots">${packages.map(card).join("")}</div>
    <p class="abc-note">Installing a bot never widens what your policy allows. Your agents keep their version until you accept an update.</p>
  </div>`;
}

const ACTION_WORDS = {
  install: "Install",
  update: "Accept update",
  already_installed: "Already installed",
  older_version: "A newer version is installed",
  publisher_changed: "Different publisher",
};

function reviewAgents(review) {
  return review.agents.map((agent) => `<li class="abc-review-agent"><span class="abc-card-name">${esc(agent.name)}</span>
    <span class="abc-card-sub">${esc(agent.job_description)} · becomes <code>${esc(agent.agent_id)}</code>${agent.starts_paused ? " · added paused" : ""}</span></li>`).join("");
}

function publisherLine(review) {
  const who = review.publisher.yours ? "Signed with your own key" : "Signed with key";
  return `${who} <code>${esc(review.publisher.fingerprint)}</code>.`;
}

export function reviewDialogBody(review) {
  const blockers = [];
  if (review.missing_skills.length) blockers.push(`Add these skills first: ${review.missing_skills.join(", ")}.`);
  if (review.conflicts.length) blockers.push(`These agent ids are already taken: ${review.conflicts.join(", ")}.`);
  if (review.action === "publisher_changed") blockers.push("This bot is installed from a different publisher key, so this file can't replace it.");
  if (review.action === "older_version" || review.action === "already_installed") blockers.push("This version, or a newer one, is already installed.");
  const entry = review.entry;
  const room = entry.kind === "group" ? `a group led by ${entry.lead}` : `a direct conversation with ${entry.lead}`;
  return `<p class="abc-note">${publisherLine(review)} Digest <code>${esc(review.digest.slice(0, 12))}</code>.</p>
    <section class="abc-review-block"><h3 class="abc-section-label">Creates ${review.agents.length} ${review.agents.length === 1 ? "agent" : "agents"} and ${esc(room)}</h3>
    <ul class="abc-review-agents">${reviewAgents(review)}</ul>
    <p class="abc-note">Each agent gets empty memory and its own new folder.</p></section>
    <section class="abc-review-block"><h3 class="abc-section-label">In plain words, these agents</h3>
    <ul class="abc-words">${review.permission_words.map((line) => `<li>${esc(line)}</li>`).join("")}</ul></section>
    <section class="abc-review-block"><h3 class="abc-section-label">It cannot</h3>
    <ul class="abc-words abc-words--no"><li>Widen what your policy allows</li><li>Bring memory, sign-ins, keys or files with it</li><li>Change your agents later without your yes</li></ul></section>
    ${blockers.length ? `<div class="abc-banner abc-banner--error" role="alert">${blockers.map(esc).join(" ")}</div>` : ""}`;
}

export function reviewCanProceed(review) {
  return (review.action === "install" || review.action === "update")
    && !review.missing_skills.length && !review.conflicts.length;
}

export function reviewTitle(review) {
  return review.action === "update"
    ? `Update ${review.name} to ${review.version}?`
    : `Install ${review.name} ${review.version}?`;
}

export function reviewConfirm(review) {
  return ACTION_WORDS[review.action] || "Install";
}

export function signatureFailedBody(error) {
  return `<p>Hutch checked this file before creating anything, and it can't be installed.</p>
    <p class="abc-banner abc-banner--error">${esc(error.message || "The signature does not match.")}</p>
    <p class="abc-note">Nothing was created. Ask the person who sent it for a fresh copy.</p>`;
}
