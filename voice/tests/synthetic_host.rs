use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use hutch_voice::protocol::{
    CommandKind, CommandMessage, HostKind, HostMessage, SessionMode, decode_host,
};

fn temp_app(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "hutch-voice-it-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

struct RunningHost {
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<HostMessage>,
    seen: Vec<HostMessage>,
}

impl RunningHost {
    fn spawn(app: &PathBuf, synthetic: bool, extra_env: &[(&str, &str)]) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_hutch-voice"));
        command
            .arg("--app-data")
            .arg(app)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if synthetic {
            command.arg("--synthetic").env("HUTCH_VOICE_SYNTHETIC", "1");
        }
        for (key, value) in extra_env {
            command.env(key, value);
        }
        let mut child = command.spawn().expect("spawn hutch-voice");
        let stdin = child.stdin.take().expect("stdin");
        let stdout = child.stdout.take().expect("stdout");
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Ok(message) = decode_host(line.trim())
                    && tx.send(message).is_err()
                {
                    break;
                }
            }
        });
        Self {
            child,
            stdin,
            rx,
            seen: Vec::new(),
        }
    }

    fn send(&mut self, session: Option<&str>, epoch: u64, kind: CommandKind) {
        let line = CommandMessage::new(session, epoch, kind)
            .encode_line()
            .expect("encode");
        self.stdin.write_all(line.as_bytes()).expect("write");
        self.stdin.flush().expect("flush");
    }

    fn wait_for(
        &mut self,
        timeout: Duration,
        mut predicate: impl FnMut(&HostMessage) -> bool,
    ) -> HostMessage {
        let deadline = Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let message = self.rx.recv_timeout(remaining).unwrap_or_else(|error| {
                panic!(
                    "timed out waiting for host event: {error}; saw {:?}",
                    self.seen
                )
            });
            self.seen.push(message.clone());
            if predicate(&message) {
                return message;
            }
            if Instant::now() >= deadline {
                panic!("timed out after seeing {:?}", self.seen);
            }
        }
    }

    fn drain_for(&mut self, duration: Duration) {
        let deadline = Instant::now() + duration;
        while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
            match self.rx.recv_timeout(remaining) {
                Ok(message) => self.seen.push(message),
                Err(_) => break,
            }
        }
    }

    fn finish(mut self) -> std::process::Output {
        drop(self.stdin);
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match self.child.try_wait().expect("try_wait") {
                Some(_) => break,
                None if Instant::now() >= deadline => {
                    let _ = self.child.kill();
                    break;
                }
                None => thread::sleep(Duration::from_millis(10)),
            }
        }
        self.child.wait_with_output().expect("wait")
    }
}

fn start_command(mode: SessionMode, synthetic: bool) -> CommandKind {
    start_command_with(mode, synthetic, true)
}

fn start_command_with(mode: SessionMode, synthetic: bool, barge_in: bool) -> CommandKind {
    CommandKind::StartSession {
        mode,
        voice: None,
        asr_model: None,
        tts_model: None,
        device_in: None,
        device_out: None,
        synthetic,
        barge_in,
    }
}

fn assert_streamed_first_sentence(host: &mut RunningHost) {
    host.send(
        Some("s1"),
        1,
        CommandKind::SpeakStart {
            utterance_id: "run-1".to_string(),
        },
    );
    host.send(
        Some("s1"),
        1,
        CommandKind::SpeakText {
            text: "Hello there. ".to_string(),
            is_final: false,
        },
    );
    host.wait_for(Duration::from_secs(3), |message| {
        matches!(message.kind, HostKind::TtsStarted { chunk_index: 0, .. })
    });
    host.wait_for(Duration::from_secs(3), |message| {
        matches!(message.kind, HostKind::AudioFirstFrame { .. })
    });
    // First audio streamed before the second sentence was even sent.
    assert!(
        !host
            .seen
            .iter()
            .any(|message| matches!(message.kind, HostKind::TtsStarted { chunk_index: 1, .. }))
    );
    host.send(
        Some("s1"),
        1,
        CommandKind::SpeakText {
            text: "How are you?".to_string(),
            is_final: true,
        },
    );
    host.wait_for(Duration::from_secs(3), |message| {
        matches!(message.kind, HostKind::TtsStarted { chunk_index: 1, .. })
    });
}

