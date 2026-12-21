//! Dates as Pico handles them: PHP's `strtotime`, `date` and `strftime`.
//!
//! `strtotime` reads far more than this. These forms are accepted, each with
//! an optional weekday in front, which is ignored:
//!
//! - `2020-01-02`, `2020/1/2`, `20200102`
//! - `01/02/2020` (month first), `02-01-2020` and `02.01.2020` (day first)
//! - `2 January 2020`, `2nd Jan. 2020`, `2-Jan-2020`, `2 Sept 2020`
//! - `January 2, 2020`, `Jan. 2 2020`, `January 2020`
//! - `@1577923200`
//!
//! A date may be followed by a time, `10:30`, `T10:30:00.5`, `10:30 pm` or
//! `10am`, and then a zone: `Z`, `UTC`, `GMT`, `+01:00`, `-0500`, a name such
//! as `Europe/London`, or one of the abbreviations in `ZONES`. Words are in
//! English and their case does not matter. Years have four digits, except
//! that two will do with slashes or between a day and a month's name.

use jiff::SignedDuration;
use jiff::civil;
use jiff::fmt::strtime::{BrokenDownTime, Config, PosixCustom};
use jiff::tz::{Offset, TimeZone};

/// Abbreviations and their hours from UTC, as PHP has them.
const ZONES: [(&str, i8); 20] = [
    ("z", 0),
    ("utc", 0),
    ("gmt", 0),
    ("wet", 0),
    ("west", 1),
    ("bst", 1),
    ("cet", 1),
    ("cest", 2),
    ("eet", 2),
    ("eest", 3),
    ("ist", 2),
    ("jst", 9),
    ("edt", -4),
    ("est", -5),
    ("cdt", -5),
    ("cst", -6),
    ("mdt", -6),
    ("mst", -7),
    ("pdt", -7),
    ("pst", -8),
];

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

/// Whether `format` writes anything that a locale would change.
pub(crate) fn uses_names(format: &str) -> bool {
    let mut chars = format.chars();
    while chars.by_ref().any(|c| c == '%') {
        // Skip any flags and width.
        let code = chars.find(|c| !(c.is_ascii_digit() || "-_^#.:".contains(*c)));
        if code.is_some_and(|c| "aAbBhcxXpPr".contains(c)) {
            return true;
        }
    }
    false
}

/// The Unix time `text` names. `zone` applies if the text has none.
pub(crate) fn parse(text: &str, zone: &TimeZone) -> Option<i64> {
    let text = text.trim().to_ascii_lowercase();
    if let Some(seconds) = text.strip_prefix('@') {
        return seconds.parse().ok();
    }
    let mut at = Cursor(&text);
    let (year, month, day) = date(&mut at)?;
    let (seconds, own_zone) = time_and_zone(&mut at)?;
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
    let zone = own_zone.unwrap_or_else(|| zone.clone());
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
    if word == "sept" {
        return Some(9);
    }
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
        at.eat('.');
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
        Some((year(at)?, first, day))
    } else if numeric {
        at.eat(separator).then_some(())?;
        let month = at.number(1, 2)?;
        at.eat(separator).then_some(())?;
        Some((at.number(4, 4)?, month, first))
    } else {
        // `2 January 2020` or `2-Jan-2020`
        day_suffix(at);
        let dashed = at.eat('-');
        at.blanks();
        let month = month_number(at.word())?;
        if dashed {
            at.eat('-').then_some(())?;
        } else {
            at.eat('.');
            at.blanks();
        }
        Some((year(at)?, month, first))
    }
}

/// A year of four digits, or two, where 70 and above are in the 1900s.
fn year(at: &mut Cursor) -> Option<i16> {
    let digits = at.take(u8::is_ascii_digit);
    let year: i16 = digits.parse().ok()?;
    match digits.len() {
        2 if year < 70 => Some(2000 + year),
        2 => Some(1900 + year),
        4 => Some(year),
        _ => None,
    }
}

/// The seconds after midnight and the zone, if the rest of the text is valid.
fn time_and_zone(at: &mut Cursor) -> Option<(i64, Option<TimeZone>)> {
    if at.0.is_empty() {
        return Some((0, None));
    }
    if !at.eat('t') {
        at.blanks().then_some(())?;
    }
    let mut hour = i64::from(at.number(1, 2)?);
    let (mut minute, mut second) = (0, 0);
    let has_minutes = at.eat(':');
    if has_minutes {
        minute = i64::from(at.number(2, 2)?);
        if at.eat(':') {
            second = i64::from(at.number(2, 2)?);
            if at.eat('.') {
                at.take(u8::is_ascii_digit);
            }
        }
    }
    at.blanks();
    let mut half_given = false;
    for (half, hours) in [("am", 0), ("pm", 12)] {
        // Not the start of a zone, such as `America/Lima`.
        if let Some(rest) = at.0.strip_prefix(half)
            && (rest.is_empty() || rest.starts_with([' ', '\t']))
        {
            (1..=12).contains(&hour).then_some(())?;
            hour = hour % 12 + hours;
            half_given = true;
            at.0 = rest;
            at.blanks();
            break;
        }
    }
    // A bare number is not a time.
    (has_minutes || half_given).then_some(())?;
    if hour > 24 || minute > 59 || second > 60 {
        return None;
    }
    let seconds = hour * 3600 + minute * 60 + second;
    if at.0.is_empty() {
        return Some((seconds, None));
    }
    Some((seconds, Some(zone_suffix(at.0)?)))
}

/// The zone written after a time.
fn zone_suffix(text: &str) -> Option<TimeZone> {
    if let Some((_, hours)) = ZONES.iter().find(|(name, _)| *name == text) {
        return Some(TimeZone::fixed(Offset::from_hours(*hours).ok()?));
    }
    if text.contains('/') {
        return time_zone(text);
    }
    let mut at = Cursor(text);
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
    let offset = Offset::from_seconds(total).ok()?;
    at.0.is_empty().then(|| TimeZone::fixed(offset))
}
