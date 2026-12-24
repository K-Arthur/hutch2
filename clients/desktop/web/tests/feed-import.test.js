import test from "node:test";
import assert from "node:assert/strict";
import { renderFeed } from "../src/shell/views/feed.js";
import { renderFeedEditor } from "../src/shell/views/feed-editor.js";

const feed = (over = {}) => ({
  first_run: false,
  instructions: "Rust jobs",
  interests: ["Rust jobs"],
  looked_at: "09:00",
  next_look: "Tomorrow 09:00",
  cost_today: "$0.00",
  cards: [],
  muted_sources: [],
  ...over,
});

const REASON = "Your earlier instructions on this computer were not imported: instructions are too long";

test("a refused old file is reported on the Feed with a way to the editor", () => {
  const html = renderFeed(feed({ instructions_import_error: REASON }));
  assert.match(html, /role="alert"[^>]*>[^<]*not imported[^<]*too long/);
  assert.match(html, /href="#\/feed\/instructions"[^>]*>Edit instructions/);
  assert.match(html, /aria-label="Edit instructions"/, "the instruction bar and its pencil stay");
});

test("the editor opens with the refused text as an unsaved draft and says why", () => {
  const html = renderFeedEditor({ content: "", exists: false, versions: [], import_error: REASON, draft: "Design jobs near me\n" });
  assert.match(html, /role="alert"[^>]*>[^<]*not imported[^<]*too long/);
  assert.match(html, /unsaved draft/i);
  assert.match(html, /<textarea[^>]*>Design jobs near me\n<\/textarea>/);
});

test("the editor diff compares the draft with what is saved, not with itself", () => {
  const html = renderFeedEditor({ content: "", exists: false, versions: [], import_error: REASON, draft: "Design jobs near me\n" });
  assert.doesNotMatch(html, /data-feed-diff[^>]*>No changes yet/);
});

test("an unreadable old file is reported in the editor without inventing a draft", () => {
  const html = renderFeedEditor({ content: "", exists: false, versions: [], import_error: "Your earlier instructions on this computer could not be imported: cannot read the file", draft: null });
  assert.match(html, /could not be imported/);
  assert.doesNotMatch(html, /unsaved draft/i);
  assert.match(html, /<textarea[^>]*><\/textarea>/);
});

test("a normal editor has no import notice", () => {
  const html = renderFeedEditor({ content: "Rust jobs", exists: true, versions: [], import_error: null, draft: null });
  assert.doesNotMatch(html, /not imported|could not be imported/);
});

test("an empty feed does not claim Hutch acted on the instructions", () => {
  const quiet = renderFeed(feed());
  assert.match(quiet, /The feed is quiet/);
  assert.doesNotMatch(quiet, /for your instructions/);
  const never = renderFeed(feed({ looked_at: "Not run yet" }));
  assert.doesNotMatch(never, /looks at your instructions/);
  assert.match(never, /No look has run yet/);
});
