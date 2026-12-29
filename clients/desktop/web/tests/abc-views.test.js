import test from "node:test";
import assert from "node:assert/strict";
import { renderAgents, renderAgentGrid, matches } from "../src/shell/views/agents.js";
import { renderAgent } from "../src/shell/views/agent.js";
import { renderConversations, newConversationForm } from "../src/shell/views/conversations.js";
import { renderConversation } from "../src/shell/views/conversation.js";
import { renderBots, reviewCanProceed, reviewDialogBody, reviewTitle } from "../src/shell/views/bots.js";
import { mentionQuery, insertMention } from "../src/shell/abc-mentions.js";
import { abcClient, problemText } from "../src/shell/abc-api.js";

const mail = { id: "mail", name: "Mail", face: "bean", job_description: "Email", tools: ["read_file"], state: "active", paused: false, origin: { kind: "user" }, delegates: [], workspace: "/w/mail", memory: { shared_with: [] } };
const writer = { ...mail, id: "writer", name: "Writer", job_description: "Drafts <b>posts</b>", paused: true };
const old = { ...mail, id: "old", name: "Old", state: "archived" };

test("the directory hides archived agents under All and escapes text", () => {
  const html = renderAgents([mail, writer, old], [{ id: "travel", name: "Travel", summary: "Trips", added: false }]);
  assert.ok(html.includes('href="#/agents/mail"'));
  assert.ok(!html.includes('href="#/agents/old"'));
  assert.ok(html.includes("Drafts &lt;b&gt;posts&lt;/b&gt;"));
  assert.ok(html.includes('data-template-id="travel"'));
  assert.ok(matches(old, "archived", "") && !matches(mail, "archived", ""));
  assert.ok(renderAgentGrid([mail, writer], "paused").includes("Writer"));
  assert.ok(!renderAgentGrid([mail, writer], "paused").includes(">Mail<"));
});

test("no agents shows the empty state with a way to start", () => {
  const html = renderAgents([], []);
  assert.match(html, /No agents yet/);
  assert.match(html, /data-action="open-new-agent"/);
  assert.match(html, /href="#\/bots"/);
});

test("an archived agent is read-only and says it can't answer", () => {
  const html = renderAgent(old, [mail, old], "instructions");
  assert.match(html, /archived/);
  assert.match(html, /data-action="agent-restore"/);
  assert.ok(!html.includes('type="submit"'));
  assert.ok(html.includes(" disabled"));
});

test("delegation offers only other active agents and the main agent cannot be archived", () => {
  const html = renderAgent(mail, [mail, writer, old], "delegation");
  assert.ok(html.includes('value="writer"'));
  assert.ok(!html.includes('value="old"'));
  assert.ok(!html.includes('value="mail"'));
  const main = renderAgent({ ...mail, id: "default", name: "Hutch" }, [mail], "overview");
  assert.ok(!main.includes("agent-archive"));
});

test("the conversations index and the new conversation form", () => {
  const empty = renderConversations({ items: [] }, [mail]);
  assert.match(empty, /No conversations yet/);
  const list = renderConversations({ items: [{ id: "c1", kind: "group", title: "Trip", participants: [{ kind: "agent", id: "mail", role: "lead" }], open_turns: [{ state: "running" }], last_message: { text: "hi" } }], next_cursor: "50" }, [mail]);
  assert.match(list, /href="#\/conversations\/c1"/);
  assert.match(list, /1 answering/);
  assert.match(list, /data-cursor="50"/);
  const form = newConversationForm([mail, old]);
  assert.ok(form.includes('value="mail"') && !form.includes('value="old"'));
  assert.match(form, /mentions_only/);
});

const group = { id: "c2", kind: "group", title: "Desk", lead_agent_id: "mail", mention_rule: "lead", archived: false, conv_seq: 9,
  participants: [{ kind: "agent", id: "mail", role: "lead" }, { kind: "agent", id: "writer", role: "member" }], open_turns: [{ agent_id: "writer", state: "queued" }] };

