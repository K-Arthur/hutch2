//! The conversation's live stream: `GET /v1/conversations/{id}/events`,
//! resumed after the last `conv_seq` seen whenever it drops, and the tool
//! records of each turn that starts, read from that turn's run stream.
use std::io::Read;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;

use serde_json::Value;

use super::AbcEvent;
use super::api::encode;
use crate::channel::DaemonClient;
use crate::events::AppEvent;
use crate::sse::{SseEvent, pump_events};

const READ_TICK: Duration = Duration::from_secs(1);
const MAX_BACKOFF: Duration = Duration::from_secs(15);

/// Follows one conversation until `stop` is set.
pub fn watch(
    client: DaemonClient,
    tx: Sender<AppEvent>,
    id: String,
    after: u64,
    stop: Arc<AtomicBool>,
) {
    thread::spawn(move || {
        let mut last = after;
        let mut backoff = Duration::from_secs(1);
        while !stop.load(Ordering::SeqCst) {
            let path = format!("/v1/conversations/{}/events?after={last}", encode(&id));
            let outcome = match client.connect_stream(&path, READ_TICK) {
                Ok(mut stream) => {
                    backoff = Duration::from_secs(1);
                    send(
                        &tx,
                        AbcEvent::Stream {
                            id: id.clone(),
                            lost: None,
                        },
                    );
                    let mut on_event = |event| {
                        if let SseEvent::Record(record) = event {
                            last = last.max(seq(&record));
                            follow_run(&client, &tx, &id, &record, &stop);
                            send(
                                &tx,
                                AbcEvent::Record {
                                    id: id.clone(),
                                    record,
                                },
                            );
                        }
                    };
                    pump_events(&mut stream, &stop, &mut on_event)
                        .err()
                        .unwrap_or_else(|| "the daemon closed the stream".to_string())
                }
                Err(problem) => problem.message,
            };
            if stop.load(Ordering::SeqCst) {
                break;
            }
            send(
                &tx,
                AbcEvent::Stream {
                    id: id.clone(),
                    lost: Some(outcome),
                },
            );
            sleep_unless_stopped(backoff, &stop);
            backoff = (backoff * 2).min(MAX_BACKOFF);
        }
    });
}

fn seq(record: &Value) -> u64 {
    record
        .pointer("/payload/conv_seq")
        .and_then(Value::as_u64)
        .unwrap_or(0)
}

fn send(tx: &Sender<AppEvent>, event: AbcEvent) {
    // A closed channel means the app is quitting; the stop flag ends the thread.
    let _ = tx.send(AppEvent::Abc(event));
}

fn sleep_unless_stopped(total: Duration, stop: &AtomicBool) {
    let mut waited = Duration::ZERO;
    while waited < total && !stop.load(Ordering::SeqCst) {
        thread::sleep(Duration::from_millis(100));
        waited += Duration::from_millis(100);
    }
}

/// On `turn.started`, reads that run's tool records until the run ends.
fn follow_run(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    id: &str,
    record: &Value,
    stop: &Arc<AtomicBool>,
) {
    if record.get("type").and_then(Value::as_str) != Some("turn.started") {
        return;
    }
    let Some(run_id) = record.pointer("/payload/run_id").and_then(Value::as_str) else {
        return;
    };
    let (client, tx, id, run_id, stop) = (
        client.clone(),
        tx.clone(),
        id.to_string(),
        run_id.to_string(),
        Arc::clone(stop),
    );
    thread::spawn(move || run_follower(&client, &tx, id, run_id, &stop));
}

fn run_follower(
    client: &DaemonClient,
    tx: &Sender<AppEvent>,
    id: String,
    run_id: String,
    stop: &AtomicBool,
) {
    let path = format!("/v1/runs/{}/events?after=0", encode(&run_id));
    let ended = AtomicBool::new(false);
    let result = client
        .connect_stream(&path, READ_TICK)
        .map_err(|problem| problem.message)
        .and_then(|stream| {
            let mut guarded = Guarded {
                inner: stream,
                stop,
            };
            let mut on_event = |event| {
                if let SseEvent::Record(record) = event {
                    if record.get("type").and_then(Value::as_str) == Some("run.ended") {
                        ended.store(true, Ordering::SeqCst);
                    }
                    send(
                        tx,
                        AbcEvent::RunRecord {
                            id: id.clone(),
                            record,
                        },
                    );
                }
            };
            pump_events(&mut guarded, &ended, &mut on_event)
        });
    if let Err(message) = result
        && !stop.load(Ordering::SeqCst)
    {
        send(
            tx,
            AbcEvent::RunLost {
                id,
                run_id,
                message,
            },
        );
    }
}

/// Ends the run stream (as if it closed) once the conversation stops.
struct Guarded<'a, R> {
    inner: R,
    stop: &'a AtomicBool,
}

impl<R: Read> Read for Guarded<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.stop.load(Ordering::SeqCst) {
            return Ok(0);
        }
        self.inner.read(buf)
    }
}
