//! Real audio device backend backed by upstream `cpal`.

use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample, StreamConfig};

use super::{
    AudioDeviceInfo, AudioError, AudioIo, AudioStreamError, DeviceList, InputBlock, PlaybackNotice,
    PlaybackQueue, RenderTap, lock,
};

#[derive(Default)]
pub struct CpalAudioIo {
    input: Option<cpal::Stream>,
    output: Option<cpal::Stream>,
    error_sink: Option<SyncSender<AudioStreamError>>,
}

impl CpalAudioIo {
    pub fn new() -> Self {
        Self::default()
    }
}

impl AudioIo for CpalAudioIo {
    fn list_devices(&self) -> Result<DeviceList, AudioError> {
        list_devices()
    }

    fn set_error_sink(&mut self, sink: Option<SyncSender<AudioStreamError>>) {
        self.error_sink = sink;
    }

    fn start_input(
        &mut self,
        device_id: Option<&str>,
        sink: SyncSender<InputBlock>,
    ) -> Result<(String, u32), AudioError> {
        let host = cpal::default_host();
        let (device, default_id) = select_device(&host, device_id, true)?;
        let supported = device
            .default_input_config()
            .map_err(|error| AudioError::new("voice_device_unavailable", error.to_string()))?;
        let rate = supported.sample_rate();
        let channels = supported.channels() as usize;
        let config: StreamConfig = supported.into();
        let format = supported.sample_format();
        let errors = self.error_sink.clone();
        let stream = match format {
            SampleFormat::F32 => build_input::<f32>(&device, &config, channels, rate, sink, errors),
            SampleFormat::I16 => build_input::<i16>(&device, &config, channels, rate, sink, errors),
            SampleFormat::U16 => build_input::<u16>(&device, &config, channels, rate, sink, errors),
            other => Err(AudioError::new(
                "voice_device_unsupported",
                format!("unsupported sample format {other:?}"),
            )),
        }?;
        stream
            .play()
            .map_err(|error| AudioError::new("voice_device_unavailable", error.to_string()))?;
        self.input = Some(stream);
        Ok((default_id, rate))
    }

    fn start_output(
        &mut self,
        device_id: Option<&str>,
        queue: Arc<PlaybackQueue>,
        notices: SyncSender<PlaybackNotice>,
    ) -> Result<(String, u32, Arc<Mutex<RenderTap>>), AudioError> {
        let host = cpal::default_host();
        let (device, id) = select_device(&host, device_id, false)?;
        let supported = device
            .default_output_config()
            .map_err(|error| AudioError::new("voice_device_unavailable", error.to_string()))?;
        let rate = supported.sample_rate();
        let channels = supported.channels() as usize;
        let config: StreamConfig = supported.into();
        let format = supported.sample_format();
        let render = Arc::new(Mutex::new(RenderTap::new(rate)));
        let errors = self.error_sink.clone();
        let stream = match format {
            SampleFormat::F32 => build_output::<f32>(
                &device,
                &config,
                channels,
                queue,
                Arc::clone(&render),
                notices,
                errors,
            ),
            SampleFormat::I16 => build_output::<i16>(
                &device,
                &config,
                channels,
                queue,
                Arc::clone(&render),
                notices,
                errors,
            ),
            SampleFormat::U16 => build_output::<u16>(
                &device,
                &config,
                channels,
                queue,
                Arc::clone(&render),
                notices,
                errors,
            ),
            other => Err(AudioError::new(
                "voice_device_unsupported",
                format!("unsupported sample format {other:?}"),
            )),
        }?;
        stream
            .play()
            .map_err(|error| AudioError::new("voice_device_unavailable", error.to_string()))?;
        self.output = Some(stream);
        Ok((id, rate, render))
    }

    fn stop_input(&mut self) {
        self.input.take();
    }

    fn stop_output(&mut self) {
        self.output.take();
    }
}

fn select_device(
    host: &cpal::Host,
    requested: Option<&str>,
    want_input: bool,
) -> Result<(cpal::Device, String), AudioError> {
    let device = match requested {
        Some(name) if !name.is_empty() => find_device(host, name, want_input).ok_or_else(|| {
            AudioError::new(
                "voice_device_unavailable",
                format!("audio device {name:?} not found"),
            )
        })?,
        _ => {
            let fallback = if want_input {
                host.default_input_device()
            } else {
                host.default_output_device()
            };
            fallback.ok_or_else(|| {
                AudioError::new(
                    "voice_device_unavailable",
                    "no default audio device is available",
                )
            })?
        }
    };
    let id = device
        .id()
        .map(|id| id.to_string())
        .or_else(|_| device.description().map(|desc| desc.name().to_string()))
        .unwrap_or_else(|_| "default".to_string());
    Ok((device, id))
}

