import test from "node:test";
import assert from "node:assert/strict";
import { gutterText, lineDiffSummary, versionDate } from "../src/shell/feed-editor-model.js";
import { renderFeedEditor } from "../src/shell/views/feed-editor.js";
import { renderFeedFirstRun, FEED_STARTERS } from "../src/shell/views/feed-first-run.js";

test("the gutter numbers every line of the text, including blank ones", () => {
  assert.equal(gutterText("a\n\nb"), "1\n2\n3");
  assert.equal(gutterText(""), "1");
  assert.equal(gutterText("one"), "1");
  assert.equal(gutterText("a\nb\n"), "1\n2\n3");
});

test("the diff summary counts added and removed lines against the saved text", () => {
  assert.equal(lineDiffSummary("- a\n- b\n", "- a\n- b\n").text, "No changes yet");
  assert.deepEqual(
    (({ added, removed }) => ({ added, removed }))(lineDiffSummary("- a\n", "- a\n- b\n")),
    { added: 1, removed: 0 },
  );
  assert.equal(lineDiffSummary("- a\n", "- a\n- b\n").text, "1 line added");
  assert.equal(lineDiffSummary("- a\n- b\n", "- a\n").text, "1 line removed");
  assert.equal(lineDiffSummary("- a\n- b\n", "- a\n- c\n- d\n").text, "2 lines added · 1 line removed");
});

test("blank lines and trailing whitespace never count as edits", () => {
  assert.equal(lineDiffSummary("- a\n- b", "- a  \n\n- b\n\n").text, "No changes yet");
});

test("repeated lines are counted, not collapsed", () => {
  assert.equal(lineDiffSummary("- a\n", "- a\n- a\n- a\n").text, "2 lines added");
});

test("version dates read as a short month and day", () => {
  const seconds = Date.UTC(2026, 11, 8, 12, 0, 0) / 1000;
  assert.equal(versionDate(seconds), "Dec 8");
  assert.equal(versionDate(null), "");
  assert.equal(versionDate("not a date"), "");
});

test("the editor shows line numbers, a diff footer and dated versions, with no duplicate Save", () => {
  const html = renderFeedEditor({
    content: "## Find\n- jobs\n",
    versions: [{ id: "v-1", label: "You set the pay floor", saved_at: Date.UTC(2026, 11, 3, 12) / 1000 }],
  });
  assert.match(html, /data-feed-gutter/);
  assert.match(html, /<textarea[^>]*data-feed-editor-text[^>]*wrap="off"/);
  assert.match(html, /data-feed-diff/);
  assert.match(html, /You set the pay floor/);
  assert.match(html, /Dec 3/);
  assert.match(html, /data-restore-version="v-1"/);
  assert.doesNotMatch(html, /data-action="save-feed-instructions"/);
});

test("editor content is escaped, including a closing textarea tag", () => {
  const html = renderFeedEditor({ content: "</textarea><script>x()</script>", versions: [] });
  assert.doesNotMatch(html, /<script>/);
  assert.match(html, /&lt;\/textarea&gt;/);
});

test("first run offers the starter chips and a real way to open the editor", () => {
  const html = renderFeedFirstRun();
  assert.match(html, /Tell Hutch what to look for/);
  for (const starter of FEED_STARTERS) assert.match(html, new RegExp(`data-feed-starter="${starter}"`));
  assert.match(html, /data-feed-first-text/);
  assert.match(html, /data-action="feed-first-write"/);
  assert.doesNotMatch(html, /twice a day/i);
});

import { renderFeed } from "../src/shell/views/feed.js";

test("the feed never says it looked at 'Not run yet'", () => {
  const quiet = renderFeed({ instructions: "Jobs", interests: ["Jobs"], looked_at: "Not run yet", next_look: "07:30", cards: [] });
  assert.doesNotMatch(quiet, /Looked at Not run yet/i);
  assert.match(quiet, /Not looked yet/);
  const looked = renderFeed({ instructions: "Jobs", interests: ["Jobs"], looked_at: "07:00", next_look: "18:00", cards: [] });
  assert.match(looked, /Looked at 07:00/);
});

test("cards are grouped into Needs you and New for you with counts", () => {
  const feed = {
    instructions: "Jobs",
    interests: ["Jobs"],
    looked_at: "07:00",
    cards: [
      { id: "a", type: "waiting", kind: "NEEDS YOU", title: "Sign in", body: "b", source: "s" },
      { id: "b", type: "facts", kind: "JOBS", title: "Designer", body: "b", source: "s" },
      { id: "c", type: "facts", kind: "JOBS", title: "Engineer", body: "b", source: "s" },
    ],
  };
  const html = renderFeed(feed);
  assert.match(html, /NEEDS YOU · 1/);
  assert.match(html, /NEW FOR YOU · 2/);
  const onlyNew = renderFeed({ ...feed, cards: feed.cards.slice(1) });
  assert.doesNotMatch(onlyNew, /NEEDS YOU ·/);
});

const NOT_CONNECTED = "Hutch's background service isn't running. Choose Retry to start it.";

test("an instructions error is shown plainly, not as a first run, an empty list or a quiet feed", () => {
  const html = renderFeed({
    first_run: false,
    instructions_error: NOT_CONNECTED,
    instructions: "Tell Hutch what to watch for and summarise",
    interests: [],
    cards: [],
  });
  assert.match(html, /role="alert"[^>]*>[^<]*isn(&#39;|')t running/);
  assert.match(html, /Can.t load your instructions/);
  assert.doesNotMatch(html, /No feed instructions yet/);
  assert.doesNotMatch(html, /The feed is quiet/);
  assert.doesNotMatch(html, /Tell Hutch what to watch for/);
  assert.doesNotMatch(html, /data-feed-first-run/);
});

test("an instructions error does not hide the cards that did load", () => {
  const html = renderFeed({
    first_run: false,
    instructions_error: NOT_CONNECTED,
    interests: [],
    cards: [{ id: "run-1", type: "update", title: "Finished: tidy notes", body: "Done", source: "Hutch" }],
  });
  assert.match(html, /Finished: tidy notes/);
  assert.match(html, /role="alert"/);
});

test("without an error the feed shows no alert", () => {
  const html = renderFeed({ instructions: "Jobs", interests: ["Jobs"], looked_at: "07:00", next_look: "18:00", cards: [] });
  assert.doesNotMatch(html, /role="alert"/);
});

test("the editor note says the engine stores the text and that nothing reads it yet", () => {
  const html = renderFeedEditor({ content: "x", exists: true, versions: [] });
  const note = html.match(/<p class="feed-editor-note">([^<]*)<\/p>/)?.[1] ?? "";
  assert.match(note, /Hutch.s engine/i);
  assert.match(note, /nothing reads it on a schedule yet/i);
  assert.doesNotMatch(note, /on this computer/i);
});

test("a feed that has never looked does not claim it found nothing", () => {
  const html = renderFeed({ instructions: "Jobs", interests: ["Jobs"], looked_at: "Not run yet", next_look: "07:30", cards: [] });
  assert.doesNotMatch(html, /Nothing new was found/);
  assert.doesNotMatch(html, /The feed is quiet/);
  assert.match(html, /No look has run yet/);
});

test("after a look with no cards the feed says nothing new was found", () => {
  const html = renderFeed({ instructions: "Jobs", interests: ["Jobs"], looked_at: "07:00", next_look: "18:00", cards: [] });
  assert.match(html, /The feed is quiet/);
  assert.match(html, /Nothing new came from the last look/);
});
