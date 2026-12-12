#[derive(Clone, Debug)]
pub struct MemorySample {
    pub rss_kb: u64,
    pub pss_kb: u64,
    pub swap_kb: u64,
    pub process_count: usize,
}

#[cfg(target_os = "linux")]
pub fn sample(pid: u32) -> Option<MemorySample> {
    let processes = process_tree(pid);
    if processes.is_empty() {
        return None;
    }
    let mut sample = MemorySample {
        rss_kb: 0,
        pss_kb: 0,
        swap_kb: 0,
        process_count: processes.len(),
    };
    for process in processes {
        let status = std::fs::read_to_string(format!("/proc/{process}/status")).ok()?;
        for line in status.lines() {
            if let Some(value) = line.strip_prefix("VmRSS:") {
                sample.rss_kb += parse_kb(value);
            } else if let Some(value) = line.strip_prefix("VmSwap:") {
                sample.swap_kb += parse_kb(value);
            }
        }
        if let Ok(rollup) = std::fs::read_to_string(format!("/proc/{process}/smaps_rollup")) {
            for line in rollup.lines() {
                if let Some(value) = line.strip_prefix("Pss:") {
                    sample.pss_kb += parse_kb(value);
                }
            }
        }
    }
    Some(sample)
}

#[cfg(not(target_os = "linux"))]
pub fn sample(_pid: u32) -> Option<MemorySample> {
    None
}

#[cfg(target_os = "linux")]
fn process_tree(root: u32) -> Vec<u32> {
    let mut seen = Vec::new();
    let mut stack = vec![root];
    while let Some(pid) = stack.pop() {
        if seen.contains(&pid) {
            continue;
        }
        seen.push(pid);
        stack.extend(children(pid));
    }
    seen
}

#[cfg(target_os = "linux")]
fn children(pid: u32) -> Vec<u32> {
    let mut found = Vec::new();
    let Ok(tasks) = std::fs::read_dir(format!("/proc/{pid}/task")) else {
        return found;
    };
    for task in tasks.flatten() {
        let Ok(text) = std::fs::read_to_string(task.path().join("children")) else {
            continue;
        };
        for value in text.split_whitespace() {
            if let Ok(child) = value.parse() {
                found.push(child);
            }
        }
    }
    found
}

#[cfg(target_os = "linux")]
fn parse_kb(value: &str) -> u64 {
    value
        .split_whitespace()
        .next()
        .and_then(|first| first.parse().ok())
        .unwrap_or(0)
}
