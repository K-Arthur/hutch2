//! Mid-session audio device disconnect and default-device-change recovery.

use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex};
use std::thread;

use crate::audio::{AudioStreamError, InputBlock, PlaybackNotice};
use crate::host::shared::lock;
use crate::host::{HostInput, Pipeline};
use crate::protocol::HostKind;

impl Pipeline {
    /// Handle an asynchronous audio callback error. Flushes queued audio and
    /// tries one automatic stream reopen (following the system default when no
    /// specific device was pinned); fails closed if reopening fails.
    pub(super) fn handle_device_error(&mut self, event: AudioStreamError) {
        if self.session_id.is_none() || self.shared.stop.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        self.flush_audio();
        let result = if event.is_input {
            self.reopen_input()
        } else {
            self.reopen_output()
        };
        if let Err(error) = result {
            self.emitter.emit(
                self.shared.epoch(),
                HostKind::Error {
                    code: "voice_device_disconnected".to_string(),
                    message: error,
                    recoverable: false,
                },
            );
            self.teardown();
        }
    }

    fn reopen_input(&mut self) -> Result<(), String> {
        let Some(audio) = self.audio.as_mut() else {
            return Err("audio backend is unavailable".to_string());
        };
        audio.stop_input();
        let (input_tx, input_rx) = sync_channel::<InputBlock>(32);
        let requested = self.requested_device_in.clone();
        let reopened = match audio.start_input(requested.as_deref(), input_tx.clone()) {
            Ok(value) => Ok(value),
            Err(error) if requested.is_none() => Err(error),
            Err(error) => return Err(error.message),
        };
        let (device_in, _) = reopened.map_err(|error| error.message)?;
        self.device_in = Some(device_in);
        self.input_tx = Some(input_tx);
        if let Some(worker_tx) = &self.input_forward_tx {
            let forward = worker_tx.clone();
            thread::spawn(move || {
                while let Ok(block) = input_rx.recv() {
                    if forward.send(block).is_err() {
                        break;
                    }
                }
            });
        }
        Ok(())
    }

    fn reopen_output(&mut self) -> Result<(), String> {
        let Some(audio) = self.audio.as_mut() else {
            return Err("audio backend is unavailable".to_string());
        };
        let Some(queue) = self.queue.as_ref().map(Arc::clone) else {
            return Err("playback queue is unavailable".to_string());
        };
        audio.stop_output();
        let (notice_tx, notice_rx) = sync_channel::<PlaybackNotice>(64);
        let requested = self.requested_device_out.clone();
        let (device_out, out_rate, new_render) = audio
            .start_output(requested.as_deref(), queue, notice_tx)
            .map_err(|error| error.message)?;
        let notice_out = self.out_tx.clone();
        thread::spawn(move || {
            while let Ok(notice) = notice_rx.recv() {
                if notice_out.send(HostInput::Playback(notice)).is_err() {
                    break;
                }
            }
        });
        self.device_out = Some(device_out);
        self.output_rate = out_rate;
        if let Some(slot) = &self.render_slot {
            *lock(slot) = Arc::clone(&new_render);
        }
        self.render = Some(new_render);
        Ok(())
    }
}

pub(super) type SharedRenderSlot = Arc<Mutex<Arc<Mutex<crate::audio::RenderTap>>>>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{AudioError, AudioIo, DeviceList, PlaybackQueue, RenderTap};
    use crate::host::Emitter;
    use crate::host::shared::SharedState;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::mpsc;

    struct MockIo {
        fail_reopen: Arc<AtomicBool>,
        input_starts: Arc<AtomicUsize>,
    }

    impl AudioIo for MockIo {
        fn list_devices(&self) -> Result<DeviceList, AudioError> {
            Ok(DeviceList::default())
        }
        fn start_input(
            &mut self,
            _device: Option<&str>,
            _sink: mpsc::SyncSender<InputBlock>,
        ) -> Result<(String, u32), AudioError> {
            self.input_starts.fetch_add(1, Ordering::SeqCst);
            if self.fail_reopen.load(Ordering::SeqCst) {
                return Err(AudioError::new("voice_device_unavailable", "mic unplugged"));
            }
            Ok(("new-default-mic".to_string(), 48_000))
        }
        fn start_output(
            &mut self,
            _device: Option<&str>,
            _queue: Arc<PlaybackQueue>,
            _notices: mpsc::SyncSender<PlaybackNotice>,
        ) -> Result<(String, u32, Arc<Mutex<RenderTap>>), AudioError> {
            Ok((
                "default-out".to_string(),
                48_000,
                Arc::new(Mutex::new(RenderTap::new(48_000))),
            ))
        }
        fn stop_input(&mut self) {}
        fn stop_output(&mut self) {}
    }

    fn pipeline_with_mock(fail_reopen: bool) -> (Pipeline, Arc<AtomicUsize>, Arc<Mutex<Vec<u8>>>) {
        struct Capture(Arc<Mutex<Vec<u8>>>);
        impl std::io::Write for Capture {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                lock(&self.0).extend_from_slice(buf);
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let log = Arc::new(Mutex::new(Vec::new()));
        let starts = Arc::new(AtomicUsize::new(0));
        let (tx, rx) = mpsc::sync_channel(16);
        let mut pipeline = Pipeline::new(
            std::env::temp_dir(),
            Emitter::new(Box::new(Capture(Arc::clone(&log)))),
            true,
            tx,
            rx,
        );
        pipeline.session_id = Some("s-rec".to_string());
        pipeline.shared = Arc::new(SharedState::new(1));
        pipeline.queue = Some(Arc::new(PlaybackQueue::new(1_024)));
        pipeline.audio = Some(Box::new(MockIo {
            fail_reopen: Arc::new(AtomicBool::new(fail_reopen)),
            input_starts: Arc::clone(&starts),
        }));
        (pipeline, starts, log)
    }

    #[test]
    fn device_change_reopens_input_without_dropping_session() {
        let (mut pipeline, starts, log) = pipeline_with_mock(false);
        pipeline.handle_device_error(AudioStreamError {
            is_input: true,
            error: AudioError::new("voice_device_disconnected", "default changed"),
        });
        assert_eq!(starts.load(Ordering::SeqCst), 1);
        assert_eq!(pipeline.device_in.as_deref(), Some("new-default-mic"));
        assert!(pipeline.session_id.is_some());
        assert!(lock(&log).is_empty());
    }

    #[test]
    fn unrecoverable_unplug_emits_error_and_tears_down() {
        let (mut pipeline, starts, log) = pipeline_with_mock(true);
        pipeline.handle_device_error(AudioStreamError {
            is_input: true,
            error: AudioError::new("voice_device_disconnected", "unplugged"),
        });
        assert_eq!(starts.load(Ordering::SeqCst), 1);
        assert!(pipeline.session_id.is_none());
        let text = String::from_utf8(lock(&log).clone()).expect("utf8");
        assert!(text.contains("voice_device_disconnected"), "{text}");
    }
}
