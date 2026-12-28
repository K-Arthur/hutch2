//! The starter AI the quick start downloads: the one Ollama model that suits
//! this computer's memory, chosen so a first-time user makes no model choice.

use serde_json::{Value, json};

/// Computers sold with 8 GB report a little less (the system keeps some), so
/// 7 GiB and up gets the larger starter model.
const LARGER_STARTER_BYTES: u64 = 7 * 1024 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Starter {
    pub model: &'static str,
    pub name: &'static str,
    /// Why this model: `enough_memory`, `small_memory` or `memory_unknown`.
    pub reason: &'static str,
}

pub fn choose(memory_bytes: Option<u64>) -> Starter {
    match memory_bytes {
        Some(bytes) if bytes >= LARGER_STARTER_BYTES => Starter {
            model: "qwen3:4b",
            name: "Qwen3 4B",
            reason: "enough_memory",
        },
        Some(_) => Starter {
            model: "qwen3:1.7b",
            name: "Qwen3 1.7B",
            reason: "small_memory",
        },
        None => Starter {
            model: "qwen3:1.7b",
            name: "Qwen3 1.7B",
            reason: "memory_unknown",
        },
    }
}

pub fn describe() -> Value {
    let memory = memory_bytes();
    let starter = choose(memory);
    json!({
        "model": starter.model,
        "name": starter.name,
        "reason": starter.reason,
        "memory_gb": memory.map(|bytes| bytes / (1024 * 1024 * 1024)),
    })
}

/// Total physical memory, read the way each system reports it. `None` when
/// the system does not answer; the caller then picks the smaller model and
/// says so.
pub fn memory_bytes() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let text = std::fs::read_to_string("/proc/meminfo").ok()?;
        parse_meminfo(&text)
    }
    #[cfg(target_os = "windows")]
    {
        let output = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "(Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory",
            ])
            .output()
            .ok()?;
        parse_number(&String::from_utf8_lossy(&output.stdout))
    }
    #[cfg(target_os = "macos")]
    {
        let output = std::process::Command::new("sysctl")
            .args(["-n", "hw.memsize"])
            .output()
            .ok()?;
        parse_number(&String::from_utf8_lossy(&output.stdout))
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        None
    }
}

#[cfg(any(target_os = "linux", test))]
fn parse_meminfo(text: &str) -> Option<u64> {
    let line = text.lines().find(|line| line.starts_with("MemTotal:"))?;
    let kib: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kib * 1024)
}

#[cfg(any(target_os = "windows", target_os = "macos", test))]
fn parse_number(text: &str) -> Option<u64> {
    text.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_starter_follows_the_computers_memory() {
        let gib = 1024 * 1024 * 1024;
        assert_eq!(choose(Some(16 * gib)).model, "qwen3:4b");
        assert_eq!(choose(Some(7 * gib + gib / 2)).model, "qwen3:4b");
        assert_eq!(choose(Some(6 * gib)).model, "qwen3:1.7b");
        assert_eq!(choose(Some(6 * gib)).reason, "small_memory");
        assert_eq!(choose(None).model, "qwen3:1.7b");
        assert_eq!(choose(None).reason, "memory_unknown");
    }

    #[test]
    fn memory_is_read_from_each_systems_report() {
        let meminfo = "MemTotal:       16303420 kB\nMemFree:         1234 kB\n";
        assert_eq!(parse_meminfo(meminfo), Some(16_303_420 * 1024));
        assert_eq!(parse_meminfo("MemFree: 1 kB\n"), None);
        assert_eq!(parse_number("17179869184\r\n"), Some(17_179_869_184));
        assert_eq!(parse_number("not a number"), None);
    }
}
