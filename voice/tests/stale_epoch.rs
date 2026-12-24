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
        "hutch-voice-stale-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

struct HostHarness {
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<HostMessage>,
}

impl HostHarness {
    fn spawn(app: &PathBuf) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_hutch-voice"))
            .arg("--app-data")
            .arg(app)
            .arg("--synthetic")
            .env("HUTCH_VOICE_SYNTHETIC", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn hutch-voice");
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
        Self { child, stdin, rx }
    }

    fn send(&mut self, session: &str, epoch: u64, kind: CommandKind) {
        let line = CommandMessage::new(Some(session), epoch, kind)
            .encode_line()
            .expect("encode");
        self.stdin.write_all(line.as_bytes()).expect("write");
        self.stdin.flush().expect("flush");
    }

    fn wait_for(
        &self,
        timeout: Duration,
        mut predicate: impl FnMut(&HostMessage) -> bool,
    ) -> HostMessage {
        let deadline = Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let message = self.rx.recv_timeout(remaining).expect("timed out");
            if predicate(&message) {
                return message;
            }
        }
    }

    fn drain(&self, duration: Duration) -> Vec<HostMessage> {
        let mut seen = Vec::new();
        let deadline = Instant::now() + duration;
        while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
            match self.rx.recv_timeout(remaining) {
                Ok(message) => seen.push(message),
                Err(_) => break,
            }
        }
        seen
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

fn start_and_interrupt(host: &mut HostHarness) {
    host.wait_for(Duration::from_secs(3), |msg| {
        matches!(msg.kind, HostKind::Ready { .. })
    });
    host.send(
        "s1",
        1,
        CommandKind::StartSession {
            mode: SessionMode::HandsFree,
            voice: None,
            asr_model: None,
            tts_model: None,
            device_in: None,
            device_out: None,
            synthetic: true,
            barge_in: true,
        },
    );
    host.wait_for(Duration::from_secs(3), |msg| {
        matches!(msg.kind, HostKind::SessionStarted { .. })
    });
    host.send(
        "s1",
        1,
        CommandKind::SpeakStart {
            utterance_id: "u1".to_string(),
        },
    );
    host.send(
        "s1",
        1,
        CommandKind::SpeakText {
            text: "Opening sentence. ".to_string(),
            is_final: false,
        },
    );
    host.wait_for(Duration::from_secs(3), |msg| {
        matches!(msg.kind, HostKind::AudioFirstFrame { .. }) && msg.epoch == 1
    });
    host.send("s1", 2, CommandKind::Interrupt);
    host.wait_for(Duration::from_secs(3), |msg| {
        matches!(msg.kind, HostKind::Cancelled { .. }) && msg.epoch == 2
    });
}

fn assert_stale_dropped_and_fresh_plays(host: &mut HostHarness) {
    host.send(
        "s1",
        1,
        CommandKind::SpeakStart {
            utterance_id: "stale".to_string(),
        },
    );
    host.send(
        "s1",
        1,
        CommandKind::SpeakText {
            text: "Stale sentence. ".to_string(),
            is_final: true,
        },
    );
    host.send(
        "s1",
        1,
        CommandKind::SpeakEnd {
            utterance_id: "stale".to_string(),
        },
    );
    let dropped = host.drain(Duration::from_millis(200));
    assert!(
        !dropped.iter().any(|msg| matches!(
            msg.kind,
            HostKind::TtsStarted { .. }
                | HostKind::AudioFirstFrame { .. }
                | HostKind::PlaybackFinished { .. }
        )),
        "stale epoch emitted playback events: {dropped:?}"
    );
    host.send(
        "s1",
        2,
        CommandKind::SpeakStart {
            utterance_id: "fresh".to_string(),
        },
    );
    host.send(
        "s1",
        2,
        CommandKind::SpeakText {
            text: "Fresh sentence.".to_string(),
            is_final: true,
        },
    );
    host.wait_for(Duration::from_secs(3), |msg| {
        matches!(&msg.kind, HostKind::TtsStarted { utterance_id, .. } if utterance_id == "fresh")
            && msg.epoch == 2
    });
    host.wait_for(Duration::from_secs(3), |msg| {
        matches!(&msg.kind, HostKind::AudioFirstFrame { utterance_id, .. } if utterance_id == "fresh")
            && msg.epoch == 2
    });
}

#[test]
fn stale_epoch_speak_commands_are_dropped_after_interrupt() {
    let app = temp_app("epoch");
    let mut host = HostHarness::spawn(&app);
    start_and_interrupt(&mut host);
    assert_stale_dropped_and_fresh_plays(&mut host);
    host.send("s1", 2, CommandKind::StopSession);
    let output = host.finish();
    assert!(output.status.success());
    let _ = std::fs::remove_dir_all(&app);
}
