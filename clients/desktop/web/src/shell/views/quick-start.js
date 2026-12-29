import { escapeHtml } from "../util.js";
import { brandMark } from "../brand.js";
import { readyMadeCard, readyMadeTask, welcomeTasks } from "../ready-made-tasks.js";

// The quick start (Figma AL01 to AL04): one choice, then Hutch sets itself up
// and runs that task. "Set things up myself" leaves for the full setup.

function shell(title, copy, body, foot = "") {
  return `<div class="quick-start" data-quick-start>
    <div class="quick-start-mark" aria-hidden="true">${brandMark()}</div>
    <h1 class="quick-start-title view-title" tabindex="-1">${escapeHtml(title)}</h1>
    <p class="quick-start-copy">${escapeHtml(copy)}</p>
    ${body}
    ${foot}
  </div>`;
}

function errorBox(quick) {
  if (!quick.error) return "";
  return `<p class="quick-start-error" data-quick-error role="alert">${escapeHtml(quick.error)}</p>`;
}

function starterLine(quick) {
  const starter = quick.starter;
  if (!starter) return "Hutch is checking which starter AI suits this computer.";
  const size = quick.size?.size ? `, ${quick.size.size}` : "";
  const why =
    starter.reason === "memory_unknown"
      ? " Hutch couldn't read this computer's memory, so it picked the smaller one."
      : "";
  return `Hutch downloads a starter AI that suits this computer: ${starter.name}${size}. Nothing you type leaves this computer.${why}`;
}

function welcome(quick) {
  const chosen = quick.taskId || "plan-week";
  const task = readyMadeTask(chosen);
  const cards = welcomeTasks()
    .map((item) => readyMadeCard(item, { selected: item.id === chosen, attr: "data-quick-task" }))
    .join("");
  const body = `<div class="quick-start-grid" role="group" aria-label="Things to try first">${cards}</div>
    <div class="quick-start-panel" data-quick-starter>
      <span class="ready-task-icon" aria-hidden="true"><hutch-icon name="cpu" size="sm"></hutch-icon></span>
      <span class="ready-task-text">
        <span class="ready-task-title">Free, and it runs on this computer</span>
        <span class="ready-task-note">${escapeHtml(starterLine(quick))}</span>
      </span>
      <button class="onboarding-text-button" type="button" data-quick-change>Change</button>
    </div>
    ${errorBox(quick)}
    <hutch-button kind="primary" block class="quick-start-go" data-quick-go ${quick.starter ? "" : "disabled"}>Start: ${escapeHtml(task?.title || "")}</hutch-button>`;
  const foot = `<p class="quick-start-foot">No account and no card. <button class="onboarding-text-button" type="button" data-quick-advanced>Set things up myself</button></p>`;
  return shell(
    "Welcome to Hutch",
    "Pick one thing to try first. You'll see a real result in a few minutes, and Hutch asks before it changes anything.",
    body,
    foot,
  );
}

function stepRow(icon, title, note, state, extra = "", noteAttr = "") {
  const word = { done: "Done", now: "Now", waiting: "Waiting", failed: "Stopped" }[state] || state;
  return `<li class="quick-step" data-quick-step-state="${escapeHtml(state)}">
    <span class="ready-task-icon" aria-hidden="true"><hutch-icon name="${escapeHtml(icon)}" size="sm"></hutch-icon></span>
    <span class="ready-task-text">
      <span class="ready-task-title">${escapeHtml(title)}</span>
      <span class="ready-task-note"${noteAttr}>${escapeHtml(note)}</span>
      ${extra}
    </span>
    <span class="quick-step-state">${escapeHtml(word)}</span>
  </li>`;
}

function progressBar(download) {
  const percent = download?.percent ?? 0;
  return `<span class="onboarding-progress" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${percent}" aria-label="Starter AI download"><span class="onboarding-progress-fill" style="width: ${percent}%"></span></span>`;
}

function preparing(quick) {
  const task = readyMadeTask(quick.taskId) || readyMadeTask("plan-week");
  const download = quick.download || {};
  const folderState = quick.workspace ? "done" : "now";
  const downloadState = quick.connected ? "done" : download.status === "failed" ? "failed" : quick.workspace ? "now" : "waiting";
  const downloadNote = quick.connected
    ? `${quick.starter?.name || "The starter AI"} is ready.`
    : download.message || `${quick.starter?.name || "The starter AI"} from Ollama${quick.size?.size ? `, ${quick.size.size}` : ""}.`;
  const rows = [
    stepRow(
      "folder",
      "Made your Hutch folder",
      `${quick.workspace || "Your Hutch folder"}. Hutch reads here freely and asks before saving or deleting anything.`,
      folderState,
    ),
    stepRow(
      "download",
      "Downloading the starter AI",
      downloadNote,
      downloadState,
      downloadState === "now" ? progressBar(download) : "",
      " data-quick-download-note",
    ),
    stepRow("calendar", task.title, "Starts as soon as the starter AI is ready.", quick.connected ? "now" : "waiting"),
  ].join("");
  const body = `<ol class="quick-steps" aria-label="Setup progress">${rows}</ol>
    <p class="quick-start-note"><hutch-icon name="lock" size="xs" aria-hidden="true"></hutch-icon> Nothing you type leaves this computer. The starter AI is free and works offline once it has downloaded.</p>
    ${errorBox(quick)}`;
  const foot = `<p class="quick-start-foot"><button class="onboarding-text-button" type="button" data-quick-need-app>Choose a different AI</button></p>`;
  return shell(
    "Getting Hutch ready",
    "This happens once. You can keep using your computer, and Hutch starts your task when it's ready.",
    body,
    foot,
  );
}

