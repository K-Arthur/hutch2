//! Canonical voice session state machine shared by the daemon routes and the
//! host event handler. Pure and synchronous so every transition is testable.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceState {
    Idle,
    Listening,
    Thinking,
    Speaking,
    Interrupted,
    Error,
}

impl VoiceState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Listening => "listening",
            Self::Thinking => "thinking",
            Self::Speaking => "speaking",
            Self::Interrupted => "interrupted",
            Self::Error => "error",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceErrorInfo {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransitionError {
    Invalid {
        from: VoiceState,
        action: &'static str,
    },
    StaleEpoch {
        expected: u64,
        got: u64,
    },
    EmptyText,
}

impl std::fmt::Display for TransitionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid { from, action } => {
                write!(formatter, "cannot {action} from state {}", from.as_str())
            }
            Self::StaleEpoch { expected, got } => {
                write!(formatter, "stale epoch {got}, expected {expected}")
            }
            Self::EmptyText => write!(formatter, "transcript text is empty"),
        }
    }
}

impl std::error::Error for TransitionError {}

#[derive(Debug, Clone)]
pub struct VoiceStateMachine {
    state: VoiceState,
    detail: String,
    epoch: u64,
    error: Option<VoiceErrorInfo>,
}

impl Default for VoiceStateMachine {
    fn default() -> Self {
        Self::new()
    }
}

impl VoiceStateMachine {
    pub fn new() -> Self {
        Self {
            state: VoiceState::Idle,
            detail: "idle".to_string(),
            epoch: 0,
            error: None,
        }
    }

    pub fn state(&self) -> VoiceState {
        self.state
    }

    pub fn detail(&self) -> &str {
        &self.detail
    }

    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    pub fn error(&self) -> Option<&VoiceErrorInfo> {
        self.error.as_ref()
    }

    pub fn set_detail(&mut self, detail: impl Into<String>) {
        if self.state != VoiceState::Error {
            self.detail = detail.into();
        }
    }

    pub fn start_session(&mut self) -> Result<u64, TransitionError> {
        if !matches!(self.state, VoiceState::Idle | VoiceState::Error) {
            return Err(TransitionError::Invalid {
                from: self.state,
                action: "start a session",
            });
        }
        self.epoch += 1;
        self.state = VoiceState::Listening;
        self.detail = "warming".to_string();
        self.error = None;
        Ok(self.epoch)
    }

    pub fn session_ready(&mut self) {
        if self.state == VoiceState::Listening {
            self.detail = "listening".to_string();
        }
    }

    pub fn on_final_transcript(&mut self, epoch: u64, text: &str) -> Result<(), TransitionError> {
        self.check_epoch(epoch)?;
        if text.trim().is_empty() {
            return Err(TransitionError::EmptyText);
        }
        self.require(VoiceState::Listening, "start a turn")?;
        self.state = VoiceState::Thinking;
        self.detail = "awaiting_model".to_string();
        Ok(())
    }

    pub fn on_first_audio(&mut self, epoch: u64) -> Result<(), TransitionError> {
        self.check_epoch(epoch)?;
        match self.state {
            VoiceState::Thinking => {
                self.state = VoiceState::Speaking;
                self.detail = "speaking".to_string();
                Ok(())
            }
            VoiceState::Speaking => Ok(()),
            from => Err(TransitionError::Invalid {
                from,
                action: "begin playback",
            }),
        }
    }

    pub fn on_tts_finished(&mut self, epoch: u64) -> Result<(), TransitionError> {
        self.check_epoch(epoch)?;
        self.require(VoiceState::Speaking, "finish playback")?;
        self.state = VoiceState::Listening;
        self.detail = "listening".to_string();
        Ok(())
    }

    pub fn on_barge_in(&mut self, new_epoch: u64) -> Result<(), TransitionError> {
        if new_epoch <= self.epoch {
            return Err(TransitionError::StaleEpoch {
                expected: self.epoch + 1,
                got: new_epoch,
            });
        }
        self.require(VoiceState::Speaking, "barge in")?;
        self.epoch = new_epoch;
        self.state = VoiceState::Interrupted;
        self.detail = "cancelling".to_string();
        Ok(())
    }

    pub fn on_interrupt(&mut self, new_epoch: u64) -> Result<(), TransitionError> {
        if new_epoch <= self.epoch {
            return Err(TransitionError::StaleEpoch {
                expected: self.epoch + 1,
                got: new_epoch,
            });
        }
        if matches!(self.state, VoiceState::Idle | VoiceState::Error) {
            return Err(TransitionError::Invalid {
                from: self.state,
                action: "interrupt",
            });
        }
        self.epoch = new_epoch;
        if self.state != VoiceState::Listening {
            self.state = VoiceState::Interrupted;
            self.detail = "cancelling".to_string();
        }
        Ok(())
    }

    pub fn on_cancelled(&mut self, epoch: u64) -> Result<(), TransitionError> {
        self.check_epoch(epoch)?;
        match self.state {
            VoiceState::Interrupted => {
                self.state = VoiceState::Listening;
                self.detail = "listening".to_string();
                Ok(())
            }
            VoiceState::Thinking | VoiceState::Listening => Ok(()),
            from => Err(TransitionError::Invalid {
                from,
                action: "complete cancellation",
            }),
        }
    }

