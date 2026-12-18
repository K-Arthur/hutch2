import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const read = (rel) => fs.readFileSync(path.join(ROOT, rel), "utf8");
const KOTLIN = "src-tauri/plugins/hutch-push/android/src/main/java/com/hutch/pushproof/push";

test("rust outbox writes before send and keeps answered decisions", () => {
  const outbox = read("src-tauri/src/outbox.rs");
  const store = read("src-tauri/src/outbox/store.rs");
  const model = read("src-tauri/src/outbox/model.rs");
  assert.match(store, /mobile"\)\.join\("outbox\.json"\)/);
  assert.match(store, /sync_all\(\)/);
  assert.match(store, /fs::rename/);
  assert.match(store, /answered: BTreeMap<String, AnsweredDecision>/);
  assert.match(model, /pub enum OutboxPayload/);
  assert.match(outbox, /validate_payload\(&payload\)\?;/);
  assert.match(outbox, /store::save\(app_data, file\)\?;/);
  assert.match(outbox, /record_answer\(file, &item, answer\)\?;/);
  assert.match(outbox, /match found \{[\s\S]*SubmitResult::AlreadyAnswered/);
  assert.match(outbox, /SendResult::Retry \{ \.\. \} => None/);
});

test("rust stream cursors persist and skip replayed sequences", () => {
  const cursors = read("src-tauri/src/cursors.rs");
  const watch = read("src-tauri/src/watch.rs");
  assert.match(cursors, /streams/);
  assert.match(cursors, /last_seq/);
  assert.match(cursors, /fs::rename/);
  assert.match(watch, /follow_once_resumable/);
  assert.match(watch, /if seq <= \*last/);
  assert.match(watch, /cursor\.record\(seq\)/);
  assert.match(watch, /events\?after=\{last_arg\}/);
});

test("android cold outbox persists first, flushes in order and reuses its key", () => {
  const outbox = read(`${KOTLIN}/DecisionOutbox.kt`);
  const receiver = read(`${KOTLIN}/ApprovalActionReceiver.kt`);
  const client = read(`${KOTLIN}/DecisionClient.kt`);
  const job = read(`${KOTLIN}/DecisionOutboxJobService.kt`);
  const manifest = read("src-tauri/plugins/hutch-push/android/src/main/AndroidManifest.xml");
  assert.match(outbox, /\.commit\(\)/);
  assert.match(outbox, /idempotencyKey = item\.idempotencyKey/);
  assert.match(outbox, /state\.answered\.has\(approvalId\)/);
  assert.match(outbox, /state\.pending\.getJSONObject\(index\)/);
  assert.match(outbox, /"mobile-decision-" \+ UUID\.randomUUID\(\)/);
  assert.match(outbox, /JobInfo\.NETWORK_TYPE_ANY/);
  assert.match(receiver, /DecisionOutbox\.enqueue\(appContext, approvalId, decision\)/);
  assert.match(receiver, /DecisionOutbox\.flush\(appContext, enqueued\.item\.idempotencyKey\)/);
  assert.match(client, /connection\.setRequestProperty\("Idempotency-Key", requestKey\)/);
  assert.match(job, /DecisionOutbox\.flush\(appContext\)/);
  assert.match(manifest, /DecisionOutboxJobService/);
  assert.match(manifest, /BIND_JOB_SERVICE/);
});
