import test from "node:test";
import assert from "node:assert/strict";
import {
  readyMadeListHtml,
  reviewDialogHtml,
  reviewQueue,
  addAndReview,
  focusAllow,
  runReviews,
} from "../src/shell/views/ready-made.js";

const studio = {
  id: "studio",
  name: "Studio",
  face: "triangle",
  summary: "Cuts, captions and checks your videos",
  added: false,
  skills: [{ id: "creator-edit-video", title: "Edit a video", installed: false }],
};
const planner = { ...studio, id: "planner", name: "Planner", face: "pebble", summary: "Plans what to post", added: true };

test("the list names each assistant, says what it does and offers Add with a full accessible name", () => {
  const html = readyMadeListHtml([studio, planner]);
  assert.match(html, /Or start from a ready-made one/);
  assert.match(html, /<ul[^>]*role="list"/);
  assert.match(html, /Cuts, captions and checks your videos/);
  assert.match(html, /data-ready-made-add="studio"[^>]*aria-label="Add Studio"/);
  assert.match(html, /<hutch-avatar[^>]*resident="triangle"/);
  assert.ok(!html.includes("hutch-colony"), "hutch-colony is never registered, so it draws nothing");
});

test("an assistant that is already added shows Added and no Add button", () => {
  const html = readyMadeListHtml([planner]);
  assert.match(html, /Added/);
  assert.ok(!html.includes('data-ready-made-add="planner"'));
});

test("a list that could not be read says so instead of showing none", () => {
  const html = readyMadeListHtml(null, "engine not connected");
  assert.match(html, /role="alert"[^>]*>[^<]*Can't load the ready-made list[^<]*engine not connected/);
  assert.ok(!html.includes("data-ready-made-add"));
});

test("names and summaries are escaped", () => {
  const html = readyMadeListHtml([{ ...studio, name: "<b>x</b>", summary: "a & b" }]);
  assert.ok(!html.includes("<b>x</b>"));
  assert.match(html, /a &amp; b/);
});

const skill = {
  id: "creator-edit-video",
  name: "creator-edit-video",
  digest: "3f9c0d7e21ab4c58aaaaaaaa",
  instructions: "1. Look at the clip.\n2. <script>alert(1)</script>",
  declared_tools: ["media_probe", "cut_and_render"],
  path: "skills/creator-edit-video/SKILL.md",
};

test("the review dialog is a labelled modal that shows the instructions, the digest and both choices", () => {
  const html = reviewDialogHtml({ assistant: "Studio", title: "Edit a video", skill, index: 0, total: 3 });
  assert.match(html, /role="dialog"[^>]*aria-modal="true"[^>]*aria-labelledby="ready-made-review-title"/);
  assert.match(html, /id="ready-made-review-title"[^>]*>Studio · Edit a video · skill 1 of 3</);
  assert.match(html, /First-use review required/);
  assert.match(html, /Digest: 3f9c0d7e21ab4c58/);
  assert.match(html, /media_probe, cut_and_render/);
  assert.match(html, /data-review-skip[^>]*>Not now</);
  assert.match(html, /data-review-allow="creator-edit-video"[^>]*data-skill-digest="3f9c0d7e21ab4c58aaaaaaaa"[^>]*>Allow this skill</);
  assert.ok(!html.includes("<script>"), "instructions are shown as text, never run");
});

test("only skills that still need a review are queued, in the order the daemon returned them", () => {
  const added = {
    bot_id: "studio",
    skills: [
      { id: "a", title: "A", digest: "d1", needs_review: true },
      { id: "b", title: "B", digest: "d2", needs_review: false },
      { id: "c", title: "C", digest: "d3", needs_review: true },
    ],
  };
  assert.deepEqual(reviewQueue(added).map((s) => s.id), ["a", "c"]);
});

test("adding reads each skill to review but allows none of them by itself", async () => {
  const calls = [];
  const api = {
    readyMadeAdd: async (id) => {
      calls.push(["add", id]);
      return { bot_id: "studio", name: "Studio", skills: [{ id: "creator-edit-video", title: "Edit a video", digest: "d1", needs_review: true }] };
    },
    skillGet: async (id) => {
      calls.push(["get", id]);
      return { ...skill, id };
    },
    skillPassGate: async (id, digest) => {
      calls.push(["gate", id, digest]);
      return {};
    },
  };
  const result = await addAndReview(api, "studio");
  assert.deepEqual(calls, [["add", "studio"], ["get", "creator-edit-video"]]);
  assert.equal(result.botId, "studio");
  assert.equal(result.name, "Studio");
  assert.equal(result.reviews.length, 1);
  assert.equal(result.reviews[0].skill.digest, skill.digest);
});

test("a skill that could not be read stops the flow with the reason, and allows nothing", async () => {
  const api = {
    readyMadeAdd: async () => ({ bot_id: "studio", name: "Studio", skills: [{ id: "x", title: "X", digest: "d", needs_review: true }] }),
    skillGet: async () => {
      throw new Error("engine went away");
    },
    skillPassGate: async () => {
      assert.fail("the gate must not be touched");
    },
  };
  await assert.rejects(addAndReview(api, "studio"), /engine went away/);
});

test("focus goes to the real button inside the Allow hutch-button, which is not focusable itself", () => {
  let focused = 0;
  const inner = { focus: () => (focused += 1) };
  const host = {
    querySelector: (selector) => (selector === "[data-review-allow]" ? { shadowRoot: { querySelector: (s) => (s === "button" ? inner : null) } } : null),
  };
  assert.equal(focusAllow(host), true);
  assert.equal(focused, 1);
});

test("with no Allow button to focus, focusAllow says so instead of pretending", () => {
  assert.equal(focusAllow({ querySelector: () => null }), false);
});

function fakeHost() {
  const listeners = {};
  return {
    innerHTML: "",
    addEventListener: (type, fn) => (listeners[type] = fn),
    removeEventListener: () => {},
    querySelector: () => null,
    click: (dataset) => listeners.click({ composedPath: () => [{ dataset }] }),
    key: (key) => listeners.keydown({ key, preventDefault() {} }),
  };
}

const review = (id) => ({ title: id, skill: { id, digest: `digest-${id}`, instructions: id } });

test("a second click on Allow while the first is still being saved does nothing, so no skill is skipped unseen", async () => {
  const host = fakeHost();
  let release;
  const gateCalls = [];
  const api = {
    skillPassGate: (id) => {
      gateCalls.push(id);
      return new Promise((resolve) => (release = resolve));
    },
  };
  const done = runReviews(host, { name: "Studio", reviews: [review("a"), review("b")], api });
  host.click({ reviewAllow: "a", skillDigest: "digest-a" });
  host.click({ reviewAllow: "a", skillDigest: "digest-a" });
  host.key("Escape");
  release({});
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.deepEqual(gateCalls, ["a"], "the gate is called once");
  assert.match(host.innerHTML, /skill 2 of 2/, "exactly one step forward, so b is shown");
  host.click({ reviewSkip: "" });
  assert.deepEqual(await done, ["a"]);
});
