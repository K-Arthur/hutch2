/* Approval sheet, practice gate and confirmation setup renderers. */
(function (root) {
  "use strict";

  const M = root.HutchModels;
  const AM = root.HutchApprovalModels;
  const U = root.HutchUI;
  const esc = U.esc;
  const icon = U.icon;
  const avatar = U.avatar;
  const statusDot = U.statusDot;

  function runFor(state, approval) {
    const runId = approval && approval.run_id;
    return (state.runs || []).find((run) => run && run.id === runId) || null;
  }

  function botForApproval(state, approval) {
    if (!approval || AM.isPractice(approval)) return { name: "Hutch", face: "capsule" };
    const run = runFor(state, approval);
    const botId = (run && run.bot_id) || "default";
    return { name: M.botName(state.bots, botId), face: M.botFace(state.bots, botId) };
  }

  function computerPreview(approval) {
    const computer = approval.computer || {};
    const target = computer.target || {};
    const shot = computer.screenshot?.data_uri;
    const preview = shot
      ? `<div class="approval-computer-preview"><img src="${esc(shot)}" alt="${esc(AM.computerAlt(approval))}"></div>`
      : `<div class="approval-computer-preview none"><span>${approval.private ? "Private run · no image kept" : "No picture was kept for this step."}</span></div>`;
    const element = target.role && target.name ? `${target.role} “${target.name}”`
      : target.role || (target.name ? `“${target.name}”` : "");
    const line = [element, target.url || approval.target?.value || ""].filter(Boolean).join(" · ");
    return `<div class="approval-computer-preview-wrap">${preview}` +
      `<div class="approval-computer-copy"><strong data-computer-sentence>${esc(computer.sentence || approval.summary || "A browser step is waiting")}</strong>` +
      `${line ? `<span data-computer-target>${esc(line)}</span>` : ""}</div></div>`;
  }

  function renderDetail(approval) {
    if (AM.isPractice(approval)) {
      return `<div class="approval-card"><div class="approval-letter"><p>${esc(approval.summary || "Practice approval")}</p></div></div>`;
    }
    if (AM.isComputer(approval)) {
      return `<div class="approval-card" data-approval-computer>${computerPreview(approval)}</div>`;
    }
    const target = approval.target || {};
    const rows = [];
    if (target.value) {
      const label = target.kind === "recipient" ? "To" : AM.humanize(target.kind) || "Target";
      rows.push(`<div class="approval-data-row"><span>${esc(label)}</span><strong>${esc(target.value)}</strong></div>`);
    }
    if (approval.command) {
      rows.push(`<div class="approval-data-row stack"><span>Command</span><code>${esc(approval.command)}</code></div>`);
    }
    const summary = approval.summary
      ? `<div class="approval-letter"><p>${esc(approval.summary)}</p>` +
        `${approval.summary_truncated ? `<span class="approval-truncated">The source shortened this text.</span>` : ""}</div>`
      : "";
    if (!rows.length && !summary) return "";
    return `<div class="approval-card">${rows.join("")}${summary}</div>`;
  }

  function renderFacts(approval) {
    const facts = [
      ["monitor", AM.originText(approval)],
      ["undo", AM.consequence(approval)],
      ["coins", AM.costText(approval.cost_so_far)],
    ];
    return `<div class="approval-facts">${facts.map(([name, text]) =>
      `<div class="approval-fact">${icon(name, 16)}<span>${esc(text)}</span></div>`).join("")}</div>`;
  }

  function renderNotes(approval) {
    const notes = AM.policyNotes(approval);
    if (!notes.length) return "";
    return notes.map((note) =>
      `<div class="approval-note ${note.tone === "warning" ? "warning" : ""}">${esc(note.text)}</div>`).join("");
  }

  function optionButton(option, disabled) {
    return `<button class="approval-opt secondary" type="button" data-action="approval-option" ` +
      `data-decision="${esc(option.decision)}"${disabled ? " disabled" : ""}>${esc(option.label)}</button>`;
  }

  function renderOptions(approval, disabled) {
    const layout = AM.optionLayout(approval);
    if (!layout.primary && !layout.pair.length) {
      return `<p class="approval-notice" role="alert">No options were offered for this approval.</p>`;
    }
    const primary = layout.primary
      ? `<button class="approval-opt primary" type="button" data-action="approval-option" ` +
        `data-decision="${esc(layout.primary.decision)}"${disabled ? " disabled" : ""}>` +
        `${esc(layout.primary.label)}</button>` : "";
    const pair = layout.pair.length
      ? `<div class="approval-options${layout.pair.length === 2 ? " pair-two" : ""}` +
        `${layout.primary ? "" : " first"}">` +
        `${layout.pair.map((option) => optionButton(option, disabled)).join("")}</div>` : "";
    return primary + pair;
  }

  function renderSheet(state, approval) {
    const bot = botForApproval(state, approval);
    const run = runFor(state, approval);
    const title = AM.approvalTitle(approval, bot.name);
    const subtitle = AM.approvalSubtitle(approval, run);
    const busy = Boolean(approval.busy);
    const notice = approval.notice
      ? `<p class="approval-notice" role="alert">${esc(approval.notice)}</p>` : "";
    const waiting = approval.busy && !notice
      ? `<p class="approval-waiting" role="status">Waiting for confirmation on this phone…</p>` : "";
    const linkLabel = AM.isPractice(approval) || !run ? "Close" : "Open the job chat";
    return `<div class="approval-scrim"></div>` +
      `<section class="approval-sheet" role="dialog" aria-modal="true" aria-labelledby="approval-title">` +
      `<div class="sheet-handle"></div>` +
      `<header class="approval-head">` +
      `<span class="approval-avatar">${avatar(bot.face, 44, "")}</span>` +
      `<div class="approval-heading"><h2 id="approval-title">${esc(title)}</h2>` +
      `<p>${esc(subtitle)}</p></div></header>` +
      `<div class="approval-body">${renderDetail(approval)}${renderFacts(approval)}` +
      `${renderNotes(approval)}${notice}${waiting}</div>` +
      `<div class="approval-actions">${renderOptions(approval, busy)}` +
      `${phoneComputerNote(approval)}` +
      `<button class="approval-link" type="button" data-action="${run && !AM.isPractice(approval) ? "approval-open-job" : "close-approval"}">` +
      `${esc(linkLabel)}</button></div></section>`;
  }

  function phoneComputerNote(approval) {
    const offered = Array.isArray(approval.options)
      && approval.options.some((option) => (option && option.decision === "allow_run"));
    if (!AM.isComputer(approval) || !offered) return "";
    return `<p class="approval-computer-note" data-computer-note>Allow on this site for this run is on the computer only.</p>`;
  }

  function renderReceipt(state, approval) {
    const result = approval.result || approval.data || {};
    const data = Object.assign({}, approval.data || {}, result);
    const bot = botForApproval(state, data);
    const title = AM.receiptTitle(result);
    const denied = result.state === "denied" || result.decision === "deny";
    const decision = AM.decisionLabel(result.decision);
    const origin = AM.receiptOrigin(result);
    const when = result.decided_at ? M.clockTime(result.decided_at) : "";
    const rows = [
      ["Decision", decision],
      origin ? ["Where", origin] : null,
      when ? ["When", when] : null,
    ].filter(Boolean).map(([label, value]) =>
      `<div class="info-row"><span>${esc(label)}</span><strong>${esc(value)}</strong></div>`).join("");
    const practiceTag = AM.isPractice(data)
      ? `<span class="approval-practice-tag">Practice</span>` : "";
    return `<div class="approval-scrim"></div>` +
      `<section class="approval-sheet approval-receipt" role="dialog" aria-modal="true" aria-labelledby="receipt-title">` +
      `<div class="sheet-handle"></div>` +
      `<div class="receipt-icon ${denied ? "denied" : "allowed"}">${icon(denied ? "x" : "check", 26)}</div>` +
      `<h2 id="receipt-title" class="receipt-title">${esc(title)}${practiceTag}</h2>` +
      `<p class="receipt-context">${esc(AM.approvalTitle(data, bot.name))}</p>` +
      `<div class="receipt-card">${rows}</div>` +
      `<p class="receipt-note">${esc(AM.receiptNote(data, result))}</p>` +
      `<button class="btn btn-primary" type="button" data-action="close-approval">Done</button>` +
      `</section>`;
  }

  function renderRefusal(approval) {
    const refusal = approval.refusal || AM.refusalForState(approval.data || {});
    const retry = approval.retryable
      ? `<button class="btn btn-secondary" type="button" data-action="approval-retry">Try again</button>` : "";
    return `<div class="approval-scrim"></div>` +
      `<section class="approval-sheet approval-refusal" role="dialog" aria-modal="true" ` +
      `aria-labelledby="refusal-title" data-code="${esc(refusal.code || "")}">` +
      `<div class="sheet-handle"></div>` +
      `<div class="receipt-icon denied">${icon("x", 26)}</div>` +
      `<h2 id="refusal-title" class="receipt-title">${esc(refusal.title)}</h2>` +
      `<p class="receipt-note">${esc(refusal.message)}</p>` +
      `<div class="refusal-actions">${retry}` +
      `<button class="btn btn-primary" type="button" data-action="close-approval">Close</button></div>` +
      `</section>`;
  }

  function renderOverlay(state) {
    const approval = state.approval;
    if (!approval) return "";
    if (approval.phase === "refusal") return renderRefusal(approval);
    if (approval.phase === "receipt") return renderReceipt(state, approval);
    if (!approval.data) {
      return `<div class="approval-scrim"></div><section class="approval-sheet approval-loading" role="status">` +
        `<div class="sheet-handle"></div><p class="center-note">Loading approval…</p></section>`;
    }
    return renderSheet(state, { ...approval.data, busy: approval.busy, notice: approval.notice });
  }

  function practiceOption(approval, decision) {
    const options = Array.isArray(approval.options) ? approval.options : [];
    const offered = options.find((option) => option && option.decision === decision);
    if (!offered) return "";
    const tone = decision === "deny" ? "deny" : "allow";
    return `<button class="practice-btn ${tone}" type="button" data-action="practice-approval" ` +
      `data-decision="${esc(decision)}"${approval.disabled ? " disabled" : ""}>${esc(offered.label)}</button>`;
  }

  function renderPracticeGate(state) {
    const approval = state.practiceApproval;
    const loading = state.practiceLoading;
    if (!approval) {
      if (state.practiceError) {
        return `<div class="practice-gate practice-unavailable" role="status">` +
          `<div class="practice-head"><span class="practice-tag">${statusDot("warning")}Practice</span>` +
          `<span>nothing will happen</span></div>` +
          `<p class="practice-note">${esc(state.practiceError)}</p>` +
          `<button class="btn btn-secondary practice-retry" type="button" data-action="retry-practice">` +
          `Try again</button></div>`;
      }
      return `<div class="practice-gate practice-loading" role="status">` +
        `<div class="practice-head"><span class="practice-tag">${statusDot("warning")}Practice</span>` +
        `<span>nothing will happen</span></div>` +
        `<p class="practice-note">${loading ? "Preparing a practice approval…" : "Practice is unavailable right now."}</p>` +
        `</div>`;
    }
    const disabled = state.approval || loading;
    const title = AM.approvalTitle(approval, "Hutch");
    const summary = approval.summary ? String(approval.summary) : "";
    const withDisabled = Object.assign({}, approval, { disabled: Boolean(disabled) });
    return `<div class="practice-gate">` +
      `<div class="practice-head"><span class="practice-tag">${statusDot("warning")}Practice</span>` +
      `<span>nothing will happen</span></div>` +
      `<div class="practice-row"><span class="practice-avatar">${avatar("capsule", 32, "")}</span>` +
      `<div class="practice-text"><strong>${esc(title)}</strong>` +
      `${summary ? `<span>${esc(summary)}</span>` : ""}</div></div>` +
      `<div class="practice-actions">${practiceOption(withDisabled, "approve_once")}${practiceOption(withDisabled, "deny")}</div>` +
      `</div>`;
  }

  function renderConfirmSetup(state) {
    const mode = state.confirmMode === "sending_payments" ? "sending_payments" : "every";
    const option = (key, title, detail) => {
      const selected = mode === key;
      return `<button class="confirm-option${selected ? " selected" : ""}" type="button" ` +
        `data-action="confirm-mode" data-mode="${key}" role="radio" aria-checked="${selected ? "true" : "false"}">` +
        `<span class="confirm-radio" aria-hidden="true">${selected ? '<span class="confirm-radio-dot"></span>' : ""}</span>` +
        `<span class="confirm-copy"><strong>${esc(title)}</strong><span>${esc(detail)}</span></span></button>`;
    };
    return `<section class="screen confirm-screen">` +
      `<header class="topbar sub-header confirm-header"><div class="sub-title"></div>` +
      `<button class="icon-btn" type="button" data-action="confirm-later" aria-label="Close">${icon("x", 20)}</button></header>` +
      `<div class="screen-body confirm-body">` +
      `<div class="confirm-hero">${icon("fingerprint", 36)}</div>` +
      `<h1 class="display-title confirm-title">Confirm approvals with your face</h1>` +
      `<p class="lede confirm-lede">When you allow a step from your phone, Hutch asks for your face, fingerprint or phone PIN first. A phone left unlocked can't approve anything.</p>` +
      `<div class="confirm-options" role="radiogroup" aria-label="Confirm approvals">` +
      option("every", "Every approval", "Recommended. One look, then it goes ahead.") +
      option("sending_payments", "Only sending and payments", "Other steps are allowed with one tap.") +
      `</div>` +
      `<p class="confirm-rule">Payments always ask, whatever you pick.</p>` +
      `</div>` +
      `<div class="confirm-footer">` +
      `<div class="confirm-progress" aria-hidden="true"><span></span><span></span><span class="active"></span></div>` +
      `<button class="btn btn-primary" type="button" data-action="confirm-save">Turn on</button>` +
      `<button class="btn btn-secondary" type="button" data-action="confirm-later">Change later in Settings</button>` +
      `</div></section>`;
  }

  root.HutchApprovalRender = {
    renderOverlay,
    renderPracticeGate,
    renderConfirmSetup,
    renderSheet,
    renderReceipt,
    renderRefusal,
  };
})(typeof window !== "undefined" ? window : globalThis);
