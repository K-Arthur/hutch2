//! Upstream `sherpa-onnx` 2.0.4 adapters (Apache-2.0).
//!
//! Streaming ASR uses `OnlineRecognizer`; TTS uses `OfflineTts` with the
//! streaming `generate_with_config` callback so barge-in can stop synthesis
//! early. Model files are resolved from the verified `<app-data>/voice/models`
//! layout; missing files fail closed with `voice_model_missing`.

use std::path::Path;
use std::sync::Arc;

use sherpa_onnx::{
    GenerationConfig, OfflineTts, OfflineTtsConfig, OfflineTtsKokoroModelConfig,
    OfflineTtsModelConfig, OnlineModelConfig, OnlineRecognizer, OnlineRecognizerConfig,
    OnlineStream, OnlineTransducerModelConfig,
};

use super::{
    AudioSink, CancelToken, EngineBundle, EngineConfig, EngineError, FinalTranscript,
    PartialTranscript, SpeechRecognizer, SpeechSynthesizer, find_model_file,
};

pub fn load(config: &EngineConfig) -> Result<EngineBundle, EngineError> {
    let asr_dir = config.asr_dir.as_deref().ok_or_else(|| {
        EngineError::new("voice_model_missing", "no ASR model directory configured")
    })?;
    let tts_dir = config.tts_dir.as_deref().ok_or_else(|| {
        EngineError::new("voice_model_missing", "no TTS model directory configured")
    })?;
    let recognizer = SherpaRecognizer::load(asr_dir)?;
    let synthesizer = SherpaSynthesizer::load(tts_dir, config.voice.as_deref())?;
    Ok(EngineBundle {
        engine: "sherpa-onnx 2.0.4".to_string(),
        recognizer: Box::new(recognizer),
        synthesizer: Box::new(synthesizer),
    })
}

pub struct SherpaRecognizer {
    recognizer: OnlineRecognizer,
    stream: OnlineStream,
    last_text: String,
}

impl SherpaRecognizer {
    pub fn load(dir: &Path) -> Result<Self, EngineError> {
        let tokens = find_model_file(dir, |name| name == "tokens.txt")
            .ok_or_else(|| EngineError::new("voice_model_missing", "ASR tokens.txt is missing"))?;
        let encoder = find_model_file(dir, |name| {
            name.starts_with("encoder") && name.ends_with(".onnx")
        });
        let decoder = find_model_file(dir, |name| {
            name.starts_with("decoder") && name.ends_with(".onnx")
        });
        let joiner = find_model_file(dir, |name| {
            name.starts_with("joiner") && name.ends_with(".onnx")
        });
        let (Some(encoder), Some(decoder), Some(joiner)) = (encoder, decoder, joiner) else {
            return Err(EngineError::new(
                "voice_model_missing",
                "streaming transducer encoder/decoder/joiner models are required",
            ));
        };
        let config = OnlineRecognizerConfig {
            model_config: OnlineModelConfig {
                transducer: OnlineTransducerModelConfig {
                    encoder: Some(path_string(&encoder)?),
                    decoder: Some(path_string(&decoder)?),
                    joiner: Some(path_string(&joiner)?),
                },
                tokens: Some(path_string(&tokens)?),
                num_threads: inference_threads(),
                provider: Some("cpu".to_string()),
                ..Default::default()
            },
            enable_endpoint: true,
            rule1_min_trailing_silence: 2.4,
            rule2_min_trailing_silence: 0.8,
            rule3_min_utterance_length: 20.0,
            decoding_method: Some("greedy_search".to_string()),
            ..Default::default()
        };
        let recognizer = OnlineRecognizer::create(&config).ok_or_else(|| {
            EngineError::new(
                "voice_model_invalid",
                "sherpa-onnx could not load the ASR model",
            )
        })?;
        let stream = recognizer.create_stream();
        warm_up(&recognizer, &stream);
        Ok(Self {
            recognizer,
            stream,
            last_text: String::new(),
        })
    }
}

fn warm_up(recognizer: &OnlineRecognizer, stream: &OnlineStream) {
    let silence = [0.0_f32; crate::vad::FRAME_SAMPLES];
    stream.accept_waveform(16_000, &silence);
    while recognizer.is_ready(stream) {
        recognizer.decode(stream);
    }
    recognizer.reset(stream);
}

fn inference_threads() -> i32 {
    if let Some(threads) = std::env::var("HUTCH_VOICE_THREADS")
        .ok()
        .and_then(|value| value.trim().parse::<i32>().ok())
    {
        return threads.clamp(1, 8);
    }
    std::thread::available_parallelism()
        .map(|n| (n.get() / 2).clamp(1, 4) as i32)
        .unwrap_or(2)
}

