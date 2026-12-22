//! Dates as Pico handles them: PHP's `strtotime`, `date` and `strftime`.
//!
//! `strtotime` reads far more than this. These forms are accepted, each with
//! an optional weekday in front. It has to be the right one, as PHP goes on to
//! the next such day:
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
use jiff::ZonedDateTime;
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

/// A time zone, and how PHP writes its name.
#[derive(Debug, Clone)]
pub(crate) struct Zone {
    zone: TimeZone,
    name: ZoneName,
}

#[derive(Debug, Clone, PartialEq)]
enum ZoneName {
    /// Such as `Europe/London`.
    Place(String),
    /// Such as `EST`.
    Short(String),
    /// Such as `+02:00`.
    Offset,
}

impl Zone {
    /// The zone PHP's `new DateTimeZone` gives for `name`.
    pub(crate) fn new(name: &str) -> Option<Zone> {
        let lower = name.to_ascii_lowercase();
        if lower != "utc"
            && let Some(zone) = Zone::suffix(&lower)
        {
            return Some(zone);
        }
        let zone = time_zone(name)?;
        let name = zone.iana_name().unwrap_or("UTC").to_owned();
        Some(Zone {
            zone,
            name: ZoneName::Place(name),
        })
    }

    /// The zone of `@…` and of plain timestamps.
    pub(crate) fn of_timestamps() -> Zone {
        Zone {
            zone: TimeZone::UTC,
            name: ZoneName::Offset,
        }
    }

    /// A zone written after a time, in lower case.
    fn suffix(text: &str) -> Option<Zone> {
        let zone = zone_suffix(text)?;
        let name = if text.contains('/') {
            ZoneName::Place(zone.iana_name()?.to_owned())
        } else if text.starts_with(['+', '-']) {
            ZoneName::Offset
        } else {
            ZoneName::Short(text.to_ascii_uppercase())
        };
        Some(Zone { zone, name })
    }
}

/// The Unix time `text` names. `zone` applies if the text has none.
pub(crate) fn parse(text: &str, zone: &TimeZone) -> Option<i64> {
    parse_zoned(text, zone).map(|(time, _)| time)
}

/// The Unix time `text` names, and its own zone if it gives one.
pub(crate) fn parse_zoned(text: &str, zone: &TimeZone) -> Option<(i64, Option<Zone>)> {
    let text = text.trim().to_ascii_lowercase();
    if let Some(seconds) = text.strip_prefix('@') {
        return Some((seconds.parse().ok()?, Some(Zone::of_timestamps())));
    }
    let mut at = Cursor(&text);
    let weekday = weekday(&mut at);
    let (year, month, day) = date(&mut at)?;
    let (seconds, own_zone) = time_and_zone(&mut at)?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // A day past the end of the month runs into the next one, as in PHP.
    let midnight = civil::DateTime::new(year, month as i8, 1, 0, 0, 0, 0)
        .ok()?
        .checked_add(SignedDuration::from_hours(i64::from(day - 1) * 24))
        .ok()?;
    if weekday.is_some_and(|day| day != midnight.weekday()) {
        return None;
    }
    let local = midnight
        .checked_add(SignedDuration::from_secs(seconds))
        .ok()?;
    let zone = own_zone.as_ref().map_or(zone, |own| &own.zone);
    let zoned = local.to_zoned_datetime(zone.clone()).ok()?;
    Some((zoned.timestamp().as_second(), own_zone))
}

/// PHP's `date`.
pub(crate) fn php_format(format: &str, time: i64, zone: &Zone) -> Result<String, String> {
    let zoned = jiff::Timestamp::from_second(time)
        .map_err(|_| "the date is too far off".to_string())?
        .to_zoned_datetime(zone.zone.clone());
    let mut out = String::new();
    let mut letters = format.chars();
    while let Some(letter) = letters.next() {
        if letter == '\\' {
            out.extend(letters.next());
        } else {
            php_letter(&mut out, letter, &zoned, zone)?;
        }
        if out.len() > 64 * 1024 {
            return Err("the format is too long".into());
        }
    }
    Ok(out)
}

