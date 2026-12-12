import { section, scoped } from "./util.js";

function updateCards() {
  const cards = [
    ["brief", "07:00", "Morning brief is ready", "3 priorities, 2 approvals waiting, one cap at 80%.", "Open the brief"],
    ["finished", "09:41", "Lisbon workshop venue", "Draft reply ready for your review.", "Open the draft"],
    ["failed", "09:30", "Calendar read failed", "The calendar service timed out; nothing was sent.", "See the run"],
    ["watcher", "10:12", "Harbour Lane replied", "Dana sent the projector confirmation.", "Open the thread"],
    ["spend", "Now", "Today’s spend", "Email sorting used 4% of the daily cap.", ""],
    ["housekeeping", "06:00", "Transcript archive", "Last month’s runs were archived locally.", ""],
  ];
  return `<div class="demo-grid cols-2">${cards
    .map(([kind, time, title, body, source]) => `<div class="demo">
      <hutch-update-card kind="${kind}" time="${time}" title="${title}" body="${body}" ${
        source ? `source="${source}"` : ""
      } ${kind === "spend" ? 'cost="$0.42 of $10.00"' : ""}>
        ${source ? '<hutch-button slot="actions" kind="secondary" size="sm">Open</hutch-button>' : ""}
      </hutch-update-card>
    </div>`)
    .join("")}</div>`;
}

function toolCards() {
  return `<div class="demo-grid cols-2">
    <div class="demo"><hutch-tool-card tool="shell" status="executed" command="rg -n &quot;approval&quot; daemon/src" args="{&quot;command&quot;: &quot;rg -n \\&quot;approval\\&quot; daemon/src&quot;}" output="daemon/src/store/join.rs:100: join_tool_calls" approval="Approval: approve_once"></hutch-tool-card></div>
    <div class="demo"><hutch-tool-card tool="http_request" status="waiting" command="POST https://example.test/send" args="{&quot;method&quot;: &quot;POST&quot;, &quot;url&quot;: &quot;https://example.test/send&quot;}" approval="Waiting on you. Decisions arrive with the approvals inbox."></hutch-tool-card></div>
  </div>`;
}

function feedCards() {
  const cards = [
    ["waiting", "09:41", "Venue needs your yes", "Mail drafted a reply to Dana; it is parked.", "Harbour Lane · email", "Because you asked about the workshop"],
    ["facts", "09:40", "Friday 14 March is free", "No conflicts on your calendar; the Tagus Room fits 18.", "Calendar · Harbour Lane", "Because it affects the workshop"],
    ["media", "09:39", "Tagus Room photos", "The venue page added four new photos.", "harbourlane.co", "Because you are comparing rooms"],
    ["carousel", "09:38", "Three venue options", "Tagus, Alfama and Beato rooms compared.", "Harbour Lane", "Because you asked for options"],
    ["working", "09:37", "Mail is checking the calendar", "Reading three messages and the venue page.", "", ""],
    ["done", "09:36", "Draft ready", "The reply is ready for approval.", "Mail", ""],
  ];
  return `<div class="demo-grid cols-2">${cards
    .map(([type, time, title, body, source, why]) => `<div class="demo">
      <hutch-feed-card type="${type}" time="${time}" title="${title}" body="${body}" ${
        source ? `source="${source}"` : ""
      } ${why ? `why="${why}"` : ""}></hutch-feed-card>
    </div>`)
    .join("")}</div>`;
}

export function renderCards(tokens, mode) {
  const body = `<div class="stack">
    <div class="section-head">
      <h3 class="section-title">Update cards</h3>
      <p class="section-note">Six kinds from the file. Presentational primitives; the data wiring belongs to S2.10 and S1.14.</p>
    </div>
    ${updateCards()}
    <div class="section-head">
      <h3 class="section-title">Feed cards</h3>
      <p class="section-note">Six types, including the why-this control. No outside content is baked in; the Feed rules live in S2.10.</p>
    </div>
    ${feedCards()}
    <div class="section-head">
      <h3 class="section-title">Run tool cards</h3>
      <p class="section-note">The live run view renders one card per store tool call: the merged arguments, the receipt, and the approval state. Deciding stays with S2.4.</p>
    </div>
    ${toolCards()}
  </div>`;
  return section(
    "components-cards",
    "02 Desktop app · update and feed cards",
    "Cards",
    "The update and feed card families are rendered here so later slices compose them instead of inventing new cards.",
    scoped(mode, body),
  );
}
