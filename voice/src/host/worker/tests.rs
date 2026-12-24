use super::*;
use crate::engine::{EngineError, FinalTranscript, PartialTranscript};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;

struct TestRecognizer {
    accepted: Arc<AtomicUsize>,
    resets: Arc<AtomicUsize>,
}

impl SpeechRecognizer for TestRecognizer {
    fn name(&self) -> &'static str {
        "test"
    }

    fn reset(&mut self) {
        self.resets.fetch_add(1, Ordering::SeqCst);
    }

    fn accept(&mut self, samples: &[f32]) -> Result<Option<PartialTranscript>, EngineError> {
        if samples.is_empty() {
            return Ok(None);
        }
        let count = self.accepted.fetch_add(1, Ordering::SeqCst) + 1;
        Ok(Some(PartialTranscript {
            text: format!("partial {count}"),
            stability: 0.5,
        }))
    }

    fn endpoint(&self) -> bool {
        false
    }

    fn finalize(&mut self) -> Result<Option<FinalTranscript>, EngineError> {
        Ok(Some(FinalTranscript {
            text: "hello world".to_string(),
            confidence: 0.9,
        }))
    }
}

struct TestFullDuplexAec;

impl EchoCanceller for TestFullDuplexAec {
    fn name(&self) -> &'static str {
        "test-full-duplex"
    }

    fn process(&mut self, near: &[f32], _reference: &[f32], out: &mut Vec<f32>) {
        out.extend_from_slice(near);
    }

    fn reset(&mut self) {}
}

struct TestRig {
    worker: AudioWorker,
    state: WorkerState,
    rx: mpsc::Receiver<HostInput>,
    shared: Arc<SharedState>,
    accepted: Arc<AtomicUsize>,
    resets: Arc<AtomicUsize>,
    render: Arc<Mutex<RenderTap>>,
    queue: Arc<PlaybackQueue>,
}

fn build_worker_with(aec: Box<dyn EchoCanceller>, barge_in: bool) -> TestRig {
    let shared = Arc::new(SharedState::new(1));
    shared.barge_in.store(barge_in, Ordering::SeqCst);
    let (tx, rx) = mpsc::sync_channel(128);
    let accepted = Arc::new(AtomicUsize::new(0));
    let resets = Arc::new(AtomicUsize::new(0));
    let render = Arc::new(Mutex::new(RenderTap::new(16_000)));
    let queue = Arc::new(PlaybackQueue::new(4_096));
    let worker = AudioWorker::new(
        Box::new(TestRecognizer {
            accepted: Arc::clone(&accepted),
            resets: Arc::clone(&resets),
        }),
        aec,
        Arc::clone(&shared),
        Arc::new(Mutex::new(Arc::clone(&render))),
        Arc::clone(&queue),
        tx,
        Instant::now(),
    );
    let state = worker.initial_state();
    TestRig {
        worker,
        state,
        rx,
        shared,
        accepted,
        resets,
        render,
        queue,
    }
}

#[test]
fn emits_start_partials_end_and_final_for_hands_free_speech() {
    let mut rig = build_worker_with(Box::new(crate::aec::HalfDuplexGate::new(0.02)), true);
    let frame = vec![0.1_f32; crate::vad::FRAME_SAMPLES];
    for _ in 0..8 {
        rig.worker.process_scored_frame(&mut rig.state, 0.9, &frame);
    }
    for _ in 0..45 {
        rig.worker
            .process_scored_frame(&mut rig.state, -0.5, &frame);
    }
    let events: Vec<HostInput> = rig.rx.try_iter().collect();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, HostInput::VadStart { .. }))
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, HostInput::Partial { .. }))
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, HostInput::VadEnd { .. }))
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, HostInput::Final { text, .. } if text == "hello world"))
    );
}

#[test]
fn barge_in_bumps_epoch_and_requires_sustained_speech() {
    let mut rig = build_worker_with(Box::new(TestFullDuplexAec), true);
    rig.shared.speaking.store(true, Ordering::SeqCst);
    let frame = vec![0.1_f32; crate::vad::FRAME_SAMPLES];
    for _ in 0..4 {
        rig.worker.process_scored_frame(&mut rig.state, 0.9, &frame);
    }
    assert!(
        !rig.rx
            .try_iter()
            .any(|event| matches!(event, HostInput::BargeIn { .. }))
    );
    for _ in 0..16 {
        rig.worker.process_scored_frame(&mut rig.state, 0.9, &frame);
    }
    let barged = rig
        .rx
        .try_iter()
        .any(|event| matches!(event, HostInput::BargeIn { epoch: 2, .. }));
    assert!(barged);
    assert_eq!(rig.shared.epoch(), 2);
}

#[test]
fn barge_in_continues_utterance_without_resetting_recognizer() {
    let mut rig = build_worker_with(Box::new(TestFullDuplexAec), true);
    rig.shared.speaking.store(true, Ordering::SeqCst);
    let frame = vec![0.1_f32; crate::vad::FRAME_SAMPLES];
    for _ in 0..20 {
        rig.worker.process_scored_frame(&mut rig.state, 0.9, &frame);
    }
    for _ in 0..10 {
        rig.worker.process_scored_frame(&mut rig.state, 0.9, &frame);
    }
    for _ in 0..45 {
        rig.worker
            .process_scored_frame(&mut rig.state, -0.5, &frame);
    }
    let events: Vec<HostInput> = rig.rx.try_iter().collect();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, HostInput::BargeIn { epoch: 2, .. }))
    );
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, HostInput::VadStart { .. }))
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, HostInput::VadEnd { epoch: 2, .. }))
    );
    assert!(events.iter().any(
        |event| matches!(event, HostInput::Final { epoch: 2, text, .. } if text == "hello world")
    ));
    assert_eq!(rig.resets.load(Ordering::SeqCst), 1);
    assert!(rig.accepted.load(Ordering::SeqCst) > 10);
    assert!(!rig.shared.speaking.load(Ordering::SeqCst));
}

