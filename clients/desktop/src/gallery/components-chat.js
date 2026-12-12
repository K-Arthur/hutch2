import { section, scoped } from "./util.js";

function messages() {
  return `<div class="chat-column">
    <hutch-bubble kind="user">Can Harbour Lane host our workshop on Friday 14 March? Draft a reply to Dana with our headcount, 18 people, and ask whether the projector is included.</hutch-bubble>
    <hutch-bubble kind="assistant" author="Mail" time="09:41" resident="capsule" state="idle">
      I read Dana’s last three emails, checked your calendar and looked at the venue page. The Tagus Room fits 18 and you’re free all day on the 14th. The page doesn’t say whether the projector is included, so the draft asks.
      <hutch-badge slot="status" state="needs-you">Waiting for your approval to send the reply</hutch-badge>
    </hutch-bubble>
    <hutch-bubble kind="steps" author="Mail" resident="capsule" state="idle" label="4 steps · 9.7s · $0.03 · Show steps">
      <ol><li>Read three emails from Dana.</li><li>Checked the calendar for 14 March.</li><li>Read the venue page.</li><li>Drafted the reply.</li></ol>
    </hutch-bubble>
    <hutch-bubble kind="draft" time="09:41">
      Hi Dana, we would like the Tagus Room on Friday 14 March for 18 people, 9:00 to 17:00. Could you confirm whether the projector is included? Best, Sam
      <hutch-button slot="actions" kind="secondary" size="sm">Edit draft</hutch-button>
      <hutch-button slot="actions" kind="primary" size="sm">Approve once</hutch-button>
    </hutch-bubble>
    <hutch-bubble kind="code" label="diff" time="09:42">
      <span slot="code" class="del">- projector: unknown</span>
      <span slot="code" class="add">+ projector: ask Dana</span>
    </hutch-bubble>
    <hutch-bubble kind="suggestion">
      The venue page has four new photos. I can add them to the draft as a link.
      <hutch-button slot="actions" kind="secondary" size="sm">Not now</hutch-button>
      <hutch-button slot="actions" kind="primary" size="sm">Add link</hutch-button>
    </hutch-bubble>
    <hutch-bubble kind="record" time="Tue 16:20">You allowed Mail to send “Venue options for March” to dana@harbourlane.co, once.</hutch-bubble>
    <hutch-bubble kind="failed" label="Run stopped after 2 steps">
      The calendar read timed out. Nothing was sent and no spend was recorded.
      <hutch-button slot="actions" kind="secondary" size="sm">Try again</hutch-button>
    </hutch-bubble>
    <hutch-bubble kind="between" label="Mail asked Hutch to check the calendar">
      Hutch: Friday 14 March is free all day.
    </hutch-bubble>
    <hutch-bubble kind="between" label="Mail and Hutch, open" open>
      Mail: Is Friday 14 March free?<br>Hutch: Yes, all day. The Tagus Room fits 18.
    </hutch-bubble>
  </div>`;
}

function approvalCards() {
  return `<div class="chat-column">
    <div class="demo">
      <span class="demo-label">Approval card · the Figma permission prompt</span>
      <hutch-approval-card approval-id="figma-example"></hutch-approval-card>
      <p class="live" data-decision-live>Decision will appear here.</p>
    </div>
    <div class="demo">
      <span class="demo-label">Approval card · with recommendation and cost</span>
      <hutch-approval-card approval-id="recommendation-example"
        recommendation="Allow once"
        reason="The draft matches your request and goes only to Dana."
        cost="$0.03 so far" expires="Expires in 12 min"></hutch-approval-card>
      <p class="live" data-decision-live>Decision will appear here.</p>
    </div>
    <div class="demo">
      <span class="demo-label">Approval card · unknown cost is never zero</span>
      <hutch-approval-card approval-id="unknown-cost-example"
        title="Research wants to fetch a page"
        what="Fetch harbourlane.co/rooms with the browser tool"
        target="harbourlane.co"
        preview="The page will be read in the isolated browser profile."
        cost="$0.00" cost-known="false" expires="Expires in 8 min"></hutch-approval-card>
      <p class="live" data-decision-live>Decision will appear here.</p>
    </div>
  </div>`;
}

function composer() {
  return `<div class="chat-column">
    <div class="demo">
      <span class="demo-label">Composer · Enter sends, Shift Enter adds a line</span>
      <hutch-composer assistant="Mail" model="GPT-5" mode="Hybrid" cap="$0.50 cap"></hutch-composer>
      <p class="live" data-send-live>Sent messages will appear here.</p>
    </div>
  </div>`;
}

export function renderChat(tokens, mode) {
  const body = `${messages()}${approvalCards()}${composer()}`;
  return section(
    "components-chat",
    "02 Desktop app · message kinds",
    "Chat surface",
    "Every message kind in the finished file, the permission prompt in collapsed and expanded form, and the composer. " +
      "The approval card carries its recommendation, cost and explicit screen-reader labels.",
    scoped(mode, body),
  );
}