fn find_device(host: &cpal::Host, wanted: &str, want_input: bool) -> Option<cpal::Device> {
    let devices = host.devices().ok()?;
    for device in devices {
        if want_input && !device.supports_input() {
            continue;
        }
        if !want_input && !device.supports_output() {
            continue;
        }
        let id = device.id().map(|id| id.to_string()).unwrap_or_default();
        let name = device
            .description()
            .map(|desc| desc.name().to_string())
            .unwrap_or_default();
        if id == wanted || name == wanted {
            return Some(device);
        }
    }
    None
}

pub(super) fn list_devices() -> Result<DeviceList, AudioError> {
    let host = cpal::default_host();
    let default_input = host
        .default_input_device()
        .and_then(|device| device.id().ok())
        .map(|id| id.to_string());
    let default_output = host
        .default_output_device()
        .and_then(|device| device.id().ok())
        .map(|id| id.to_string());
    let mut list = DeviceList {
        default_input: default_input.clone(),
        default_output: default_output.clone(),
        ..Default::default()
    };
    let devices = host
        .devices()
        .map_err(|error| AudioError::new("voice_device_unavailable", error.to_string()))?;
    for device in devices {
        let id = device
            .id()
            .map(|id| id.to_string())
            .unwrap_or_else(|_| "unknown".to_string());
        let name = device
            .description()
            .map(|desc| desc.name().to_string())
            .unwrap_or_else(|_| id.clone());
        if device.supports_input() {
            list.input.push(AudioDeviceInfo {
                id: id.clone(),
                name: name.clone(),
                is_default: default_input.as_deref() == Some(id.as_str()),
            });
        }
        if device.supports_output() {
            list.output.push(AudioDeviceInfo {
                id: id.clone(),
                name,
                is_default: default_output.as_deref() == Some(id.as_str()),
            });
        }
    }
    Ok(list)
}

fn report_stream_error(
    sink: &Option<SyncSender<AudioStreamError>>,
    is_input: bool,
    err: impl std::fmt::Display,
) {
    let message = err.to_string();
    if let Some(sink) = sink
        && sink
            .try_send(AudioStreamError {
                is_input,
                error: AudioError::new("voice_device_disconnected", message.clone()),
            })
            .is_ok()
    {
        return;
    }
    let kind = if is_input { "input" } else { "output" };
    eprintln!("hutch-voice: {kind} stream error: {message}");
}

fn build_input<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    channels: usize,
    rate: u32,
    sink: SyncSender<InputBlock>,
    errors: Option<SyncSender<AudioStreamError>>,
) -> Result<cpal::Stream, AudioError>
where
    T: SizedSample + FromSample<f32>,
    f32: FromSample<T>,
{
    let error = move |err| report_stream_error(&errors, true, err);
    let stream = device
        .build_input_stream::<T, _, _>(
            *config,
            move |data: &[T], _| {
                if data.is_empty() {
                    return;
                }
                let channels = channels.max(1);
                let frames = data.len() / channels;
                let mut mono = Vec::with_capacity(frames);
                for frame in 0..frames {
                    let mut sum = 0.0_f32;
                    for channel in 0..channels {
                        let sample: f32 =
                            <f32 as Sample>::from_sample(data[frame * channels + channel]);
                        sum += sample;
                    }
                    mono.push(sum / channels as f32);
                }
                let _ = sink.try_send(InputBlock {
                    samples: mono,
                    sample_rate: rate,
                });
            },
            error,
            None,
        )
        .map_err(|error| AudioError::new("voice_device_unavailable", error.to_string()))?;
    Ok(stream)
}

fn build_output<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    channels: usize,
    queue: Arc<PlaybackQueue>,
    render: Arc<Mutex<RenderTap>>,
    notices: SyncSender<PlaybackNotice>,
    errors: Option<SyncSender<AudioStreamError>>,
) -> Result<cpal::Stream, AudioError>
where
    T: SizedSample + FromSample<f32>,
{
    let error = move |err| report_stream_error(&errors, false, err);
    let channels = channels.max(1);
    let mut mono = Vec::new();
    let stream = device
        .build_output_stream::<T, _, _>(
            *config,
            move |data: &mut [T], _| {
                let frames = data.len() / channels;
                mono.resize(frames, 0.0);
                if let Some(notice) = queue.pop_mono(&mut mono) {
                    let _ = notices.try_send(PlaybackNotice {
                        at_ms: notice.at_ms,
                        ..notice
                    });
                }
                lock(&render).push_rendered(&mono);
                for frame in 0..frames {
                    let sample = <T as Sample>::from_sample(mono[frame]);
                    for channel in 0..channels {
                        data[frame * channels + channel] = sample;
                    }
                }
            },
            error,
            None,
        )
        .map_err(|error| AudioError::new("voice_device_unavailable", error.to_string()))?;
    Ok(stream)
}
