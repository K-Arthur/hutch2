use super::clock::{civil_from_days, days_from_civil, weekday};

#[derive(Clone, Debug)]
pub struct PosixTz {
    std_offset: i32,
    dst: Option<DstRule>,
}

#[derive(Clone, Debug)]
struct DstRule {
    offset: i32,
    start: RuleDate,
    end: RuleDate,
}

#[derive(Clone, Debug)]
struct RuleDate {
    month: Option<u32>,
    week: u32,
    day: u32,
    julian: Option<i64>,
    time: i64,
}

pub fn parse(text: &str) -> Result<PosixTz, String> {
    let mut cursor = Cursor::new(text);
    cursor.name()?;
    let std_west = cursor.offset()?;
    if cursor.done() {
        return Ok(PosixTz {
            std_offset: -std_west,
            dst: None,
        });
    }
    if cursor.peek() == Some(',') {
        return Err(format!(
            "TZif footer {text} has DST rules without a DST name"
        ));
    }
    cursor.name()?;
    let dst_west = if cursor.digits_or_sign() {
        cursor.offset()?
    } else {
        std_west - 3_600
    };
    if cursor.peek() != Some(',') {
        return Err(format!("TZif footer {text} is missing the DST start rule"));
    }
    cursor.bump();
    let start = cursor.rule()?;
    if cursor.peek() != Some(',') {
        return Err(format!("TZif footer {text} is missing the DST end rule"));
    }
    cursor.bump();
    let end = cursor.rule()?;
    if !cursor.done() {
        return Err(format!("TZif footer {text} has trailing characters"));
    }
    Ok(PosixTz {
        std_offset: -std_west,
        dst: Some(DstRule {
            offset: -dst_west,
            start,
            end,
        }),
    })
}

struct Cursor<'a> {
    text: &'a str,
    index: usize,
}

impl<'a> Cursor<'a> {
    fn new(text: &'a str) -> Self {
        Self { text, index: 0 }
    }

    fn peek(&self) -> Option<char> {
        self.text[self.index..].chars().next()
    }

    fn bump(&mut self) {
        if let Some(character) = self.peek() {
            self.index += character.len_utf8();
        }
    }

    fn done(&self) -> bool {
        self.index >= self.text.len()
    }

    fn name(&mut self) -> Result<(), String> {
        let start = self.index;
        if self.peek() == Some('<') {
            self.bump();
            while let Some(character) = self.peek() {
                self.bump();
                if character == '>' {
                    break;
                }
            }
        } else {
            while self
                .peek()
                .is_some_and(|character| character.is_ascii_alphabetic())
            {
                self.bump();
            }
        }
        if self.index == start {
            return Err("TZif footer is missing a zone name".to_string());
        }
        Ok(())
    }

    fn number(&mut self, max_len: usize, context: &str) -> Result<i64, String> {
        let start = self.index;
        while self
            .peek()
            .is_some_and(|character| character.is_ascii_digit())
            && self.index - start < max_len
        {
            self.bump();
        }
        if self.index == start {
            return Err(format!("TZif footer {context} needs a number"));
        }
        self.text[start..self.index]
            .parse()
            .map_err(|_| format!("TZif footer {context} is not a number"))
    }

    fn digits_or_sign(&self) -> bool {
        self.peek().is_some_and(|character| {
            character.is_ascii_digit() || character == '+' || character == '-'
        })
    }

    fn offset(&mut self) -> Result<i32, String> {
        let sign: i64 = match self.peek() {
            Some('-') => {
                self.bump();
                -1
            }
            Some('+') => {
                self.bump();
                1
            }
            _ => 1,
        };
        let hour = self.number(2, "offset hour")?;
        let mut minute = 0;
        let mut second = 0;
        if self.peek() == Some(':') {
            self.bump();
            minute = self.number(2, "offset minute")?;
            if self.peek() == Some(':') {
                self.bump();
                second = self.number(2, "offset second")?;
            }
        }
        if hour > 24 || minute > 59 || second > 59 {
            return Err("TZif footer offset is out of range".to_string());
        }
        Ok((sign * (hour * 3_600 + minute * 60 + second)) as i32)
    }

    fn rule(&mut self) -> Result<RuleDate, String> {
        let rule = match self.peek() {
            Some('M') => self.month_rule()?,
            Some('J') => self.julian_rule(true)?,
            Some(character) if character.is_ascii_digit() => self.julian_rule(false)?,
            _ => return Err("TZif footer rule is malformed".to_string()),
        };
        Ok(rule)
    }

