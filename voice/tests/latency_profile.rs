//! Release-mode micro-benchmarks for the real-time voice pipeline stages.
//! Run with: `cargo test --release -p hutch-voice --test latency_profile -- --nocapture`

use std::sync::Arc;
use std::time::Instant;

use hutch_voice::aec::{DecibriEchoCanceller, EchoCanceller};
use hutch_voice::audio::{PlaybackBlock, PlaybackQueue, RenderTap};
use hutch_voice::chunker::SentenceChunker;
use hutch_voice::engine::{AudioSink, CancelToken, SpeechSynthesizer};
use hutch_voice::resampler::StreamingResampler;
use hutch_voice::synthetic::SyntheticSynthesizer;
use hutch_voice::vad::{EarshotVad, FRAME_SAMPLES, FrameAssembler, VadConfig, VadEvent, VadGate};

fn percentile_us(samples: &mut [u128], num: usize, den: usize) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    samples.sort_unstable();
    let idx = ((samples.len() - 1) * num) / den;
    samples[idx] as f64 / 1_000.0
}

fn measure_dsp_frame_us() -> (f64, f64, f64) {
    let mut vad = EarshotVad::new();
    let mut aec = DecibriEchoCanceller::new().expect("aec");
    let mut resampler = StreamingResampler::new(48_000, 16_000).expect("resampler");
    let mut tap = RenderTap::new(48_000);
    let mut assembler = FrameAssembler::new();
    let input_48k: Vec<f32> = (0..768).map(|i| (i as f32 * 0.03).sin() * 0.1).collect();
    let mut pcm_16k = Vec::with_capacity(512);
    let mut ref_16k = Vec::with_capacity(512);
    let mut cleaned = Vec::with_capacity(512);
    let mut vad_us = Vec::with_capacity(200);
    let mut dsp_us = Vec::with_capacity(200);

    for _ in 0..200 {
        tap.push_rendered(&input_48k);
        let t0 = Instant::now();
        pcm_16k.clear();
        resampler
            .process_into(&input_48k, &mut pcm_16k)
            .expect("resample");
        tap.take_into(&mut ref_16k, pcm_16k.len());
        cleaned.clear();
        aec.process(&pcm_16k, &ref_16k, &mut cleaned);
        assembler.push(&cleaned, |frame| {
            let tv = Instant::now();
            let _ = vad.score(frame);
            vad_us.push(tv.elapsed().as_nanos());
        });
        dsp_us.push(t0.elapsed().as_nanos());
    }
    let dsp_med = percentile_us(&mut dsp_us, 1, 2);
    let dsp_p95 = percentile_us(&mut dsp_us, 95, 100);
    let vad_med = percentile_us(&mut vad_us, 1, 2);
    (dsp_med, dsp_p95, vad_med)
}

fn measure_vad_end_ms() -> (u64, f64) {
    let config = VadConfig::default();
    let mut gate = VadGate::new(config.clone());
    let frame = [0.0_f32; FRAME_SAMPLES];
    for _ in 0..8 {
        let _ = gate.push(0.9, &frame);
    }
    let started = Instant::now();
    let mut frames_to_end = 0u64;
    for i in 1..=200 {
        let (event, _) = gate.push(-0.9, &frame);
        if matches!(event, Some(VadEvent::SpeechEnd { .. })) {
            frames_to_end = i;
            break;
        }
    }
    let overhead_ms = started.elapsed().as_secs_f64() * 1_000.0;
    assert_eq!(frames_to_end * 16, config.end_silence_ms);
    (config.end_silence_ms, overhead_ms)
}

fn measure_barge_in_stop() -> (u64, f64) {
    let config = VadConfig::default();
    let queue = Arc::new(PlaybackQueue::new(48_000 * 4));
    let mut samples_us = Vec::with_capacity(200);
    let mut buf = [0.0_f32; 480];
    for _ in 0..200 {
        assert!(queue.push_block(PlaybackBlock::new("u", 1, vec![0.4_f32; 4_800]), || false));
        let t0 = Instant::now();
        queue.clear();
        assert!(queue.pop_mono(&mut buf).is_none());
        samples_us.push(t0.elapsed().as_nanos());
        assert!(buf.iter().all(|s| *s == 0.0));
    }
    (config.barge_in_ms, percentile_us(&mut samples_us, 1, 2))
}

fn measure_chunker_ttfa_and_synth() -> (usize, f64) {
    let mut chunker = SentenceChunker::new();
    let sample = "To keep this reply super responsive, I will answer your question now and add detail later.";
    let mut first_chars = 0usize;
    for ch in sample.chars() {
        let mut s = [0u8; 4];
        let emitted = chunker.push(ch.encode_utf8(&mut s));
        first_chars += 1;
        if !emitted.is_empty() {
            break;
        }
    }
    let mut synth = SyntheticSynthesizer::new();
    let mut first_frame_us = Vec::with_capacity(50);
    for _ in 0..50 {
        let t0 = Instant::now();
        let captured = Arc::new(std::sync::Mutex::new(None::<u128>));
        let slot = Arc::clone(&captured);
        let sink: AudioSink = Arc::new(move |_chunk| {
            let mut guard = slot.lock().expect("lock");
            if guard.is_none() {
                *guard = Some(t0.elapsed().as_nanos());
            }
        });
        synth
            .synthesize("Quick opening clause,", CancelToken::new(), sink)
            .expect("synth");
        if let Some(ns) = *captured.lock().expect("lock") {
            first_frame_us.push(ns);
        }
    }
    (first_chars, percentile_us(&mut first_frame_us, 1, 2))
}

#[test]
fn profile_voice_pipeline_latencies() {
    let (dsp_med_us, dsp_p95_us, vad_frame_us) = measure_dsp_frame_us();
    let (vad_end_ms, vad_end_overhead_ms) = measure_vad_end_ms();
    let (barge_vad_ms, barge_flush_us) = measure_barge_in_stop();
    let (first_chunk_chars, synth_first_frame_us) = measure_chunker_ttfa_and_synth();
    println!(
        "{{\"dsp_16ms_block_median_us\":{dsp_med_us:.2},\"dsp_16ms_block_p95_us\":{dsp_p95_us:.2},\"vad_frame_median_us\":{vad_frame_us:.2},\"vad_end_silence_ms\":{vad_end_ms},\"vad_end_overhead_ms\":{vad_end_overhead_ms:.4},\"barge_in_vad_ms\":{barge_vad_ms},\"barge_in_buffer_halt_median_us\":{barge_flush_us:.2},\"first_chunk_chars\":{first_chunk_chars},\"synthetic_tts_first_frame_median_us\":{synth_first_frame_us:.2}}}"
    );
    assert!(
        first_chunk_chars <= 45,
        "first chunk took {first_chunk_chars} chars"
    );
    assert!(
        barge_flush_us < 1_000.0,
        "buffer halt took {barge_flush_us} us"
    );
}