impl SpeechRecognizer for SherpaRecognizer {
    fn name(&self) -> &'static str {
        "sherpa-onnx-online"
    }

    fn reset(&mut self) {
        self.recognizer.reset(&self.stream);
        self.last_text.clear();
    }

    fn accept(&mut self, samples_16k: &[f32]) -> Result<Option<PartialTranscript>, EngineError> {
        if samples_16k.is_empty() {
            return Ok(None);
        }
        self.stream.accept_waveform(16_000, samples_16k);
        while self.recognizer.is_ready(&self.stream) {
            self.recognizer.decode(&self.stream);
        }
        let text = self
            .recognizer
            .get_result(&self.stream)
            .map(|result| result.text.trim().to_string())
            .unwrap_or_default();
        if text.is_empty() || text == self.last_text {
            return Ok(None);
        }
        self.last_text = text.clone();
        Ok(Some(PartialTranscript {
            text,
            stability: 0.5,
        }))
    }

    fn endpoint(&self) -> bool {
        self.recognizer.is_endpoint(&self.stream)
    }

    fn finalize(&mut self) -> Result<Option<FinalTranscript>, EngineError> {
        self.stream.input_finished();
        while self.recognizer.is_ready(&self.stream) {
            self.recognizer.decode(&self.stream);
        }
        let text = self
            .recognizer
            .get_result(&self.stream)
            .map(|result| result.text.trim().to_string())
            .unwrap_or_default();
        self.recognizer.reset(&self.stream);
        self.last_text.clear();
        if text.is_empty() {
            Ok(None)
        } else {
            Ok(Some(FinalTranscript {
                text,
                confidence: 0.8,
            }))
        }
    }
}

pub struct SherpaSynthesizer {
    tts: OfflineTts,
    sample_rate: u32,
    speaker: i32,
}

impl SherpaSynthesizer {
    pub fn load(dir: &Path, voice: Option<&str>) -> Result<Self, EngineError> {
        let model = find_model_file(dir, |name| name.ends_with(".onnx"))
            .ok_or_else(|| EngineError::new("voice_model_missing", "TTS model.onnx is missing"))?;
        let voices = find_model_file(dir, |name| name == "voices.bin")
            .or_else(|| find_model_file(dir, |name| name == "voices.txt"))
            .ok_or_else(|| EngineError::new("voice_model_missing", "TTS voices file is missing"))?;
        let tokens = find_model_file(dir, |name| name == "tokens.txt")
            .ok_or_else(|| EngineError::new("voice_model_missing", "TTS tokens.txt is missing"))?;
        let lexicon = find_model_file(dir, |name| {
            name.starts_with("lexicon") && name.ends_with(".txt")
        });
        let config = OfflineTtsConfig {
            model: OfflineTtsModelConfig {
                kokoro: OfflineTtsKokoroModelConfig {
                    model: Some(path_string(&model)?),
                    voices: Some(path_string(&voices)?),
                    tokens: Some(path_string(&tokens)?),
                    lexicon: lexicon.as_deref().map(path_string).transpose()?,
                    lang: Some("en-us".to_string()),
                    ..Default::default()
                },
                num_threads: inference_threads(),
                provider: Some("cpu".to_string()),
                ..Default::default()
            },
            ..Default::default()
        };
        let tts = OfflineTts::create(&config).ok_or_else(|| {
            EngineError::new(
                "voice_model_invalid",
                "sherpa-onnx could not load the TTS model",
            )
        })?;
        let sample_rate = u32::try_from(tts.sample_rate()).unwrap_or(24_000);
        let speakers = tts.num_speakers();
        let speaker = speaker_for(voice, speakers);
        Ok(Self {
            tts,
            sample_rate,
            speaker,
        })
    }
}

fn speaker_for(voice: Option<&str>, speakers: i32) -> i32 {
    let Some(voice) = voice else {
        return 0;
    };
    match voice.parse::<i32>() {
        Ok(index) if index >= 0 && index < speakers => index,
        _ => 0,
    }
}

fn path_string(path: &Path) -> Result<String, EngineError> {
    path.to_str()
        .map(str::to_string)
        .ok_or_else(|| EngineError::new("voice_model_invalid", "model path is not UTF-8"))
}

impl SpeechSynthesizer for SherpaSynthesizer {
    fn name(&self) -> &'static str {
        "sherpa-onnx-kokoro"
    }

    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    fn synthesize(
        &mut self,
        text: &str,
        cancel: CancelToken,
        on_audio: AudioSink,
    ) -> Result<(), EngineError> {
        let config = GenerationConfig {
            sid: self.speaker,
            ..Default::default()
        };
        let flag = cancel.clone();
        let sink: AudioSink = on_audio;
        let callback_sink = Arc::clone(&sink);
        let audio = self.tts.generate_with_config(
            text,
            &config,
            Some(move |chunk: &[f32], _progress: f32| -> bool {
                if flag.is_cancelled() {
                    return false;
                }
                if !chunk.is_empty() {
                    callback_sink(chunk);
                }
                !flag.is_cancelled()
            }),
        );
        if audio.is_none() && !cancel.is_cancelled() {
            return Err(EngineError::new(
                "voice_tts_failed",
                "sherpa-onnx returned no audio for the text",
            ));
        }
        Ok(())
    }
}