test("a group thread shows members, the lead, waiting turns and the mention list", () => {
  const messages = [
    { id: "m1", author: { kind: "user", id: null }, text: "@writer draft it" },
    { id: "m2", author: { kind: "agent", id: "mail" }, text: "<script>x</script>" },
    { id: "m3", author: { kind: "hutch", id: null }, text: "Hutch stopped the hand-offs here" },
  ];
  const html = renderConversation(group, messages, [mail, writer]);
  assert.match(html, /data-conv-seq="9"/);
  assert.match(html, /Writer will answer next/);
  assert.match(html, /data-mention-option="writer"/);
  assert.match(html, /data-member-remove="writer"/);
  assert.ok(!html.includes('data-member-remove="mail"'));
  assert.ok(html.includes("&lt;script&gt;"));
  assert.match(html, /abc-msg--note/);
});

test("an archived conversation offers restore instead of the composer", () => {
  const html = renderConversation({ ...group, archived: true, open_turns: [] }, [], [mail, writer]);
  assert.ok(!html.includes("data-conversation-composer"));
  assert.match(html, /conversation-restore/);
});

const review = {
  package_id: "desk", name: "Desk", version: "1.0.0", digest: "abcdef0123456789", action: "install",
  publisher: { key: "k", fingerprint: "1a2b-3c4d", yours: false },
  agents: [{ agent_id: "desk-lead", name: "Lead", job_description: "Leads", starts_paused: true }],
  entry: { kind: "group", lead: "desk-lead", members: [] },
  permission_words: ["Lead can run commands in its workspace."], missing_skills: [], conflicts: [],
};

test("the install review says every permission and what it cannot do", () => {
  const body = reviewDialogBody(review);
  assert.match(body, /run commands in its workspace/);
  assert.match(body, /Widen what your policy allows/);
  assert.match(body, /added paused/);
  assert.match(body, /1a2b-3c4d/);
  assert.equal(reviewTitle(review), "Install Desk 1.0.0?");
  assert.ok(reviewCanProceed(review));
  assert.ok(!reviewCanProceed({ ...review, missing_skills: ["travel"] }));
  assert.ok(!reviewCanProceed({ ...review, action: "publisher_changed" }));
});

test("the bots screen lists packages and an offered update", () => {
  assert.match(renderBots({ packages: [] }), /No bots yet/);
  const html = renderBots({ packages: [{ package_id: "desk", name: "Desk", version: "1.0.0", publisher_key: "a".repeat(64), installed_at: "2026-12-27T00:00:00Z", agent_ids: ["desk-lead"], conversation_id: "c1", update_available: "1.1.0" }] });
  assert.match(html, /Version 1.1.0 is waiting/);
  assert.match(html, /data-action="bot-update"/);
  assert.match(html, /href="#\/conversations\/c1"/);
});

test("mentions find the word being typed and insert the id", () => {
  assert.deepEqual(mentionQuery("hi @wr", 6), { start: 3, query: "wr" });
  assert.equal(mentionQuery("mail@example.com", 16), null);
  assert.deepEqual(insertMention("hi @wr there", 3, 6, "writer"), { text: "hi @writer  there", caret: 11 });
});

test("the client sends one key per action and encodes ids", async () => {
  const calls = [];
  const client = abcClient({ abcRequest: async (...args) => { calls.push(args); return {}; } });
  await client.patchAgent("a/b", { name: "x" }, "key-1");
  await client.post("c 1", "hello", "key-2");
  await client.agents();
  assert.deepEqual(calls[0], ["PATCH", "/v1/agents/a%2Fb", { name: "x" }, "key-1"]);
  assert.deepEqual(calls[1], ["POST", "/v1/conversations/c%201/messages", { text: "hello" }, "key-2"]);
  assert.equal(calls[2][3], null);
  assert.match(problemText({ code: "invalid_signature" }), /nothing was created/);
  assert.equal(problemText({ code: "other", message: "plain" }), "plain");
});
