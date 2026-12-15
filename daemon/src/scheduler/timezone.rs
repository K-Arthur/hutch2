use std::collections::BTreeSet;
use std::path::PathBuf;

use super::clock::{civil_from_days, days_from_civil, local_epoch};
use super::posix::{self, PosixTz};

const MAGIC: &[u8; 4] = b"TZif";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalMoment {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub offset_seconds: i32,
}

impl LocalMoment {
    pub fn wall_clock(&self) -> String {
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }

    pub fn parts(&self) -> [i64; 6] {
        [
            self.year,
            i64::from(self.month),
            i64::from(self.day),
            i64::from(self.hour),
            i64::from(self.minute),
            i64::from(self.second),
        ]
    }
}

#[derive(Clone, Copy, Debug)]
struct LocalType {
    offset: i32,
    is_dst: bool,
}

#[derive(Clone, Debug)]
pub struct Timezone {
    name: String,
    transitions: Vec<i64>,
    indices: Vec<u8>,
    types: Vec<LocalType>,
    footer: Option<PosixTz>,
}

impl Timezone {
    pub fn load(name: &str) -> Result<Self, String> {
        validate_name(name)?;
        let path = zoneinfo_root().join(name);
        let bytes = std::fs::read(&path).map_err(|error| {
            format!("cannot read timezone {name} at {}: {error}", path.display())
        })?;
        parse_tzif(name, &bytes)
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn offset_at(&self, epoch: i64) -> i32 {
        if self.transitions.is_empty() {
            return self.fallback_offset(epoch);
        }
        if epoch < self.transitions[0] {
            return self.base_type().offset;
        }
        if epoch >= *self.transitions.last().unwrap_or(&i64::MIN) {
            return self.fallback_offset(epoch);
        }
        let position = self.transitions.partition_point(|time| *time <= epoch);
        let index = self.indices[position - 1] as usize;
        self.types
            .get(index)
            .map(|kind| kind.offset)
            .unwrap_or(self.types[0].offset)
    }

    fn fallback_offset(&self, epoch: i64) -> i32 {
        if let Some(footer) = &self.footer {
            return footer.offset_at(epoch);
        }
        if self.transitions.is_empty() {
            return self.base_type().offset;
        }
        let index = *self.indices.last().unwrap_or(&0) as usize;
        self.types
            .get(index)
            .map(|kind| kind.offset)
            .unwrap_or(self.base_type().offset)
    }

    fn base_type(&self) -> LocalType {
        self.types
            .iter()
            .copied()
            .find(|kind| !kind.is_dst)
            .unwrap_or(self.types[0])
    }

    pub fn local(&self, epoch: i64) -> LocalMoment {
        let offset = self.offset_at(epoch);
        let total = epoch + i64::from(offset);
        let days = total.div_euclid(86_400);
        let remainder = total.rem_euclid(86_400);
        let (year, month, day) = civil_from_days(days);
        LocalMoment {
            year,
            month,
            day,
            hour: (remainder / 3_600) as u32,
            minute: ((remainder % 3_600) / 60) as u32,
            second: (remainder % 60) as u32,
            offset_seconds: offset,
        }
    }

    pub fn local_string(&self, epoch: i64) -> String {
        self.local(epoch).wall_clock()
    }

    pub fn resolve_local(&self, parts: [i64; 6]) -> Result<Vec<i64>, String> {
        let naive = local_epoch(&parts)?;
        let mut offsets = BTreeSet::new();
        for kind in &self.types {
            offsets.insert(kind.offset);
        }
        if let Some(footer) = &self.footer {
            for probe in [naive - 86_400, naive, naive + 86_400] {
                offsets.insert(footer.offset_at(probe));
            }
        }
        let mut matches = Vec::new();
        for offset in offsets {
            let utc = naive - i64::from(offset);
            if self.offset_at(utc) == offset && self.local_fields_match(utc, &parts)? {
                matches.push(utc);
            }
        }
        matches.sort_unstable();
        matches.dedup();
        Ok(matches)
    }

    fn local_fields_match(&self, epoch: i64, parts: &[i64; 6]) -> Result<bool, String> {
        let moment = self.local(epoch);
        let expected = moment.parts();
        let _ = days_from_civil([expected[0], expected[1], expected[2]])?;
        Ok(expected == *parts)
    }
}

fn zoneinfo_root() -> PathBuf {
    match std::env::var_os("TZDIR") {
        Some(directory) if !directory.is_empty() => PathBuf::from(directory),
        _ => PathBuf::from("/usr/share/zoneinfo"),
    }
}

fn validate_name(name: &str) -> Result<(), String> {
    if name.is_empty()
        || name.starts_with('/')
        || name
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
        || name.chars().any(|character| {
            !(character.is_ascii_alphanumeric() || matches!(character, '/' | '_' | '-' | '+'))
        })
    {
        return Err(format!("invalid timezone name {name:?}"));
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct Header {
    isutcnt: usize,
    isstdcnt: usize,
    leapcnt: usize,
    timecnt: usize,
    typecnt: usize,
    charcnt: usize,
}

impl Header {
    fn parse(bytes: &[u8], offset: usize) -> Result<Self, String> {
        if bytes.len() < offset + 44 || &bytes[offset..offset + 4] != MAGIC {
            return Err("timezone file is not TZif".to_string());
        }
        let count = |at: usize| -> usize {
            let raw = &bytes[offset + at..offset + at + 4];
            u32::from_be_bytes([raw[0], raw[1], raw[2], raw[3]]) as usize
        };
        Ok(Self {
            isutcnt: count(20),
            isstdcnt: count(24),
            leapcnt: count(28),
            timecnt: count(32),
            typecnt: count(36),
            charcnt: count(40),
        })
    }

    fn v1_block_len(&self) -> usize {
        self.timecnt * 4
            + self.timecnt
            + self.typecnt * 6
            + self.charcnt
            + self.leapcnt * 8
            + self.isstdcnt
            + self.isutcnt
    }

    fn block_len(&self, time_size: usize) -> usize {
        self.timecnt * time_size
            + self.timecnt
            + self.typecnt * 6
            + self.charcnt
            + self.leapcnt * (time_size + 4)
            + self.isstdcnt
            + self.isutcnt
    }
}

fn parse_tzif(name: &str, bytes: &[u8]) -> Result<Timezone, String> {
    let first = Header::parse(bytes, 0)?;
    let version = bytes[4];
    let (header, start, time_size) = if version >= b'2' {
        let second_offset = 44 + first.v1_block_len();
        let second = Header::parse(bytes, second_offset)?;
        (second, second_offset + 44, 8)
    } else {
        (first, 44, 4)
    };
    if header.typecnt == 0 {
        return Err(format!("timezone {name} has no local time types"));
    }
    let data = parse_block(bytes, start, time_size, &header, name)?;
    let block_end = start + header.block_len(time_size);
    let footer = parse_footer(bytes.get(block_end..).unwrap_or(&[]))?;
    Ok(Timezone {
        name: name.to_string(),
        transitions: data.transitions,
        indices: data.indices,
        types: data.types,
        footer,
    })
}

struct BlockData {
    transitions: Vec<i64>,
    indices: Vec<u8>,
    types: Vec<LocalType>,
}

fn parse_block(
    bytes: &[u8],
    start: usize,
    time_size: usize,
    header: &Header,
    name: &str,
) -> Result<BlockData, String> {
    let transitions_end = start + header.timecnt * time_size;
    if bytes.len() < transitions_end + header.timecnt + header.typecnt * 6 + header.charcnt {
        return Err(format!("timezone {name} is truncated"));
    }
    let transitions = parse_transitions(bytes, start, header.timecnt, time_size);
    let index_start = transitions_end;
    let indices: Vec<u8> = bytes[index_start..index_start + header.timecnt].to_vec();
    if indices
        .iter()
        .any(|index| *index as usize >= header.typecnt)
    {
        return Err(format!("timezone {name} has an out-of-range type index"));
    }
    let type_start = index_start + header.timecnt;
    let mut types = Vec::with_capacity(header.typecnt);
    for position in 0..header.typecnt {
        let at = type_start + position * 6;
        let offset = i32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
        types.push(LocalType {
            offset,
            is_dst: bytes[at + 4] != 0,
        });
    }
    Ok(BlockData {
        transitions,
        indices,
        types,
    })
}

fn parse_transitions(bytes: &[u8], start: usize, count: usize, size: usize) -> Vec<i64> {
    let mut transitions = Vec::with_capacity(count);
    for position in 0..count {
        let at = start + position * size;
        let value = if size == 8 {
            let raw = &bytes[at..at + 8];
            i64::from_be_bytes([
                raw[0], raw[1], raw[2], raw[3], raw[4], raw[5], raw[6], raw[7],
            ])
        } else {
            let raw = &bytes[at..at + 4];
            i64::from(i32::from_be_bytes([raw[0], raw[1], raw[2], raw[3]]))
        };
        transitions.push(value);
    }
    transitions
}

fn parse_footer(rest: &[u8]) -> Result<Option<PosixTz>, String> {
    let Some(first_newline) = rest.iter().position(|byte| *byte == b'\n') else {
        return Ok(None);
    };
    let tail = &rest[first_newline + 1..];
    let Some(end) = tail.iter().position(|byte| *byte == b'\n') else {
        return Ok(None);
    };
    let text = std::str::from_utf8(&tail[..end])
        .map_err(|_| "TZif footer is not UTF-8".to_string())?
        .trim();
    if text.is_empty() {
        return Ok(None);
    }
    posix::parse(text).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vancouver_wall_clock_and_resolution_follow_zone_rules() {
        let zone = Timezone::load("America/Vancouver").expect("zone");
        let winter = zone.resolve_local([2026, 1, 15, 7, 0, 0]).expect("resolve");
        assert_eq!(
            super::super::clock::format_utc(winter[0]),
            "2026-01-15T15:00:00Z"
        );
        let summer = zone.resolve_local([2026, 7, 15, 7, 0, 0]).expect("resolve");
        assert_eq!(
            super::super::clock::format_utc(summer[0]),
            "2026-07-15T14:00:00Z"
        );
        let december = zone
            .resolve_local([2026, 12, 15, 7, 0, 0])
            .expect("resolve");
        assert_eq!(
            super::super::clock::format_utc(december[0]),
            "2026-12-15T14:00:00Z"
        );
        let epoch = super::super::clock::parse_utc("2026-12-15T14:00:00Z").expect("epoch");
        assert_eq!(zone.local_string(epoch), "2026-12-15T07:00:00");
    }
}