fn php_letter(
    out: &mut String,
    letter: char,
    at: &ZonedDateTime,
    zone: &Zone,
) -> Result<(), String> {
    use std::fmt::Write;
    let name = |code: &str| {
        BrokenDownTime::from(at)
            .to_string(code)
            .map_err(|e| e.to_string())
    };
    let hour = at.hour();
    let hour12 = (hour + 11) % 12 + 1;
    let week = at.date().iso_week_date();
    let offset = at.offset().seconds();
    let plus_or_minus = |colon: &str| {
        let sign = if offset < 0 { '-' } else { '+' };
        let minutes = offset.abs() / 60;
        format!("{sign}{:02}{colon}{:02}", minutes / 60, minutes % 60)
    };
    let mut nested = |format: &str| -> Result<(), String> {
        for letter in format.chars() {
            php_letter(out, letter, at, zone)?;
        }
        Ok(())
    };
    match letter {
        'c' => {
            nested("Y-m-d")?;
            out.push('T');
            for letter in "H:i:sP".chars() {
                php_letter(out, letter, at, zone)?;
            }
            return Ok(());
        }
        'r' => return nested("D, d M Y H:i:s O"),
        // Swatch time.
        'B' => return Err("the date letter \"B\" is not supported".into()),
        'u' | 'v' => {
            return Err(format!(
                "the date letter \"{letter}\" is not supported, as fractions of a second are not kept"
            ));
        }
        _ => {}
    }
    let written = match letter {
        'd' => write!(out, "{:02}", at.day()),
        'D' => write!(out, "{}", name("%a")?),
        'j' => write!(out, "{}", at.day()),
        'l' => write!(out, "{}", name("%A")?),
        'N' => write!(out, "{}", at.weekday().to_monday_one_offset()),
        'S' => out.write_str(match at.day() {
            1 | 21 | 31 => "st",
            2 | 22 => "nd",
            3 | 23 => "rd",
            _ => "th",
        }),
        'w' => write!(out, "{}", at.weekday().to_sunday_zero_offset()),
        'z' => write!(out, "{}", at.day_of_year() - 1),
        'W' => write!(out, "{:02}", week.week()),
        'o' => write!(out, "{}", week.year()),
        'F' => write!(out, "{}", name("%B")?),
        'M' => write!(out, "{}", name("%b")?),
        'm' => write!(out, "{:02}", at.month()),
        'n' => write!(out, "{}", at.month()),
        't' => write!(out, "{}", at.days_in_month()),
        'L' => write!(out, "{}", u8::from(at.in_leap_year())),
        'Y' if at.year() < 0 => write!(out, "-{:04}", at.year().unsigned_abs()),
        'Y' => write!(out, "{:04}", at.year()),
        'y' => write!(out, "{:02}", at.year().rem_euclid(100)),
        'a' => out.write_str(if hour < 12 { "am" } else { "pm" }),
        'A' => out.write_str(if hour < 12 { "AM" } else { "PM" }),
        'g' => write!(out, "{hour12}"),
        'G' => write!(out, "{hour}"),
        'h' => write!(out, "{hour12:02}"),
        'H' => write!(out, "{hour:02}"),
        'i' => write!(out, "{:02}", at.minute()),
        's' => write!(out, "{:02}", at.second()),
        'I' => {
            let summer = match &zone.name {
                ZoneName::Short(name) => {
                    ["WEST", "BST", "CEST", "EEST", "EDT", "CDT", "MDT", "PDT"]
                        .contains(&name.as_str())
                }
                _ => at.time_zone().to_offset_info(at.timestamp()).dst().is_dst(),
            };
            write!(out, "{}", u8::from(summer))
        }
        'O' => out.write_str(&plus_or_minus("")),
        'p' if offset == 0 => out.write_str("Z"),
        'P' | 'p' => out.write_str(&plus_or_minus(":")),
        'e' => match &zone.name {
            ZoneName::Place(name) | ZoneName::Short(name) => out.write_str(name),
            ZoneName::Offset => out.write_str(&plus_or_minus(":")),
        },
        'T' => match &zone.name {
            ZoneName::Place(_) => write!(out, "{}", name("%Z")?),
            ZoneName::Short(name) => out.write_str(name),
            // Versions of PHP differ here.
            ZoneName::Offset => {
                return Err(
                    "the date letter \"T\" needs a zone with a name, not only an offset; use \"P\""
                        .into(),
                );
            }
        },
        'Z' => write!(out, "{offset}"),
        'U' => write!(out, "{}", at.timestamp().as_second()),
        other => out.write_char(other),
    };
    written.map_err(|e| e.to_string())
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

/// The weekday in front of a date, if there is one.
fn weekday(at: &mut Cursor) -> Option<civil::Weekday> {
    const WEEKDAYS: [&str; 7] = [
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
    ];
    let mut after = Cursor(at.0);
    let index = name_index(after.word(), &WEEKDAYS)?;
    after.eat(',');
    after.blanks();
    *at = after;
    civil::Weekday::from_monday_zero_offset(index as i8).ok()
}

/// Year, month and day, not yet checked for range.
fn date(at: &mut Cursor) -> Option<(i16, i16, i16)> {
    let word = at.word();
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
fn time_and_zone(at: &mut Cursor) -> Option<(i64, Option<Zone>)> {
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
    Some((seconds, Some(Zone::suffix(at.0)?)))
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
