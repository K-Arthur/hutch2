pub const PRESENCE_FRAME_MS: u64 = 120;
pub const CURSOR_BLINK_MS: u64 = 530;
pub const APPROVAL_PULSE_CYCLE_MS: u64 = 400;
pub const APPROVAL_PULSE_TOTAL_MS: u64 = 800;
pub const PERF_STREAM_CHUNK_MS: u64 = 120;

const PRESENCE_CYCLE: [char; 4] = ['\u{25cf}', '\u{25d0}', '\u{25d1}', '\u{25d2}'];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DensityPreference {
    #[default]
    Auto,
    Full,
    Compact,
}

pub fn parse_bool_signal(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "on" | "yes" => Some(true),
        "0" | "false" | "off" | "no" => Some(false),
        _ => None,
    }
}

pub fn detect_reduced_motion() -> bool {
    if let Some(value) = std::env::var_os("HUTCH_TUI_REDUCED_MOTION")
        && let Some(parsed) = parse_bool_signal(&value.to_string_lossy())
    {
        return parsed;
    }
    os_reduced_motion()
}

#[cfg(target_os = "macos")]
fn os_reduced_motion() -> bool {
    command_output(
        "defaults",
        &["read", "com.apple.universalaccess", "reduceMotion"],
    )
    .is_some_and(|text| text.trim() == "1")
}

#[cfg(target_os = "linux")]
fn os_reduced_motion() -> bool {
    command_output(
        "gsettings",
        &["get", "org.gnome.desktop.interface", "enable-animations"],
    )
    .is_some_and(|text| text.trim() == "false")
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn os_reduced_motion() -> bool {
    false
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn command_output(program: &str, args: &[&str]) -> Option<String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + Duration::from_millis(150);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                let mut text = String::new();
                if let Some(mut stdout) = child.stdout.take() {
                    let _ = stdout.read_to_string(&mut text);
                }
                return Some(text);
            }
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(_) => return None,
        }
    }
}

pub fn presence_cycle_char(unicode: bool, motion_on: bool, now_ms: u64) -> Option<char> {
    if !motion_on || !unicode {
        return None;
    }
    let frame = ((now_ms / PRESENCE_FRAME_MS) % 4) as usize;
    Some(PRESENCE_CYCLE[frame])
}

pub fn cursor_visible(motion_on: bool, now_ms: u64) -> bool {
    if !motion_on {
        return true;
    }
    (now_ms / CURSOR_BLINK_MS).is_multiple_of(2)
}

pub fn approval_pulse_active(motion_on: bool, now_ms: u64, parked_at_ms: u64) -> bool {
    if !motion_on || now_ms < parked_at_ms {
        return false;
    }
    let elapsed = now_ms - parked_at_ms;
    if elapsed >= APPROVAL_PULSE_TOTAL_MS {
        return false;
    }
    (elapsed % APPROVAL_PULSE_CYCLE_MS) < (APPROVAL_PULSE_CYCLE_MS / 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presence_cycle_and_cursor_follow_the_timing_constants() {
        assert_eq!(presence_cycle_char(true, true, 0), Some('\u{25cf}'));
        assert_eq!(presence_cycle_char(true, true, 120), Some('\u{25d0}'));
        assert_eq!(presence_cycle_char(true, true, 360), Some('\u{25d2}'));
        assert_eq!(presence_cycle_char(true, true, 480), Some('\u{25cf}'));
        assert_eq!(presence_cycle_char(true, false, 120), None);
        assert_eq!(presence_cycle_char(false, true, 120), None);
        assert!(cursor_visible(true, 0));
        assert!(!cursor_visible(true, 530));
        assert!(cursor_visible(false, 530));
    }

    #[test]
    fn approval_attention_pulses_twice_then_rests() {
        assert!(approval_pulse_active(true, 0, 0));
        assert!(!approval_pulse_active(true, 200, 0));
        assert!(approval_pulse_active(true, 400, 0));
        assert!(!approval_pulse_active(true, 600, 0));
        assert!(!approval_pulse_active(true, 800, 0));
        assert!(!approval_pulse_active(true, 1200, 0));
        assert!(!approval_pulse_active(false, 0, 0));
    }

    #[test]
    fn bool_signal_parses_common_forms() {
        assert_eq!(parse_bool_signal("1"), Some(true));
        assert_eq!(parse_bool_signal("ON"), Some(true));
        assert_eq!(parse_bool_signal("false"), Some(false));
        assert_eq!(parse_bool_signal("maybe"), None);
    }
}
