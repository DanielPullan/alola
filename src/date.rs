//! Dates as Pico handles them: PHP's `strtotime`, `date` and `strftime`.
//!
//! `strtotime` reads far more than this. These forms are accepted, each with
//! an optional weekday in front, which is ignored:
//!
//! - `2020-01-02`, `2020/1/2`, `20200102`
//! - `01/02/2020` (month first), `02-01-2020` and `02.01.2020` (day first)
//! - `2 January 2020`, `2nd Jan 2020`, `January 2, 2020`, `January 2020`
//! - `@1577923200`
//!
//! A date may be followed by a time, `10:30`, `T10:30:00.5` or `10:30 pm`,
//! and then a zone, `Z`, `UTC`, `GMT`, `+01:00` or `-0500`. Words are in
//! English and their case does not matter. Years have four digits.

use jiff::SignedDuration;
use jiff::civil;
use jiff::fmt::strtime::{BrokenDownTime, Config, PosixCustom};
use jiff::tz::{Offset, TimeZone};

/// The zone called `name`, such as `Europe/London`.
pub(crate) fn time_zone(name: &str) -> Option<TimeZone> {
    TimeZone::get(name).ok()
}

/// PHP's `strftime` in the C locale.
pub(crate) fn format(format: &str, time: i64, zone: &TimeZone) -> Result<String, String> {
    let zoned = jiff::Timestamp::from_second(time)
        .map_err(|e| e.to_string())?
        .to_zoned_datetime(zone.clone());
    BrokenDownTime::from(&zoned)
        .to_string_with_config(&Config::new().custom(PosixCustom::new()), format)
        .map_err(|e| e.to_string())
}

/// Whether `time` is near enough to now to be written as a date.
pub(crate) fn in_range(time: i64) -> bool {
    jiff::Timestamp::from_second(time).is_ok()
}

/// Fails if `format` can't be used.
pub(crate) fn check_format(format: &str) -> Result<(), String> {
    self::format(format, 0, &TimeZone::UTC).map(drop)
}

/// The Unix time `text` names. `zone` applies if the text has none.
pub(crate) fn parse(text: &str, zone: &TimeZone) -> Option<i64> {
    let text = text.trim().to_ascii_lowercase();
    if let Some(seconds) = text.strip_prefix('@') {
        return seconds.parse().ok();
    }
    let mut at = Cursor(&text);
    let (year, month, day) = date(&mut at)?;
    let (seconds, offset) = time_and_zone(&mut at)?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // A day past the end of the month runs into the next one, as in PHP.
    let local = civil::DateTime::new(year, month as i8, 1, 0, 0, 0, 0)
        .ok()?
        .checked_add(SignedDuration::from_secs(
            i64::from(day - 1) * 86_400 + seconds,
        ))
        .ok()?;
    let zone = offset.map_or_else(|| zone.clone(), TimeZone::fixed);
    let zoned = local.to_zoned_datetime(zone).ok()?;
    Some(zoned.timestamp().as_second())
}

/// Whether unquoted `text` is a timestamp to Pico's YAML parser:
/// `Y-m-d`, optionally followed by `H:MM:SS`, a fraction and a zone.
pub(crate) fn is_yaml_timestamp(text: &str) -> bool {
    fn check(at: &mut Cursor) -> Option<()> {
        at.number(4, 4)?;
        at.eat('-').then_some(())?;
        at.number(1, 2)?;
        at.eat('-').then_some(())?;
        at.number(1, 2)?;
        if at.0.is_empty() {
            return Some(());
        }
        if !at.eat('T') && !at.eat('t') {
            at.blanks().then_some(())?;
        }
        at.number(1, 2)?;
        for _ in 0..2 {
            at.eat(':').then_some(())?;
            at.number(2, 2)?;
        }
        if at.eat('.') {
            at.0 = at.0.trim_start_matches(|c: char| c.is_ascii_digit());
        }
        if at.0.is_empty() {
            return Some(());
        }
        at.blanks();
        if !at.eat('Z') {
            (at.eat('+') || at.eat('-')).then_some(())?;
            at.number(1, 2)?;
            if at.eat(':') {
                at.number(2, 2)?;
            }
        }
        at.0.is_empty().then_some(())
    }
    check(&mut Cursor(text)).is_some()
}

/// The part of the text not yet read.
struct Cursor<'a>(&'a str);

impl<'a> Cursor<'a> {
    fn eat(&mut self, c: char) -> bool {
        let rest = self.0.strip_prefix(c);
        self.0 = rest.unwrap_or(self.0);
        rest.is_some()
    }

    fn blanks(&mut self) -> bool {
        let rest = self.0.trim_start_matches([' ', '\t']);
        let any = rest.len() < self.0.len();
        self.0 = rest;
        any
    }