fn assert_barge_in(host: &mut RunningHost) {
    let barge = host.wait_for(Duration::from_secs(3), |message| {
        matches!(message.kind, HostKind::BargeIn { .. })
    });
    assert_eq!(barge.epoch, 2);
    host.wait_for(Duration::from_secs(3), |message| {
        matches!(message.kind, HostKind::Cancelled { .. }) && message.epoch == 2
    });
}

#[test]
fn synthetic_host_streams_tts_barge_in_and_exits_cleanly() {
    let app = temp_app("barge");
    let mut host = RunningHost::spawn(
        &app,
        true,
        &[
            ("HUTCH_VOICE_SYNTHETIC_UTTERANCE", "hello world"),
            ("HUTCH_VOICE_SYNTHETIC_BARGE_AFTER_MS", "90"),
            ("HUTCH_VOICE_SYNTHETIC_DELAY_MS", "15"),
        ],
    );
    let ready = host.wait_for(Duration::from_secs(3), |message| {
        matches!(message.kind, HostKind::Ready { .. })
    });
    assert!(matches!(
        ready.kind,
        HostKind::Ready {
            synthetic: true,
            ..
        }
    ));
    host.send(Some("s1"), 1, start_command(SessionMode::HandsFree, true));
    host.wait_for(Duration::from_secs(3), |message| {
        matches!(message.kind, HostKind::SessionStarted { .. })
    });
    host.wait_for(Duration::from_secs(3), |message| {
        matches!(message.kind, HostKind::SttFinal { ref text, .. } if text == "hello world")
    });
    assert!(host.seen.iter().any(|message| matches!(
        &message.kind,
        HostKind::SttPartial { text, .. } if text == "hello"
    )));
    assert_streamed_first_sentence(&mut host);
    assert_barge_in(&mut host);
    host.send(Some("s1"), 2, CommandKind::StopSession);
    host.drain_for(Duration::from_millis(50));
    assert!(
        !host_stale_playback(&host.seen),
        "old-epoch playback finished after barge-in"
    );
    let output = host.finish();
    assert!(
        output.status.success(),
        "host exited with {:?}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
}

fn host_stale_playback(seen: &[HostMessage]) -> bool {
    let barge_epoch = seen
        .iter()
        .find(|message| matches!(message.kind, HostKind::BargeIn { .. }))
        .map(|message| message.epoch)
        .unwrap_or(u64::MAX);
    seen.iter().any(|message| {
        message.epoch < barge_epoch && matches!(message.kind, HostKind::PlaybackFinished { .. })
    })
}

#[test]
fn barge_in_off_ignores_speech_over_playback_but_manual_interrupt_still_cancels() {
    let app = temp_app("half-duplex");
    let mut host = RunningHost::spawn(
        &app,
        true,
        &[
            ("HUTCH_VOICE_SYNTHETIC_UTTERANCE", "hello world"),
            ("HUTCH_VOICE_SYNTHETIC_BARGE_AFTER_MS", "60"),
            ("HUTCH_VOICE_SYNTHETIC_DELAY_MS", "15"),
        ],
    );
    host.wait_for(Duration::from_secs(3), |message| {
        matches!(message.kind, HostKind::Ready { .. })
    });
    host.send(
        Some("s1"),
        1,
        start_command_with(SessionMode::HandsFree, true, false),
    );
    host.wait_for(Duration::from_secs(3), |message| {
        matches!(message.kind, HostKind::SessionStarted { .. })
    });
    host.wait_for(Duration::from_secs(3), |message| {
        matches!(message.kind, HostKind::SttFinal { .. })
    });
    assert_streamed_first_sentence(&mut host);
    // The scripted barge would have fired 60 ms after the first frame; give it ample time.
    host.drain_for(Duration::from_millis(500));
    assert!(
        !host
            .seen
            .iter()
            .any(|message| matches!(message.kind, HostKind::BargeIn { .. })),
        "barge_in=false must not let speech cut Hutch off: {:?}",
        host.seen
    );
    // The daemon bumps the epoch before it sends a manual interrupt.
    host.send(Some("s1"), 2, CommandKind::Interrupt);
    host.wait_for(Duration::from_secs(3), |message| {
        matches!(message.kind, HostKind::Cancelled { .. }) && message.epoch == 2
    });
    let output = host.finish();
    assert!(
        output.status.success(),
        "host exited with {:?}",
        output.status
    );
}

#[test]
fn start_session_without_barge_in_defaults_to_on_for_older_daemons() {
    let line = r#"{"v":1,"session_id":"s5","epoch":1,"type":"start_session","mode":"hands_free","voice":null,"asr_model":null,"tts_model":null,"device_in":null,"device_out":null,"synthetic":true}"#;
    let message: CommandMessage = serde_json::from_str(line).expect("decode older start_session");
    match message.kind {
        CommandKind::StartSession { barge_in, .. } => assert!(barge_in),
        other => panic!("unexpected command {other:?}"),
    }
}

#[test]
fn synthetic_host_handles_interrupt_and_stdin_eof_cleanly() {
    let app = temp_app("interrupt");
    let mut host = RunningHost::spawn(
        &app,
        true,
        &[
            ("HUTCH_VOICE_SYNTHETIC_UTTERANCE", "hi"),
            ("HUTCH_VOICE_SYNTHETIC_DELAY_MS", "5"),
        ],
    );
    host.wait_for(Duration::from_secs(3), |message| {
        matches!(message.kind, HostKind::Ready { .. })
    });
    host.send(Some("s2"), 1, start_command(SessionMode::HandsFree, true));
    host.wait_for(Duration::from_secs(3), |message| {
        matches!(message.kind, HostKind::SessionStarted { .. })
    });
    host.wait_for(Duration::from_secs(3), |message| {
        matches!(message.kind, HostKind::SttFinal { .. })
    });
    host.send(
        Some("s2"),
        1,
        CommandKind::SpeakStart {
            utterance_id: "run-2".to_string(),
        },
    );
    host.send(
        Some("s2"),
        1,
        CommandKind::SpeakText {
            text: "A long spoken reply.".to_string(),
            is_final: true,
        },
    );
    host.wait_for(Duration::from_secs(3), |message| {
        matches!(message.kind, HostKind::AudioFirstFrame { .. })
    });
    host.send(Some("s2"), 2, CommandKind::Interrupt);
    host.wait_for(Duration::from_secs(3), |message| {
        matches!(message.kind, HostKind::Cancelled { .. }) && message.epoch == 2
    });
    // Closing stdin (daemon shutdown / pipe EOF) must release workers and exit 0.
    let output = host.finish();
    assert!(
        output.status.success(),
        "host exited with {:?}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn real_host_reports_missing_models_without_crashing() {
    let app = temp_app("missing-models");
    let mut host = RunningHost::spawn(&app, false, &[]);
    host.wait_for(Duration::from_secs(3), |message| {
        matches!(
            message.kind,
            HostKind::Ready {
                synthetic: false,
                ..
            }
        )
    });
    host.send(Some("s3"), 1, start_command(SessionMode::HandsFree, false));
    let error = host.wait_for(Duration::from_secs(3), |message| {
        matches!(message.kind, HostKind::Error { .. })
    });
    assert!(matches!(
        &error.kind,
        HostKind::Error { code, .. } if code == "voice_model_missing"
    ));
    host.send(Some("s3"), 1, CommandKind::StopSession);
    let output = host.finish();
    assert!(output.status.success());
    let _ = std::fs::remove_dir_all(&app);
}
