/* Screen renderers for the S3.4 mobile shell. */
(function (root) {
  "use strict";

  const M = root.HutchModels;
  const U = root.HutchUI;
  const AR = root.HutchApprovalRender;
  const AM = root.HutchApprovalModels;
  const esc = U.esc;
  const icon = U.icon;
  const avatar = U.avatar;
  const statusDot = U.statusDot;

  function renderWelcome(state) {
    const note = state.welcomeNote
      ? `<div class="info-panel"><strong>Hutch needs a computer first</strong>` +
        `<p>Install Hutch on your Mac, Windows or Linux computer, then come back to pair this phone.</p></div>`
      : "";
    return `<section class="screen welcome-screen"><div class="screen-body">` +
      `<div class="welcome-brand">${U.brandLockup("Hutch")}</div>` +
      `<div class="hero-ring">${avatar("capsule", 104, "")}</div>` +
      `<h1 class="display-title">Hutch, in your pocket</h1>` +
      `<p class="lede">Hutch works on your computer. This app shows you what it is doing and asks before anything leaves, spends or cannot be undone.</p>` +
      `<ul class="points">` +
      `<li>${icon("eye", 18)}<span>Watch jobs as they run</span></li>` +
      `<li>${icon("check", 18)}<span>Allow or deny with one thumb</span></li>` +
      `<li>${icon("monitor", 18)}<span>Jobs only ever run on your computer</span></li>` +
      `</ul>${note}</div><div class="screen-footer">` +
      `<button class="btn btn-primary" type="button" data-action="go-pair">Pair with your computer</button>` +
      `<button class="btn btn-secondary" type="button" data-action="no-computer">I don't have Hutch on a computer yet</button>` +
      `</div></section>`;
  }

  function renderPair(state) {
    const busy = state.pairingBusy ? " disabled" : "";
    const label = state.pairingBusy ? "Pairing…" : "Pair this phone";
    return `<section class="screen pair-screen">` +
      `<header class="topbar sub-header">` +
      `<button class="icon-btn" type="button" data-action="back-welcome" aria-label="Close">${icon("x", 20)}</button>` +
      `<div class="sub-title"></div><div class="header-right"></div></header>` +
      `<div class="screen-body pair-body">` +
      `<h1 class="page-title">Pair with your computer</h1>` +
      `<p class="lede">On your computer, open Hutch and go to Settings, then Phone, then Pair a phone. Paste the pairing payload it shows.</p>` +
      `<form class="pair-form" data-action="pair-submit">` +
      `<label>Pairing payload<textarea id="pair-payload" rows="2" autocomplete="off" spellcheck="false" placeholder="hutch-pairing-v1|http://127.0.0.1:8787|...|...">${esc(state.pairPayload)}</textarea></label>` +
      `<div class="field-row"><label>Computer address<input id="pair-base" autocomplete="off" value="${esc(state.pairBase)}"></label>` +
      `<label>Device name<input id="pair-name" autocomplete="off" maxlength="64" value="${esc(state.pairName)}"></label></div>` +
      `<label>Channel token<input id="pair-token" type="password" autocomplete="off" value="${esc(state.pairToken)}" placeholder="from channel-token or --token"></label>` +
      `<p class="field-note">Loopback only. The token is stored in the platform secure storage and is never logged.</p>` +
      `${state.pairError ? `<p class="inline-error" role="alert">${esc(state.pairError)}</p>` : ""}` +
      `<button class="btn btn-primary" type="submit"${busy}>${label}</button>` +
      `</form></div>` +
      `<div class="pair-footnote">${icon("lock", 16)}<span>Your phone watches and approves. Jobs only ever run on your computer.</span></div>` +
      `</section>`;
  }

  function renderPaired(state) {
    const awake = state.daemon && state.daemon.state === "running";
    return `<section class="screen paired-screen"><div class="screen-body">` +
      `<h1 class="page-title">You're all set</h1>` +
      `<p class="lede">Your phone is paired. Try a practice approval to see how it feels.</p>` +
      `<div class="computer-card"><div class="computer-icon">${icon("monitor", 22)}</div>` +
      `<div class="computer-text"><strong>Your computer</strong>` +
      `<span>Paired ${esc(state.session.paired_at ? M.dateLabel(state.session.paired_at) : "just now")}</span></div>` +
      `<span class="status-pill tone-${awake ? "success" : "neutral"}">${statusDot(awake ? "success" : "neutral")}${awake ? "Awake" : "Paired"}</span>` +
      `</div>${AR.renderPracticeGate(state)}</div><div class="screen-footer">` +
      `<button class="btn btn-primary" type="button" data-action="go-shell">Go to Feed</button>` +
      `</div></section>`;
  }

  function renderFeed() {
    return `<section class="screen tab-screen">${U.topHeader("Feed")}` +
      `<div class="screen-body">${U.emptyState("compass", "Nothing in your Feed yet", "Feed is not part of this build yet. Your chats, runs and computer are in the other tabs.")}</div>` +
      `</section>`;
  }

  function renderChatThread(state) {
    const botId = state.chatBotId || "default";
    const botLabel = M.botName(state.bots, botId);
    const runs = M.runsForBot(state.runs, botId);
    if (!runs.length) {
      return U.emptyState("message", "No messages yet",
        "Say hello below. Your message lands in the transcript on your computer.");
    }
    const face = M.botFace(state.bots, botId);
    return runs.map((run) => {
      const detail = state.runDetails && state.runDetails[run.id];
      const status = M.runStatus(run.state);
      const content = detail ? M.contentFromEvents(M.detailEvents(detail), run) : "";
      const steps = detail ? M.buildSteps(M.detailEvents(detail), run.state) : [];
      const statusLine = status.key === "running"
        ? `Working${steps.length ? ` · step ${steps.filter((s) => s.status === "done").length + 1} of ${steps.length}` : ""}`
        : status.key === "needs_you" ? "Needs you · waiting for your approval" : status.label;
      const assistant = content
        ? `<p class="assistant-text">${esc(content)}</p>`
        : run.state === "waiting_approval"
          ? `<p class="assistant-text muted">Waiting for your approval before it continues.</p>` : "";
      const ring = status.key === "needs_you" ? "waiting" : status.key === "running" ? "working" : "";
      const card = `<div class="handoff-wrap"><button class="handoff-card tone-${status.tone}" type="button" data-action="open-run" data-run="${esc(run.id)}">` +
        `${avatar(face, 28, ring)}` +
        `<div class="handoff-text"><strong>${esc(M.runTitle(run))}</strong>` +
        `<span>${esc(botLabel)} · ${esc(statusLine)}</span></div>${icon("chevronR", 16)}</button>` +
        `${run.state === "waiting_approval" && run.pending_approval_id
          ? `<button class="review-btn" type="button" data-action="open-approval" data-approval="${esc(run.pending_approval_id)}">Review</button>` : ""}</div>`;
      return `<article class="chat-turn">` +
        `<div class="chat-user-row"><div class="user-bubble">${esc(run.prompt)}</div></div>` +
        `<div class="chat-assistant-header">${avatar(face, 22, "")}` +
        `<strong>${esc(botLabel)}</strong><span>${esc(M.clockTime(run.created_at))}</span></div>` +
        `${assistant}${card}</article>`;
    }).join("");
  }

  function renderChat(state) {
    const botLabel = M.botName(state.bots, state.chatBotId || "default");
    const disabled = state.sendBusy;
    const notice = state.sendError
      ? `<p class="composer-note" role="alert">${esc(state.sendError)}</p>`
      : state.sendNotice
        ? `<p class="composer-note" role="status">${esc(state.sendNotice)}</p>` : "";
    return `<section class="screen tab-screen chat-screen">${U.topHeader(botLabel)}` +
      `${U.offlineBanner(state)}` +
      `<div class="screen-body chat-scroll" id="chat-scroll">${renderChatThread(state)}</div>` +
      `${notice}` +
      `<form class="composer" data-action="send-message">` +
      `<input id="message-input" autocomplete="off" placeholder="Message ${esc(botLabel)}" maxlength="8000" value="${esc(state.messageDraft || "")}"${disabled ? " disabled" : ""}>` +
      `<button class="send-btn" type="submit" aria-label="Send message"${disabled ? " disabled" : ""}>${icon("arrowUp", 18)}</button>` +
      `</form></section>`;
  }

  function taskRow(run, bots) {
    const status = M.runStatus(run.state);
    const mark = status.key === "failed" ? icon("x", 12) : status.key === "finished"
      ? icon("check", 12) : "";
    const row = `<button class="list-row task-row" type="button" data-action="open-run" data-run="${esc(run.id)}">` +
      `<span class="task-mark mark-${status.key}">${mark}</span>` +
      `<div class="row-text"><strong>${esc(M.runTitle(run))}</strong>` +
      `<span>${esc(M.botName(bots, run.bot_id))} · ${esc(status.label)} · ${esc(M.clockTime(run.created_at))}</span></div>` +
      `${icon("chevronR", 16)}</button>`;
    if (status.key !== "needs_you" || !run.pending_approval_id) return row;
    return `<div class="task-row-wrap">${row}` +
      `<button class="review-btn" type="button" data-action="open-approval" data-approval="${esc(run.pending_approval_id)}">Review</button></div>`;
  }

  function renderActivity(state) {
    const groups = M.taskGroups(state.runs);
    const order = ["needs_you", "running", "failed", "finished"];
    const hasAny = order.some((key) => groups[key].items.length > 0);
    const body = hasAny
      ? order.filter((key) => groups[key].items.length > 0).map((key) => {
        const group = groups[key];
        const items = group.items.slice(0, key === "finished" ? 8 : 20);
        return `<section class="task-group"><h2 class="group-title">${esc(group.title)}` +
          `<span>${group.items.length}</span></h2>${items.map((run) => taskRow(run, state.bots)).join("")}</section>`;
      }).join("")
      : U.emptyState("activity", "No runs yet", "Runs started on your computer or phone show up here.");
    return `<section class="screen tab-screen">${U.topHeader("Activity")}` +
      `${U.offlineBanner(state)}` +
      `<div class="segmented" role="tablist"><button class="segment" type="button" disabled>Updates</button>` +
      `<button class="segment active" type="button" aria-current="true">Tasks</button></div>` +
      `<div class="screen-body">${body}</div></section>`;
  }

  function renderComputer(state) {
    const daemon = state.daemon || {};
    const awake = daemon.state === "running";
    const label = awake ? "Awake" : String(daemon.word || daemon.state || "Unreachable");
    const needCount = (state.runs || []).filter((run) => run.state === "waiting_approval").length;
    const engineLabel = daemon.word || daemon.state || (state.online === false ? "Unreachable" : "Checking");
    const tone = awake ? "success" : state.online === false ? "error" : "neutral";
    return `<section class="screen tab-screen">${U.topHeader("Computer")}` +
      `${U.offlineBanner(state)}<div class="screen-body">` +
      `<section class="computer-panel"><div class="computer-head">` +
      `<div class="computer-icon">${icon("monitor", 26)}</div>` +
      `<div class="computer-text"><strong>Your computer</strong>` +
      `<span>Paired ${esc(state.session.paired_at ? M.dateLabel(state.session.paired_at) : "to this phone")}</span></div>` +
      `<span class="status-pill tone-${tone}">${statusDot(tone)}${esc(label)}</span></div>` +
      `<div class="info-row"><span>Hutch</span><strong>${esc(engineLabel)}</strong></div>` +
      `<div class="info-row"><span>Connection</span><strong>Loopback dev transport</strong></div></section>` +
      `<section class="list-panel">` +
      `<button class="list-row" type="button" data-action="open-assistants">` +
      `<span class="row-icon">${icon("compass", 18)}</span>` +
      `<div class="row-text"><strong>Assistants</strong><span>Who is working and who needs you</span></div>` +
      `<span class="row-meta">${needCount ? `${needCount} need you` : `${state.bots.length}`}</span>${icon("chevronR", 16)}</button>` +
      `<button class="list-row" type="button" data-action="open-settings">` +
      `<span class="row-icon">${icon("lock", 18)}</span>` +
      `<div class="row-text"><strong>Settings</strong><span>This phone and its pairing</span></div>` +
      `<span class="row-meta">Paired</span>${icon("chevronR", 16)}</button>` +
      `</section></div></section>`;
  }

  function renderAssistants(state) {
    const rows = M.buildBotRows(state.bots, state.runs);
    const body = rows.length
      ? `<section class="list-panel">${rows.map((row) => {
        const button = `<button class="list-row bot-row" type="button" data-action="open-bot" data-bot="${esc(row.id)}">` +
          `${avatar(row.face, 36, row.state === "needs_you" ? "waiting" : row.state === "running" ? "working" : "")}` +
          `<div class="row-text"><strong>${esc(row.name)}</strong><span>${esc(M.truncate(row.description, 34))}</span></div>` +
          `<span class="row-meta tone-text-${row.tone}">${esc(row.stateLabel)}</span>${icon("chevronR", 16)}</button>`;
        const waiting = row.state === "needs_you"
          ? (state.runs || []).find((run) => run && run.bot_id === row.id &&
            run.state === "waiting_approval" && run.pending_approval_id)
          : null;
        if (!waiting) return button;
        return `<div class="bot-row-wrap">${button}` +
          `<button class="review-btn" type="button" data-action="open-approval" data-approval="${esc(waiting.pending_approval_id)}">Review</button></div>`;
      }).join("")}</section>` +
        `<p class="note-text">Tap an assistant to open its chat.</p>`
      : U.emptyState("compass", "No assistants yet", "Create an assistant on your computer; it appears here.");
    return `<section class="screen sub-screen">${U.subHeader("Assistants", "back-computer")}` +
      `${U.offlineBanner(state)}<div class="screen-body">${body}</div></section>`;
  }

  function renderSettings(state) {
    const pairedOn = state.session.paired_at ? M.dateLabel(state.session.paired_at) : "Not recorded";
    return `<section class="screen sub-screen">${U.subHeader("Settings", "back-computer")}` +
      `${U.offlineBanner(state)}<div class="screen-body">` +
      `<h2 class="section-label">THIS PHONE</h2><section class="list-panel">` +
      `<div class="list-row static"><div class="row-text"><strong>Paired with</strong><span>Your computer</span></div><span class="row-meta">Paired</span></div>` +
      `<div class="list-row static"><div class="row-text"><strong>Paired on</strong><span>${esc(pairedOn)}</span></div></div>` +
      `<button class="list-row" type="button" data-action="open-confirm-setup">` +
      `<span class="row-icon">${icon("fingerprint", 18)}</span>` +
      `<div class="row-text"><strong>Confirm approvals</strong><span>Face, fingerprint or phone PIN</span></div>` +
      `<span class="row-meta">${esc(AM.modeLabel(state.confirmMode))}</span>${icon("chevronR", 16)}</button>` +
      `</section>` +
      `${state.unpairError ? `<p class="inline-error" role="alert">${esc(state.unpairError)}</p>` : ""}` +
      `<button class="text-danger" type="button" data-action="unpair"${state.unpairBusy ? " disabled" : ""}>` +
      `${state.unpairBusy ? "Unpairing…" : "Unpair this phone"}</button>` +
      `<p class="note-text">Unpairing removes this phone from your computer. The notification approval path stops working until you pair again.</p>` +
      `</div></section>`;
  }

  function stepRow(step) {
    const mark = step.status === "done" ? icon("check", 12) : step.status === "failed" ? icon("x", 12)
      : step.status === "waiting" ? icon("pause", 12) : "";
    return `<div class="step-row step-${esc(step.status)}">` +
      `<span class="step-mark mark-${esc(step.status)}">${mark}</span>` +
      `<div class="step-text"><strong>${esc(step.label)}</strong><span>${esc(step.detail)}</span></div></div>`;
  }

  function jobStatusStrip(job, state) {
    const watch = job.watch;
    const run = watch.run || {};
    const steps = watch.steps || [];
    const done = steps.filter((step) => step.status === "done").length;
    const total = steps.length;
    const pct = total ? Math.round((done / total) * 100) : 0;
    const canStop = !watch.terminal;
    const stopLabel = watch.state === "cancelling" ? "Stopping…" : "Stop";
    return `<section class="run-strip"><div class="run-strip-top">` +
      `<span>${total ? `Step ${Math.min(done + 1, total)} of ${total}` : esc(watch.status.label)}</span>` +
      `<span>${esc(M.elapsedLabel(run))}</span><span>${esc(M.costLabel(run))}</span></div>` +
      `<svg class="progress-track" viewBox="0 0 100 4" preserveAspectRatio="none" aria-hidden="true">` +
      `<rect width="100" height="4" rx="2" class="progress-bg"/>` +
      `<rect width="${pct}" height="4" rx="2" class="progress-fill"/></svg>` +
      `<div class="run-strip-bottom"><span>${esc(M.modelLabel(run))}</span>` +
      `<button class="stop-btn" type="button" data-action="stop-run"${canStop ? "" : " disabled"}>` +
      `${icon("pause", 14)}${esc(stopLabel)}</button></div></section>`;
  }

  function renderJobOffline(state, job) {
    const offline = state.online === false || job.offline;
    const synced = state.lastSynced
      ? M.clockTime(new Date(state.lastSynced).toISOString()) : "not yet";
    return `<section class="screen sub-screen">${U.subHeader("Job", "back-job")}${U.offlineBanner(state)}` +
      `<div class="screen-body">${offline
        ? U.emptyState("wifiOff", "Your computer is unreachable",
          `Last synced ${synced}. Actions wait until it is back.`)
        : U.emptyState("activity", "Run unavailable", "This run could not be read from your computer.")}</div></section>`;
  }

  function renderJob(state) {
    const job = state.job;
    if (!job) return `<section class="screen sub-screen"></section>`;
    if (job.loading && !job.detail) {
      return `<section class="screen sub-screen">${U.subHeader("Job", "back-job")}` +
        `<div class="screen-body center-note">Loading run…</div></section>`;
    }
    if (!job.watch) return renderJobOffline(state, job);
    const watch = job.watch;
    const run = watch.run || {};
    const botId = run.bot_id || "default";
    const botLabel = M.botName(state.bots, botId);
    const face = M.botFace(state.bots, botId);
    const ringState = watch.status.key === "needs_you" ? "waiting"
      : watch.status.key === "running" ? "working" : watch.status.key === "failed" ? "blocked" : "";
    const openedFrom = job.returnTab === "activity" ? "Opened from Activity" : "Opened from your chat";
    const pendingId = watch.pendingApprovalId || run.pending_approval_id || "";
    const needsCard = watch.state === "waiting_approval"
      ? `<div class="needs-card" role="status"><div class="needs-head">${statusDot("warning")}<strong>Needs you</strong>` +
        `<span>waiting for your approval</span></div>` +
        `<p>This run is parked until you allow or deny it.</p>` +
        `${pendingId ? `<button class="btn btn-primary needs-action" type="button" data-action="open-approval" ` +
          `data-approval="${esc(pendingId)}">Review approval</button>` : ""}</div>`
      : "";
    const steps = (watch.steps || []).length
      ? `<div class="steps-panel">${watch.steps.map(stepRow).join("")}</div>` : "";
    const content = watch.content
      ? `<p class="assistant-text">${esc(watch.content)}</p>`
      : watch.terminal
        ? `<p class="assistant-text muted">${watch.state === "cancelled" ? "You stopped this run. Nothing after that point ran." : "This run ended without a written reply."}</p>` : "";
    return `<section class="screen job-screen">` +
      `<header class="topbar sub-header job-header">` +
      `<button class="icon-btn" type="button" data-action="back-job" aria-label="Back">${icon("chevron", 20)}</button>` +
      `<div class="job-heading"><strong>${esc(M.runTitle(run))}</strong>` +
      `<div class="job-sub">${avatar(face, 16, ringState)}<span>${esc(botLabel)}</span>` +
      `${statusDot(watch.status.tone)}<span>${esc(watch.status.header)}</span></div></div></header>` +
      `${U.offlineBanner(state)}<div class="screen-body job-scroll">` +
      `<p class="opened-line">${esc(openedFrom)} · ${esc(M.clockTime(run.created_at))}</p>` +
      `<div class="chat-user-row"><div class="user-bubble">${esc(watch.prompt || run.prompt)}</div></div>` +
      `<article class="chat-turn job-turn"><div class="chat-assistant-header">${avatar(face, 22, "")}` +
      `<strong>${esc(botLabel)}</strong><span>${esc(M.clockTime(run.started_at || run.created_at))}</span></div>` +
      `${needsCard}${content}${steps}${jobStatusStrip(job, state)}` +
      `${job.notice ? `<p class="composer-note" role="status">${esc(job.notice)}</p>` : ""}</article>` +
      `</div></section>`;
  }

  function tabBar(tab) {
    const items = [
      ["feed", "compass", "Feed"],
      ["chat", "message", "Chat"],
      ["activity", "activity", "Activity"],
      ["computer", "monitor", "Computer"],
    ];
    return `<nav class="tabbar" aria-label="Main">` + items.map(([key, iconName, label]) =>
      `<button class="tab${tab === key ? " active" : ""}" type="button" data-action="tab" data-tab="${key}"` +
      `${tab === key ? ' aria-current="page"' : ""}>${icon(iconName, 20)}<span>${label}</span></button>`).join("") + `</nav>`;
  }

  function renderShell(state) {
    if (state.subview === "job") return renderJob(state);
    if (state.subview === "assistants") return renderAssistants(state);
    if (state.subview === "settings") return renderSettings(state);
    let screen = renderFeed(state);
    if (state.tab === "chat") screen = renderChat(state);
    if (state.tab === "activity") screen = renderActivity(state);
    if (state.tab === "computer") screen = renderComputer(state);
    return screen + tabBar(state.tab);
  }

  function renderApp(state) {
    let screen;
    if (state.screen === "loading") screen = `<section class="screen center-note">Loading…</section>`;
    else if (state.screen === "welcome") screen = renderWelcome(state);
    else if (state.screen === "pair") screen = renderPair(state);
    else if (state.screen === "confirm") screen = AR.renderConfirmSetup(state);
    else if (state.screen === "paired") screen = renderPaired(state);
    else screen = renderShell(state);
    return screen + AR.renderOverlay(state);
  }

  root.HutchRender = { esc, icon, avatar, renderApp };
})(typeof window !== "undefined" ? window : globalThis);
