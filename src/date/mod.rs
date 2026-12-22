//! Dates as Pico handles them: PHP's `strtotime`, `date` and `strftime`.
//!
//! `strtotime` is a part of its own. All of these are PHP 7.4's.

mod patterns;
mod strtotime;
#[cfg(test)]
mod tests;
mod zones;

use jiff::fmt::strtime::{BrokenDownTime, Config, PosixCustom};
use jiff::tz::{Offset, TimeZone};
use jiff::{SignedDuration, Timestamp, ZonedDateTime};

pub(crate) use strtotime::{Basis, strtotime};

/// The zone called `name`, such as `Europe/London`.
pub(crate) fn time_zone(name: &str) -> Option<TimeZone> {
    TimeZone::get(name).ok()
}

/// When a date counted from `basis` at `now` has to be worked out again.
pub(crate) fn next_change(basis: Basis, now: Timestamp, zone: &TimeZone) -> Option<Timestamp> {
    match basis {
        Basis::Fixed => None,
        Basis::Now => now.checked_add(SignedDuration::from_mins(1)).ok(),
        Basis::Today => {
            let tomorrow = now.to_zoned_datetime(zone.clone()).tomorrow().ok()?;
            Some(tomorrow.start_of_day().ok()?.timestamp())
        }
    }
}

/// PHP's `strftime` in the C locale.
pub(crate) fn format(format: &str, time: i64, zone: &TimeZone) -> Result<String, String> {
    let zoned = in_zone(time, zone).map_err(|e| e.to_string())?;
    let format = if zoned.year() < 1000 {
        &with_early_year(format, &zoned)
    } else {
        format
    };
    BrokenDownTime::from(&zoned)
        .to_string_with_config(&Config::new().custom(PosixCustom::new()), format)
        .map_err(|e| e.to_string())
}

/// Writes the year into `format`. The C library puts no zeros before one of less
/// than four digits, and knows years before 0.
fn with_early_year(format: &str, at: &ZonedDateTime) -> String {
    let year = i64::from(at.year());
    let week_year = i64::from(at.date().iso_week_date().year());
    let short = |year: i64| format!("{:02}", year.rem_euclid(100));
    let mut out = String::new();
    let mut chars = format.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('Y') => out += &year.to_string(),
            Some('y') => out += &short(year),
            Some('C') => out += &year.div_euclid(100).to_string(),
            Some('G') => out += &week_year.to_string(),
            Some('g') => out += &short(week_year),
            Some('F') => out += &format!("{year}-%m-%d"),
            Some('D' | 'x') => out += &format!("%m/%d/{}", short(year)),
            Some('c') => out += &format!("%a %b %e %H:%M:%S {year}"),
            other => {
                out.push('%');
                out.extend(other);
            }
        }
    }
    out
}

/// What the clock shows. For a time after 2037 PHP 7.4 takes no summer time
/// into account. Then the zone has no name here either.
fn in_zone(time: i64, zone: &TimeZone) -> Result<ZonedDateTime, jiff::Error> {
    let at = Timestamp::from_second(time)?;
    let known = Timestamp::from_second(strtotime::last_known(time))?;
    let offset: Offset = zone.to_offset(known);
    let zone = if offset == zone.to_offset(at) {
        zone.clone()
    } else {
        TimeZone::fixed(offset)
    };
    Ok(at.to_zoned_datetime(zone))
}

/// The year of `time`, which can be less than 0.
pub(crate) fn year(time: i64, zone: &TimeZone) -> Result<i16, String> {
    let zoned = in_zone(time, zone).map_err(|e| e.to_string())?;
    Ok(zoned.year())
}

/// Whether `time` is near enough to now to be written as a date.
pub(crate) fn in_range(time: i64) -> bool {
    Timestamp::from_second(time).is_ok()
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
    /// Such as `EST`, and whether it is for the summer.
    Short(String, bool),
    /// Such as `+02:00`.
    Offset,
}

impl Zone {
    /// The zone PHP's `new DateTimeZone` gives for `name`. PHP 7.4 leaves out
    /// the hour of summer time there: `CEST` is one hour from UTC, but two after
    /// a time.
    pub(crate) fn new(name: &str) -> Option<Zone> {
        let mut zone = strtotime::zone(name)?;
        if let ZoneName::Short(_, is_summer @ true) = &mut zone.name {
            *is_summer = false;
            let offset = zone.zone.to_offset(Timestamp::UNIX_EPOCH).seconds() - 3600;
            zone.zone = TimeZone::fixed(Offset::from_seconds(offset).ok()?);
        }
        Some(zone)
    }

    /// The zone of `@…` and of plain timestamps.
    pub(crate) fn of_timestamps() -> Zone {
        Zone {
            zone: TimeZone::UTC,
            name: ZoneName::Offset,
        }
    }
}

/// PHP's `date`.
pub(crate) fn php_format(format: &str, time: i64, zone: &Zone) -> Result<String, String> {
    let zoned = in_zone(time, &zone.zone).map_err(|_| "the date is too far off".to_string())?;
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
    match letter {
        'c' => {
            // Unlike `Y`, its four signs count the minus.
            let _ = write!(out, "{:04}", at.year());
            return "-m-dTH:i:sP".chars().try_for_each(|letter| {
                if letter == 'T' {
                    out.push('T');
                    return Ok(());
                }
                php_letter(out, letter, at, zone)
            });
        }
        'r' => {
            "D, d M "
                .chars()
                .try_for_each(|letter| php_letter(out, letter, at, zone))?;
            let _ = write!(out, "{:04}", at.year());
            return " H:i:s O"
                .chars()
                .try_for_each(|letter| php_letter(out, letter, at, zone));
        }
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
        'y' => write!(out, "{:02}", at.year() % 100),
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
                ZoneName::Short(_, is_summer) => *is_summer,
                _ => at.time_zone().to_offset_info(at.timestamp()).dst().is_dst(),
            };
            write!(out, "{}", u8::from(summer))
        }
        'O' => out.write_str(&plus_or_minus("")),
        'p' if offset == 0 => out.write_str("Z"),
        'P' | 'p' => out.write_str(&plus_or_minus(":")),
        'e' => match &zone.name {
            ZoneName::Place(name) | ZoneName::Short(name, _) => out.write_str(name),
            ZoneName::Offset => out.write_str(&plus_or_minus(":")),
        },
        'T' => match &zone.name {
            ZoneName::Place(_) => write!(out, "{}", name("%Z")?),
            ZoneName::Short(name, _) => out.write_str(name),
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

    /// A number of `min` to `max` digits.
    fn number(&mut self, min: usize, max: usize) -> Option<i16> {
        let digits = self.take(u8::is_ascii_digit);
        if !(min..=max).contains(&digits.len()) {
            return None;
        }
        digits.parse().ok()
    }
}