#[test]
fn half_duplex_gates_mic_during_playback_and_blocks_voice_barge_in() {
    let mut rig = build_worker_with(Box::new(crate::aec::HalfDuplexGate::new(0.01)), true);
    rig.shared.speaking.store(true, Ordering::SeqCst);
    rig.render
        .lock()
        .expect("render")
        .push_rendered(&[0.5; 4096]);
    for _ in 0..10 {
        rig.worker.process_block(
            &mut rig.state,
            InputBlock {
                samples: vec![0.8_f32; crate::vad::FRAME_SAMPLES],
                sample_rate: 16_000,
            },
        );
    }
    let block_events: Vec<HostInput> = rig.rx.try_iter().collect();
    let levels: Vec<f32> = block_events
        .iter()
        .filter_map(|event| match event {
            HostInput::Level { rms, .. } => Some(*rms),
            _ => None,
        })
        .collect();
    assert!(!levels.is_empty());
    assert!(levels.iter().all(|rms| *rms == 0.0), "levels: {levels:?}");
    let frame = vec![0.1_f32; crate::vad::FRAME_SAMPLES];
    for _ in 0..25 {
        rig.worker.process_scored_frame(&mut rig.state, 0.9, &frame);
    }
    let events: Vec<HostInput> = rig.rx.try_iter().collect();
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, HostInput::BargeIn { .. }))
    );
    assert_eq!(rig.shared.epoch(), 1);
}

#[test]
fn barge_in_disabled_flag_suppresses_voice_barge_in() {
    let mut rig = build_worker_with(Box::new(TestFullDuplexAec), false);
    rig.shared.speaking.store(true, Ordering::SeqCst);
    let frame = vec![0.1_f32; crate::vad::FRAME_SAMPLES];
    for _ in 0..25 {
        rig.worker.process_scored_frame(&mut rig.state, 0.9, &frame);
    }
    let events: Vec<HostInput> = rig.rx.try_iter().collect();
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, HostInput::BargeIn { .. }))
    );
    assert_eq!(rig.shared.epoch(), 1);
}

#[test]
fn muted_worker_emits_no_transcripts() {
    let mut rig = build_worker_with(Box::new(TestFullDuplexAec), true);
    rig.shared.muted.store(true, Ordering::SeqCst);
    let frame = vec![0.1_f32; crate::vad::FRAME_SAMPLES];
    for _ in 0..60 {
        rig.worker.process_scored_frame(&mut rig.state, 0.9, &frame);
    }
    let events: Vec<HostInput> = rig.rx.try_iter().collect();
    assert!(!events.iter().any(|event| matches!(
        event,
        HostInput::VadStart { .. } | HostInput::Partial { .. } | HostInput::Final { .. }
    )));
}

#[test]
fn barge_in_immediately_clears_playback_queue() {
    let mut rig = build_worker_with(Box::new(TestFullDuplexAec), true);
    rig.shared.speaking.store(true, Ordering::SeqCst);
    assert!(rig.queue.push_block(
        crate::audio::PlaybackBlock::new("u1", 1, vec![0.5_f32; 512]),
        || false,
    ));
    assert_eq!(rig.queue.queued_samples(), 512);
    rig.worker.fire_barge_in(&mut rig.state, 100, 224, true);
    assert_eq!(rig.queue.queued_samples(), 0);
    assert!(!rig.shared.speaking.load(Ordering::SeqCst));
}

#[test]
fn repeated_empty_barge_ins_engage_half_duplex_fallback() {
    struct SilentRecognizer;
    impl SpeechRecognizer for SilentRecognizer {
        fn name(&self) -> &'static str {
            "silent"
        }
        fn reset(&mut self) {}
        fn accept(&mut self, _samples: &[f32]) -> Result<Option<PartialTranscript>, EngineError> {
            Ok(None)
        }
        fn endpoint(&self) -> bool {
            false
        }
        fn finalize(&mut self) -> Result<Option<FinalTranscript>, EngineError> {
            Ok(None)
        }
    }
    let mut rig = build_worker_with(Box::new(TestFullDuplexAec), true);
    rig.worker.recognizer = Box::new(SilentRecognizer);
    let frame = vec![0.2_f32; crate::vad::FRAME_SAMPLES];
    for _ in 0..2 {
        rig.shared.speaking.store(true, Ordering::SeqCst);
        for _ in 0..16 {
            rig.worker.process_scored_frame(&mut rig.state, 0.9, &frame);
        }
        for _ in 0..32 {
            rig.worker
                .process_scored_frame(&mut rig.state, -0.9, &frame);
        }
    }
    assert!(
        rig.worker.aec.is_half_duplex(),
        "two empty barge-ins must fall back to half-duplex"
    );
    let epoch_before = rig.shared.epoch();
    rig.shared.speaking.store(true, Ordering::SeqCst);
    for _ in 0..20 {
        rig.worker.process_scored_frame(&mut rig.state, 0.9, &frame);
    }
    assert_eq!(rig.shared.epoch(), epoch_before);
}
