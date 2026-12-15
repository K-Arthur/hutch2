const DELAY = 50;

function wait(ms) {
  return new Promise((resolve) => window.setTimeout(resolve, ms));
}

async function waitFor(check, timeout = 15000) {
  const start = Date.now();
  while (Date.now() - start < timeout) {
    const value = check();
    if (value) return value;
    await wait(DELAY);
  }
  throw new Error("Timed out waiting for the channel surface.");
}

function assert(condition, message) {
  if (!condition) throw new Error(message);
}

async function goto(hash) {
  window.location.hash = hash;
  await wait(120);
}

export async function channelsTest(api, ctx, steps) {
  const data = await api.selftestData();
  await ctx.refreshAll();
  await waitFor(() => document.querySelector('.chat-view[data-chat-id="main"]'));
  const expected = [
    ["telegram", data.telegram_chat, "Telegram"],
    ["email", data.email_chat, "Email"],
  ].filter(([, id]) => Boolean(id));
  assert(expected.length === 2, "both channel job chat ids were not provided");
  const cards = {};
  for (const [kind, id, label] of expected) {
    const card = await waitFor(() => document.querySelector(`[data-job-link][data-chat-id="${id}"]`));
    const text = card.textContent.replace(/\s+/g, " ").trim();
    assert(
      text.toLowerCase().includes(label.toLowerCase()),
      `${kind} linking card does not name ${label}: ${text}`,
    );
    const origin = card.querySelector("[data-origin-channel]");
    assert(origin?.dataset.originChannel === kind, `${kind} card origin is ${origin?.dataset.originChannel}`);
    const same = [...document.querySelectorAll(`[data-job-link][data-chat-id="${id}"]`)];
    assert(same.length === 1, `exactly one ${kind} job linking card is present`);
    const row = await waitFor(() => document.querySelector(`a.chat-row[data-chat-id="${id}"]`), 12000);
    assert(row, `${kind} job chat is not in the chat list`);
    cards[kind] = { id, text };
    steps.push(`main chat linking card names ${label} for ${id}`);
  }
  const link = await waitFor(
    () => document.querySelector(`[data-job-link][data-chat-id="${data.telegram_chat}"] a.row-action`),
    8000,
  );
  link.click();
  await waitFor(() => document.querySelector(`.chat-view[data-chat-id="${data.telegram_chat}"]`), 12000);
  steps.push("linking card opened the Telegram job chat");
  await goto("#/chat/main");
  await waitFor(() => document.querySelector('.chat-view[data-chat-id="main"]'));

  let approval = null;
  if (data.approval_id) {
    await goto("#/approvals");
    const card = await waitFor(() => {
      const node = document.querySelector(`[data-approval-card="${data.approval_id}"]`);
      return node?.dataset.approvalState === "pending" ? node : null;
    });
    const host = card.querySelector("hutch-approval-card");
    assert(card.dataset.approvalState === "pending", "approval is not pending on the desktop surface");
    assert(
      host?.shadowRoot?.querySelector('[data-decision="approve_once"]'),
      "pending approval has no decision control on the desktop surface",
    );
    steps.push(`desktop approval surface shows ${data.approval_id} still pending`);
    approval = {
      id: data.approval_id,
      state: card.dataset.approvalState,
      text: card.textContent.replace(/\s+/g, " ").trim().slice(0, 240),
    };
  }
  return {
    telegram_chat: data.telegram_chat,
    email_chat: data.email_chat,
    cards,
    approval,
  };
}
