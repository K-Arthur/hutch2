import { escapeHtml } from "./util.js";

// One-tap starting points (Figma AL01 and AL06). Each one is an ordinary
// prompt sent through the normal chat path, so it runs under the same
// approvals as anything typed. `start` says what the tap does:
// "send" runs it now, "draft" puts it in the composer for the person to
// finish (the task needs their text), "private" opens a private chat.
export const READY_MADE_TASKS = [
  {
    id: "plan-week",
    title: "Plan my week",
    note: "Reads the notes in your Hutch folder and drafts your week. Changes nothing until you say yes.",
    icon: "calendar",
    start: "send",
    welcome: true,
    prompt:
      "Help me plan this week. Look for notes, to-do lists or plans in my Hutch folder and use what you find. " +
      "Then write a short plan with one main focus for each day from Monday to Sunday, and leave time to rest. " +
      "If the folder has nothing useful yet, make a simple starter plan and ask me what's on my plate. " +
      "Don't create, change or delete any files.",
  },
  {
    id: "make-short",
    title: "Make the long thing short",
    note: "Pick a document or paste a long text. You get the key points first.",
    icon: "file",
    start: "draft",
    welcome: true,
    prompt: "Make this short. Give me the key points first, in five lines or fewer:\n\n",
  },
  {
    id: "job-search",
    title: "Keep my job search in one place",
    note: "A list of your applications, what is due, and follow-ups drafted for your yes.",
    icon: "list",
    start: "send",
    welcome: true,
    prompt:
      "Help me keep my job search in one place. Make a simple table of my applications with columns for " +
      "company, role, date applied, next step and when it's due. Ask me which jobs I've applied to so far, " +
      "then offer to save the table in my Hutch folder. Don't save or send anything until I say yes.",
  },
  {
    id: "tidy-files",
    title: "Tidy my files",
    note: "Hutch plans how to sort a messy folder and moves nothing until you agree.",
    icon: "folder",
    start: "send",
    welcome: true,
    prompt:
      "Look at the files in my Hutch folder and suggest a tidier way to sort them into folders. " +
      "Show me the plan first as a short list of what would go where. " +
      "Don't move, rename or delete anything until I say yes.",
  },
  {
    id: "plan-posts",
    title: "Plan my posts for the week",
    note: "Drafts and a schedule for your posts. Nothing is posted for you.",
    icon: "chart",
    start: "send",
    welcome: false,
    prompt:
      "Help me plan my social media posts for this week. Ask me what I want to talk about and where I post, " +
      "then suggest five posts with a short draft and a day for each. Don't post anything.",
  },
  {
    id: "private",
    title: "A chat that keeps nothing",
    note: "A private chat. Nothing is remembered, and only its cost is kept.",
    icon: "lock",
    start: "private",
    welcome: false,
    prompt: "",
  },
];

export function readyMadeTask(id) {
  return READY_MADE_TASKS.find((task) => task.id === id) || null;
}

export function welcomeTasks() {
  return READY_MADE_TASKS.filter((task) => task.welcome);
}

export function readyMadeCard(task, { selected = false, attr = "data-ready-task" } = {}) {
  return `<button class="ready-task" type="button" ${attr}="${escapeHtml(task.id)}" aria-pressed="${selected}">
    <span class="ready-task-icon" aria-hidden="true"><hutch-icon name="${escapeHtml(task.icon)}" size="sm"></hutch-icon></span>
    <span class="ready-task-text">
      <span class="ready-task-title">${escapeHtml(task.title)}</span>
      <span class="ready-task-note">${escapeHtml(task.note)}</span>
    </span>
  </button>`;
}

export function renderReadyMadeTasks() {
  return `<section class="ready-tasks" data-ready-tasks aria-labelledby="ready-tasks-title">
    <h2 class="ready-tasks-title" id="ready-tasks-title">Start from a ready-made task</h2>
    <p class="ready-tasks-copy">Each one tells Hutch what to do and asks you for anything it needs. Hutch still asks before it saves, sends or deletes.</p>
    <div class="ready-tasks-grid">${READY_MADE_TASKS.map((task) => readyMadeCard(task)).join("")}</div>
  </section>`;
}