function choiceRow({ icon, title, note, action, label, primary = false, badge = "" }) {
  return `<div class="quick-choice" data-quick-choice${primary ? ' data-recommended="true"' : ""}>
    <span class="ready-task-icon" aria-hidden="true"><hutch-icon name="${escapeHtml(icon)}" size="sm"></hutch-icon></span>
    <span class="ready-task-text">
      <span class="ready-task-title">${escapeHtml(title)}${badge ? ` <span class="quick-badge">${escapeHtml(badge)}</span>` : ""}</span>
      <span class="ready-task-note">${escapeHtml(note)}</span>
    </span>
    <hutch-button kind="${primary ? "primary" : "secondary"}" size="sm" ${action}>${escapeHtml(label)}</hutch-button>
  </div>`;
}

function needApp(quick) {
  const body = `<div class="quick-choices">
      ${choiceRow({
        icon: "download",
        title: "Install Ollama, the private choice",
        badge: "Recommended",
        note: "Free, from ollama.com. Then Hutch fetches the starter AI and nothing you type leaves this computer.",
        action: 'data-quick-open="ollama"',
        label: "Open ollama.com",
        primary: true,
      })}
      ${choiceRow({
        icon: "cloud",
        title: "Use a free AI account instead",
        note: "Groq gives free use without a card, with daily limits. Your chats go to Groq while you use it.",
        action: "data-quick-groq",
        label: "Set it up",
      })}
      ${choiceRow({
        icon: "key",
        title: "Use an AI service I already pay for",
        note: "OpenAI, Anthropic, Google, OpenRouter and more. You pay them directly.",
        action: "data-quick-paid",
        label: "Choose",
      })}
    </div>
    ${errorBox(quick)}
    <p class="quick-start-note" data-quick-watching><hutch-icon name="clock" size="xs" aria-hidden="true"></hutch-icon> Checking for Ollama every few seconds</p>`;
  return shell(
    "One free app is needed to run AI here",
    "Ollama runs AI models on your own computer. It's free and comes from ollama.com. Hutch notices when it's installed, so you don't need to come back here.",
    body,
    `<p class="quick-start-foot"><button class="onboarding-text-button" type="button" data-quick-back>Back</button></p>`,
  );
}

function groq(quick) {
  const steps = `<ol class="quick-steps" aria-label="Free AI account steps">
      ${stepRow("globe", "Open Groq and sign in", "Groq makes fast AI. Sign in with Google or your email.", "1", '<hutch-button kind="secondary" size="sm" data-quick-open="groq">Open groq.com</hutch-button>')}
      ${stepRow("key", "Make a key", "Choose API Keys, then Create API Key. Give it any name, like Hutch, and copy it.", "2")}
      ${stepRow(
        "lock",
        "Paste it here",
        "Hutch keeps it in this computer's password store, never in a file.",
        "3",
        `<span class="quick-key-row"><input class="onboarding-input" type="password" autocomplete="off" spellcheck="false" data-quick-groq-key aria-label="Groq key" placeholder="gsk_…"><hutch-button kind="primary" size="sm" data-quick-groq-check ${quick.busy ? "loading disabled" : ""}>Check it</hutch-button></span>`,
      )}
    </ol>
    <p class="quick-start-note"><hutch-icon name="info" size="xs" aria-hidden="true"></hutch-icon> What Groq sees: the chats you send while this account is in use. Groq says it keeps them only briefly, for up to 30 days when checking for abuse. Its free plan has daily limits.</p>
    ${errorBox(quick)}`;
  return shell(
    "Set up a free AI account",
    "Takes about two minutes. You need a Google account or an email address, and no card.",
    steps,
    `<p class="quick-start-foot"><button class="onboarding-text-button" type="button" data-quick-need-app>Back</button></p>`,
  );
}

export function renderQuickStart(quick = {}) {
  const phase = quick.phase || "welcome";
  const html =
    phase === "preparing" ? preparing(quick) : phase === "need-app" ? needApp(quick) : phase === "groq" ? groq(quick) : welcome(quick);
  return `<div class="onboarding-view quick-start-view" data-onboarding-view data-quick-phase="${escapeHtml(phase)}">${html}</div>`;
}