    fn month_rule(&mut self) -> Result<RuleDate, String> {
        self.bump();
        let month = self.number(2, "rule month")? as u32;
        if !(1..=12).contains(&month) {
            return Err("TZif footer rule month is out of range".to_string());
        }
        if self.peek() != Some('.') {
            return Err("TZif footer month rule is missing a week".to_string());
        }
        self.bump();
        let week = self.number(1, "rule week")? as u32;
        if !(1..=5).contains(&week) {
            return Err("TZif footer rule week is out of range".to_string());
        }
        if self.peek() != Some('.') {
            return Err("TZif footer month rule is missing a weekday".to_string());
        }
        self.bump();
        let day = self.number(1, "rule weekday")? as u32;
        if day > 6 {
            return Err("TZif footer rule weekday is out of range".to_string());
        }
        Ok(RuleDate {
            month: Some(month),
            week,
            day,
            julian: None,
            time: self.rule_time()?,
        })
    }

    fn julian_rule(&mut self, skip_leap: bool) -> Result<RuleDate, String> {
        if skip_leap {
            self.bump();
        }
        let value = self.number(3, "rule day")?;
        let max = if skip_leap { 365 } else { 366 };
        let min = if skip_leap { 1 } else { 0 };
        if value < min || value > max {
            return Err("TZif footer julian day is out of range".to_string());
        }
        Ok(RuleDate {
            month: None,
            week: 0,
            day: 0,
            julian: Some(if skip_leap { value } else { value + 1 }),
            time: self.rule_time()?,
        })
    }

    fn rule_time(&mut self) -> Result<i64, String> {
        if self.peek() != Some('/') {
            return Ok(2 * 3_600);
        }
        self.bump();
        let sign = if self.peek() == Some('-') {
            self.bump();
            -1
        } else {
            if self.peek() == Some('+') {
                self.bump();
            }
            1
        };
        let hour = self.number(2, "rule time hour")?;
        let mut minute = 0;
        let mut second = 0;
        if self.peek() == Some(':') {
            self.bump();
            minute = self.number(2, "rule time minute")?;
            if self.peek() == Some(':') {
                self.bump();
                second = self.number(2, "rule time second")?;
            }
        }
        Ok(sign * (hour * 3_600 + minute * 60 + second))
    }
}

impl PosixTz {
    pub fn offset_at(&self, epoch: i64) -> i32 {
        let Some(dst) = &self.dst else {
            return self.std_offset;
        };
        let year = civil_from_days(epoch.div_euclid(86_400)).0;
        let start = transition_utc(&dst.start, year, self.std_offset);
        let end = transition_utc(&dst.end, year, dst.offset);
        let in_dst = if start <= end {
            epoch >= start && epoch < end
        } else {
            epoch >= start || epoch < end
        };
        if in_dst { dst.offset } else { self.std_offset }
    }
}

fn transition_utc(rule: &RuleDate, year: i64, offset: i32) -> i64 {
    let days = rule_day(rule, year);
    let base = days * 86_400 + rule.time;
    base - i64::from(offset)
}

fn rule_day(rule: &RuleDate, year: i64) -> i64 {
    if let Some(julian) = rule.julian {
        let start = days_from_civil([year, 1, 1]).unwrap_or(0);
        return start + julian - 1;
    }
    let month = rule.month.unwrap_or(1);
    let first = days_from_civil([year, i64::from(month), 1]).unwrap_or(0);
    let first_weekday = weekday(first);
    let shift = i64::from((rule.day + 7 - first_weekday % 7) % 7);
    let mut day = 1 + shift + i64::from(rule.week.saturating_sub(1)) * 7;
    let last = i64::from(days_in_month(year, month));
    while day > last {
        day -= 7;
    }
    first + day - 1
}

fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

#[cfg(test)]
mod tests {
    use super::super::clock::local_epoch;
    use super::*;

    #[test]
    fn parses_fixed_and_dst_footers() {
        let fixed = parse("MST7").expect("fixed footer");
        assert_eq!(fixed.offset_at(0), -25_200);
        let pacific = parse("PST8PDT,M3.2.0,M11.1.0").expect("dst footer");
        let winter = local_epoch(&[2026, 1, 15, 12, 0, 0]).expect("winter");
        let summer = local_epoch(&[2026, 7, 15, 12, 0, 0]).expect("summer");
        assert_eq!(pacific.offset_at(winter), -28_800);
        assert_eq!(pacific.offset_at(summer), -25_200);
    }
}
