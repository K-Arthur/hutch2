import test from "node:test";
import assert from "node:assert/strict";
import { renderAssistants } from "../src/shell/views/assistants.js";

const mail = { id: "mail", name: "Mail", resident: "bean", description: "Email" };
const code = { id: "code", name: "Code", resident: "hex", description: "Code" };

function rowFor(html, id) {
  const start = html.indexOf(`href="#/assistants/${id}"`);
  assert.notEqual(start, -1, `no roster row for ${id}`);
  return html.slice(start, html.indexOf("</a>", start));
}

test("a paused assistant is marked Paused in the roster, a running one is not", () => {
  const html = renderAssistants([{ ...mail, paused: true }, code], null);
  assert.match(rowFor(html, "mail"), /<hutch-badge[^>]*tone="warning"[^>]*>Paused<\/hutch-badge>/);
  assert.ok(!rowFor(html, "code").includes("Paused"));
});

test("the roster row's accessible name says the assistant is paused", () => {
  const html = renderAssistants([{ ...mail, paused: true }, code], null);
  assert.match(rowFor(html, "mail"), /aria-label="Mail, paused, /);
  assert.ok(!/aria-label="Code, paused/.test(html));
});