    pub fn on_run_ended_without_speech(&mut self, epoch: u64) -> Result<(), TransitionError> {
        self.check_epoch(epoch)?;
        self.require(VoiceState::Thinking, "end a silent turn")?;
        self.state = VoiceState::Listening;
        self.detail = "listening".to_string();
        Ok(())
    }

    pub fn on_error(&mut self, code: impl Into<String>, message: impl Into<String>) {
        self.state = VoiceState::Error;
        self.detail = "error".to_string();
        self.error = Some(VoiceErrorInfo {
            code: code.into(),
            message: message.into(),
        });
    }

    pub fn on_stop(&mut self) {
        self.state = VoiceState::Idle;
        self.detail = "idle".to_string();
        self.error = None;
    }

    fn check_epoch(&self, epoch: u64) -> Result<(), TransitionError> {
        if epoch != self.epoch {
            return Err(TransitionError::StaleEpoch {
                expected: self.epoch,
                got: epoch,
            });
        }
        Ok(())
    }

    fn require(&self, expected: VoiceState, action: &'static str) -> Result<(), TransitionError> {
        if self.state != expected {
            return Err(TransitionError::Invalid {
                from: self.state,
                action,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn started() -> VoiceStateMachine {
        let mut machine = VoiceStateMachine::new();
        let epoch = machine.start_session().expect("start");
        assert_eq!(epoch, 1);
        machine.session_ready();
        machine
    }

    #[test]
    fn happy_path_listening_thinking_speaking_listening() {
        let mut machine = started();
        assert_eq!(machine.state(), VoiceState::Listening);
        machine.on_final_transcript(1, "hello").expect("final");
        assert_eq!(machine.state(), VoiceState::Thinking);
        machine.on_first_audio(1).expect("audio");
        assert_eq!(machine.state(), VoiceState::Speaking);
        machine.on_tts_finished(1).expect("done");
        assert_eq!(machine.state(), VoiceState::Listening);
    }

    #[test]
    fn empty_or_stale_transcripts_are_rejected() {
        let mut machine = started();
        assert_eq!(
            machine.on_final_transcript(1, "   "),
            Err(TransitionError::EmptyText)
        );
        assert!(matches!(
            machine.on_final_transcript(2, "hello"),
            Err(TransitionError::StaleEpoch { .. })
        ));
        assert_eq!(machine.state(), VoiceState::Listening);
    }

    #[test]
    fn invalid_transitions_are_rejected() {
        let mut machine = VoiceStateMachine::new();
        assert!(matches!(
            machine.on_first_audio(0),
            Err(TransitionError::Invalid { .. })
        ));
        assert!(matches!(
            machine.on_tts_finished(0),
            Err(TransitionError::Invalid { .. })
        ));
        assert!(matches!(machine.start_session().map(|_| ()), Ok(())));
        assert!(matches!(
            machine.start_session(),
            Err(TransitionError::Invalid { .. })
        ));
    }

    #[test]
    fn barge_in_requires_speaking_and_advances_epoch() {
        let mut machine = started();
        machine.on_final_transcript(1, "hello").expect("final");
        assert!(matches!(
            machine.on_barge_in(2),
            Err(TransitionError::Invalid { .. })
        ));
        machine.on_first_audio(1).expect("audio");
        assert!(matches!(
            machine.on_barge_in(1),
            Err(TransitionError::StaleEpoch { .. })
        ));
        machine.on_barge_in(2).expect("barge");
        assert_eq!(machine.state(), VoiceState::Interrupted);
        assert_eq!(machine.epoch(), 2);
        assert!(machine.on_cancelled(1).is_err());
        machine.on_cancelled(2).expect("cancel");
        assert_eq!(machine.state(), VoiceState::Listening);
        machine.on_final_transcript(2, "wait").expect("second turn");
    }

    #[test]
    fn manual_interrupt_from_listening_just_bumps_epoch() {
        let mut machine = started();
        machine.on_interrupt(2).expect("interrupt");
        assert_eq!(machine.state(), VoiceState::Listening);
        assert_eq!(machine.epoch(), 2);
    }

    #[test]
    fn run_without_speech_returns_to_listening() {
        let mut machine = started();
        machine.on_final_transcript(1, "hello").expect("final");
        machine.on_run_ended_without_speech(1).expect("silent");
        assert_eq!(machine.state(), VoiceState::Listening);
    }

    #[test]
    fn error_and_stop_reset_state() {
        let mut machine = started();
        machine.on_error("voice_model_missing", "missing");
        assert_eq!(machine.state(), VoiceState::Error);
        assert_eq!(
            machine.error().map(|error| error.code.as_str()),
            Some("voice_model_missing")
        );
        machine.on_stop();
        assert_eq!(machine.state(), VoiceState::Idle);
        assert!(machine.error().is_none());
        machine.start_session().expect("restart");
    }
}