    fn take(&mut self, wanted: fn(&u8) -> bool) -> &'a str {
        let end = self.0.bytes().take_while(wanted).count();
        let (head, rest) = self.0.split_at(end);
        self.0 = rest;
        head
    }

    fn word(&mut self) -> &'a str {
        self.take(u8::is_ascii_alphabetic)
    }

    /// A number of `min` to `max` digits.
    fn number(&mut self, min: usize, max: usize) -> Option<i16> {
        let digits = self.take(u8::is_ascii_digit);
        if !(min..=max).contains(&digits.len()) {
            return None;
        }
        digits.parse().ok()
    }
}

/// Whether `word` is one of `names` or its first three letters.
fn name_index(word: &str, names: &[&str]) -> Option<usize> {
    names
        .iter()
        .position(|name| word == *name || (word.len() == 3 && name.starts_with(word)))
}

fn month_number(word: &str) -> Option<i16> {
    const MONTHS: [&str; 12] = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    name_index(word, &MONTHS).map(|index| index as i16 + 1)
}

fn day_suffix(at: &mut Cursor) {
    for suffix in ["st", "nd", "rd", "th"] {
        if let Some(rest) = at.0.strip_prefix(suffix) {
            at.0 = rest;
            return;
        }
    }
}

/// Year, month and day, not yet checked for range.
fn date(at: &mut Cursor) -> Option<(i16, i16, i16)> {
    const WEEKDAYS: [&str; 7] = [
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
    ];
    let mut word = at.word();
    if name_index(word, &WEEKDAYS).is_some() {
        at.eat(',');
        at.blanks();
        word = at.word();
    }
    if !word.is_empty() {
        // Month first: `January 2, 2020` or `January 2020`.
        let month = month_number(word)?;
        at.blanks();
        let number = at.take(u8::is_ascii_digit);
        if number.len() == 4 {
            return Some((number.parse().ok()?, month, 1));
        }
        day_suffix(at);
        at.eat(',');
        at.blanks();
        let day = Cursor(number).number(1, 2)?;
        return Some((at.number(4, 4)?, month, day));
    }

    let first = at.take(u8::is_ascii_digit);
    if first.len() == 8 {
        let part = |range| Cursor(&first[range]).number(2, 4);
        return Some((part(0..4)?, part(4..6)?, part(6..8)?));
    }
    let separator = at.0.chars().next()?;
    if first.len() == 4 {
        (at.eat('-') || at.eat('/')).then_some(())?;
        let month = at.number(1, 2)?;
        at.eat(separator).then_some(())?;
        return Some((first.parse().ok()?, month, at.number(1, 2)?));
    }
    let first = Cursor(first).number(1, 2)?;
    let numeric = separator == '.'
        || at
            .0
            .strip_prefix('-')
            .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
    if at.eat('/') {
        let day = at.number(1, 2)?;
        at.eat('/').then_some(())?;
        Some((at.number(4, 4)?, first, day))
    } else if numeric {
        at.eat(separator).then_some(())?;
        let month = at.number(1, 2)?;
        at.eat(separator).then_some(())?;
        Some((at.number(4, 4)?, month, first))
    } else {
        // `2 January 2020`
        day_suffix(at);
        at.blanks();
        let month = month_number(at.word())?;
        at.blanks();
        Some((at.number(4, 4)?, month, first))
    }
}

/// The seconds after midnight and the zone, if the rest of the text is valid.
fn time_and_zone(at: &mut Cursor) -> Option<(i64, Option<Offset>)> {
    if at.0.is_empty() {
        return Some((0, None));
    }
    if !at.eat('t') {
        at.blanks().then_some(())?;
    }
    let mut hour = i64::from(at.number(1, 2)?);
    at.eat(':').then_some(())?;
    let minute = i64::from(at.number(2, 2)?);
    let mut second = 0;
    if at.eat(':') {
        second = i64::from(at.number(2, 2)?);
        if at.eat('.') {
            at.take(u8::is_ascii_digit);
        }
    }
    at.blanks();
    for (half, hours) in [("am", 0), ("pm", 12)] {
        if let Some(rest) = at.0.strip_prefix(half) {
            (1..=12).contains(&hour).then_some(())?;
            hour = hour % 12 + hours;
            at.0 = rest;
            at.blanks();
        }
    }
    if hour > 24 || minute > 59 || second > 60 {
        return None;
    }
    let seconds = hour * 3600 + minute * 60 + second;

    let offset = if at.0.is_empty() {
        None
    } else if matches!(at.0, "z" | "utc" | "gmt") {
        at.0 = "";
        Some(Offset::UTC)
    } else {
        let sign = if at.eat('+') {
            1
        } else if at.eat('-') {
            -1
        } else {
            return None;
        };
        let digits = at.take(u8::is_ascii_digit);
        let (hours, minutes) = match digits.len() {
            1 | 2 if at.eat(':') => (digits.parse().ok()?, at.number(2, 2)?),
            1 | 2 => (digits.parse().ok()?, 0),
            3 | 4 => {
                let number: i16 = digits.parse().ok()?;
                (number / 100, number % 100)
            }
            _ => return None,
        };
        let total = sign * (i32::from(hours) * 3600 + i32::from(minutes) * 60);
        Some(Offset::from_seconds(total).ok()?)
    };
    at.0.is_empty().then_some((seconds, offset))
}
