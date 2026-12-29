//! When a routine is due: the occurrences of its schedule, a stable stagger
//! per routine, and the late-firing rule for occurrences the daemon missed
//! while it was stopped.

use crate::scheduler::{Cron, Timezone, parse_utc};

use super::model::{MissedPolicy, Routine, RoutineSchedule};

const MAX_MISSED: usize = 10_000;
/// A firing this close to its time counts as on time, whatever the policy.
pub const ON_TIME_SECONDS: i64 = 120;

/// The routine's occurrences after `cursor` up to `now`, as the scheduler
/// sees them: `latest` is the one to fire, `missed` how many before it were
/// passed over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Due {
    pub latest: i64,
    pub missed: usize,
    pub late_seconds: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Fire,
    /// Too late under the routine's missed policy: record a skip and move on.
    TooLate,
}

/// The stagger a routine always uses: a fixed spread from its id, so a
/// restart does not move it and routines sharing a time do not all fire at
/// once.
pub fn stagger_offset(routine: &Routine) -> i64 {
    if routine.stagger_seconds == 0 {
        return 0;
    }
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in routine.id.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    (hash % (u64::from(routine.stagger_seconds) + 1)) as i64
}

/// The first occurrence strictly after `cursor`, before any stagger.
pub fn next_after(schedule: &RoutineSchedule, cursor: i64) -> Result<Option<i64>, String> {
    match schedule {
        RoutineSchedule::Manual => Ok(None),
        RoutineSchedule::Cron {
            expression,
            timezone,
        } => Cron::parse(expression)?.next_after(&Timezone::load(timezone)?, cursor),
        RoutineSchedule::Every { seconds, starts_at } => {
            let start = parse_utc(starts_at)?;
            let step = *seconds as i64;
            if cursor < start {
                return Ok(Some(start));
            }
            Ok(Some(start + ((cursor - start) / step + 1) * step))
        }
        RoutineSchedule::At { at } => {
            let at = parse_utc(at)?;
            Ok((at > cursor).then_some(at))
        }
    }
}

/// The occurrence due at `now`, if any, counting the stagger.
pub fn due(routine: &Routine, cursor: i64, now: i64) -> Result<Option<Due>, String> {
    let offset = stagger_offset(routine);
    let horizon = now - offset;
    let mut position = cursor;
    let mut latest = None;
    let mut count = 0usize;
    while let Some(next) = next_after(&routine.schedule, position)? {
        if next > horizon {
            break;
        }
        if let RoutineSchedule::Every { seconds, .. } = &routine.schedule {
            let step = *seconds as i64;
            let skipped = (horizon - next) / step;
            count += skipped as usize + 1;
            latest = Some(next + skipped * step);
            break;
        }
        position = next;
        latest = Some(next);
        count += 1;
        if count > MAX_MISSED {
            let Some(latest) = latest_near(&routine.schedule, horizon)? else {
                return Ok(None);
            };
            return Ok(Some(Due {
                latest,
                missed: count,
                late_seconds: now - (latest + offset),
            }));
        }
    }
    Ok(latest.map(|latest| Due {
        latest,
        missed: count - 1,
        late_seconds: now - (latest + offset),
    }))
}

/// Finds the latest occurrence before `horizon` without walking every missed
/// occurrence from an old cursor: a one-minute schedule down for a week has
/// more than 10,000 missed runs, and still only its latest is due.
fn latest_near(schedule: &RoutineSchedule, horizon: i64) -> Result<Option<i64>, String> {
    let mut width = 3_600i64;
    loop {
        let mut position = horizon.saturating_sub(width);
        let mut latest = None;
        while let Some(next) = next_after(schedule, position)? {
            if next > horizon {
                break;
            }
            position = next;
            latest = Some(next);
        }
        if latest.is_some() || width >= 366 * 24 * 3_600 * 10 {
            return Ok(latest);
        }
        width = width.saturating_mul(2);
    }
}

pub fn verdict(routine: &Routine, due: &Due) -> Verdict {
    if due.late_seconds <= ON_TIME_SECONDS {
        return Verdict::Fire;
    }
    match routine.missed.policy {
        MissedPolicy::Skip => Verdict::TooLate,
        MissedPolicy::RunLatest
            if due.late_seconds <= i64::from(routine.missed.late_limit_seconds) =>
        {
            Verdict::Fire
        }
        MissedPolicy::RunLatest => Verdict::TooLate,
    }
}

/// The next few fire times after `from`, stagger included, for the editor's
/// preview.
pub fn upcoming(routine: &Routine, from: i64, count: usize) -> Result<Vec<i64>, String> {
    let offset = stagger_offset(routine);
    let mut out = Vec::new();
    let mut position = from - offset;
    while out.len() < count {
        let Some(next) = next_after(&routine.schedule, position)? else {
            break;
        };
        out.push(next + offset);
        position = next;
    }
    Ok(out)
}
