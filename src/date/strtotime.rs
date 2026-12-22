//! PHP's `strtotime`, as in PHP 7.4 with timelib 2018. It takes the text apart
//! as that does, rule by rule, so that it finds the same date in odd texts too:
//! `7 July, 2016` is 7 July of this year at 20:16.
//!
//! It is a port of timelib, by Derick Rethans and MongoDB, Inc. and under the MIT
//! licence, which is in `corpus/dates/LICENSE-timelib.txt`.

use jiff::Timestamp;
use jiff::tz::{Offset, TimeZone};

use super::patterns::{Rule, longest};
use super::zones::ZONES;
use super::{Zone, ZoneName, time_zone};

/// The longest text read, in bytes. The work can grow with its square.
const TEXT_LIMIT: usize = 500;

/// What PHP finds in a text.
#[derive(Debug, Clone)]
pub(crate) struct Found {
    /// In Unix time.
    pub(crate) seconds: i64,
    /// The zone the text names.
    pub(crate) zone: Option<Zone>,
    pub(crate) basis: Basis,
}

/// What a date is counted from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Basis {
    /// It always is the same.
    Fixed,
    /// It is another one tomorrow, or next year.
    Today,
    /// It is another one in a second.
    Now,
}

/// The moment `text` names, for one who reads it at `now` in `zone`.
pub(crate) fn strtotime(text: &str, zone: &TimeZone, now: Timestamp) -> Option<Found> {
    let is_space = |c: char| c.is_ascii_whitespace() || c == '\u{b}';
    let trimmed = text.trim_matches(is_space);
    if text.is_empty() || trimmed.len() > TEXT_LIMIT {
        return None;
    }
    let mut parts = Parts::default();
    let text = trimmed.as_bytes();
    let mut at = 0;
    while at < text.len() {
        match (longest(&text[at..]), text[at]) {
            (Some((rule, length)), _) => {
                let end = text.len().min(at + length);
                parts.add(rule, Token(&trimmed[at..end]))?;
                at += length;
            }
            (None, b' ' | b'.' | b',' | b'\t' | b'\n' | b'\0') => at += 1,
            (None, _) => return None,
        }
    }
    parts.found(zone, now)
}

/// What the text said so far. The numbers are as written, so they can be out of
/// range.
#[derive(Debug, Default)]
struct Parts {
    year: Option<i64>,
    month: Option<i64>,
    day: Option<i64>,
    hour: Option<i64>,
    minute: Option<i64>,
    second: Option<i64>,
    micros: i64,
    has_date: bool,
    /// How often a time was given. A second one can be a year.
    times: usize,
    zones: usize,
    zone: Option<Zone>,
    relative: Relative,
}

/// What to add to the date.
#[derive(Debug, Default)]
struct Relative {
    year: i64,
    month: i64,
    day: i64,
    hour: i64,
    minute: i64,
    second: i64,
    micros: i64,
    /// From 0 for Sunday. It can be less than 0.
    weekday: Option<i64>,
    behaviour: Behaviour,
    working_days: Option<i64>,
    /// `first monday of`, or `last` if it is false.
    is_first_weekday_of: Option<bool>,
    /// `first day of`, or `last` if it is false.
    is_first_day_of: Option<bool>,
}

/// Which day a weekday is.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
enum Behaviour {
    /// The next one, but not today.
    #[default]
    After,
    /// The next one, or today.
    From,
    /// The one in this week.
    InWeek,
}

impl Parts {
    fn add(&mut self, rule: Rule, mut token: Token) -> Option<()> {
        let relative = &mut self.relative;
        match rule {
            Rule::Now => {}
            Rule::Yesterday | Rule::Tomorrow => {
                relative.day = if rule == Rule::Tomorrow { 1 } else { -1 };
                self.midnight();
            }
            Rule::Today => self.midnight(),
            Rule::Noon => {
                self.midnight();
                self.time(12, 0, 0)?;
            }
            Rule::Timestamp => {
                self.midnight();
                self.has_date = false;
                // After another zone PHP doesn't come to the number.
                let is_first = self.zones == 0;
                let start = i64::from(is_first);
                self.year = Some(1970 * start);
                (self.month, self.day) = (Some(start), Some(start));
                self.zone(Some(Zone::of_timestamps()))?;
                if is_first {
                    let second = &mut self.relative.second;
                    *second = second.checked_add(token.signed()?)?;
                }
            }
            Rule::FirstOrLastDay => {
                relative.is_first_day_of = Some(token.0.starts_with(['f', 'F']));
            }
            Rule::AroundHour => {
                let is_back = token.0.starts_with(['b', 'B']);
                let hour = token.number(2)?;
                self.midnight();
                let (hour, minute) = if is_back { (hour, 15) } else { (hour - 1, 45) };
                self.time(hour + token.half_day(hour), minute, 0)?;
            }
            Rule::WeekdayOf => {
                let (amount, behaviour) = token.amount();
                relative.is_first_weekday_of = Some(amount > 0);
                relative.working_days = None;
                let behaviour = if amount > 0 {
                    Behaviour::From
                } else {
                    behaviour
                };
                self.unit(&mut token, amount, behaviour)?;
            }
            Rule::Time12 | Rule::Time24 => self.clock(token, rule, 7)?,
            Rule::TimeSql => self.clock(token, rule, usize::MAX)?,
            Rule::TimeOrYear => {
                match self.times {
                    0 => {
                        (self.hour, self.minute) = (token.number(2), token.number(2));
                        self.second = Some(0);
                    }
                    1 => self.year = token.number(4),
                    _ => return None,
                }
                self.times += 1;
            }
            Rule::TimeDigits => {
                let (hour, minute) = (token.number(2)?, token.number(2)?);
                self.time(hour, minute, token.number(2)?)?;
            }
            Rule::American => {
                let (month, day) = (token.number(2), token.number(2));
                let year = token.0.starts_with('/').then(|| token.year()).flatten();
                self.date(year.or(self.year), month, day)?;
            }
            Rule::YearMonthDay => {
                let is_less = token.0.starts_with('-');
                let year = token.number(4)?;
                let year = if is_less { -year } else { year };
                let (month, day) = (token.number(2), token.number(2));
                self.date(Some(year), month, day)?;
            }
            Rule::ShortYearMonthDay => {
                let (year, month) = (token.year(), token.month_or_number());
                self.date(year, month, token.number(2))?;
            }
            Rule::YearMonth => {
                let (year, month) = (token.year(), token.number(2));
                self.date(year, month, Some(1))?;
            }
            Rule::DayMonthYear | Rule::DayMonth => {
                let day = token.number(2);
                token.day_suffix();
                let month = token.month();
                let year = if rule == Rule::DayMonth {
                    self.year
                } else {
                    token.year()
                };
                self.date(year, month, day)?;
            }
            Rule::DayMonthNumber => {
                let (day, month) = (token.number(2), token.number(2));
                self.date(token.year(), month, day)?;
            }
            Rule::MonthYear => {
                let is_year_first = token.0.starts_with(|c: char| c.is_ascii_digit());
                let first = is_year_first.then(|| token.year()).flatten();
                let month = token.month();
                self.date(first.or_else(|| token.year()), month, Some(1))?;
            }
            Rule::MonthDay => {
                let (month, day) = (token.month(), token.number(2));
                self.date(token.year(), month, day)?;
            }
            Rule::MonthDayTime12 | Rule::MonthDayTime24 => {
                let (month, day) = (token.month(), token.number(2));
                self.date(self.year, month, day)?;
                self.clock(token, rule, 7)?;
            }
            Rule::Month => self.date(self.year, token.month(), self.day)?,
            Rule::DateDigits => {
                let (year, month) = (token.number(4), token.number(2));
                self.date(year, month, token.number(2))?;
            }
            Rule::DateAndTime => {
                let (year, month) = (token.number(4), token.number(2));
                self.date(year, month, token.number(2))?;
                let (hour, minute) = (token.number(2)?, token.number(2)?);
                self.time(hour, minute, token.number(2)?)?;
                self.micros = token.fraction(8).unwrap_or(0);
                if !token.0.is_empty() {
                    self.zone = Some(token.zone()?);
                }
            }
            Rule::DayOfYear => {
                let year = token.number(4);
                self.date(year, Some(1), token.number(3))?;
            }
            Rule::Week | Rule::WeekAndDay => {
                let (year, week) = (token.number(4)?, token.number(2)?);
                let day = token.number(1).unwrap_or(1);
                let first = weekday(days(year, 1, 1)?);
                let before = if first > 4 { first - 7 } else { first };
                self.relative.day = (week - 1) * 7 + day - before;
                self.date(Some(year), Some(1), Some(1))?;
            }
            Rule::Log => {
                let (day, month) = (token.number(2), token.month());
                self.date(token.number(4), month, day)?;
                let (hour, minute) = (token.number(2)?, token.number(2)?);
                self.time(hour, minute, token.number(2)?)?;
                self.zone = Some(token.zone()?);
            }
            Rule::Year => self.year = token.number(4),
            Rule::Ago => relative.turn_back(),
            Rule::Weekday => {
                let day = match token.unit()? {
                    Unit::Weekday(day) => day,
                    // PHP takes `weekday` alone for the first one.
                    _ => 1,
                };
                relative.weekday = Some(day);
                if relative.behaviour != Behaviour::InWeek {
                    relative.behaviour = Behaviour::From;
                }
                self.midnight();
            }
            Rule::RelativeWeek => {
                let (amount, behaviour) = token.amount();
                self.unit(&mut token, amount, behaviour)?;
                self.relative.behaviour = Behaviour::InWeek;
                self.relative.weekday.get_or_insert(1);
            }
            Rule::RelativeText => {
                while !token.0.is_empty() {
                    let (amount, behaviour) = token.amount();
                    self.unit(&mut token, amount, behaviour)?;
                }
            }
            Rule::Relative => {
                let amount = token.signed()?;
                self.unit(&mut token, amount, Behaviour::From)?;
            }
            Rule::Zone => {
                let zone = token.zone();
                self.zone(zone)?;
            }
        }
        Some(())
    }

    fn date(&mut self, year: Option<i64>, month: Option<i64>, day: Option<i64>) -> Option<()> {
        (self.year, self.month, self.day) = (year, month, day);
        let is_first = !std::mem::replace(&mut self.has_date, true);
        is_first.then_some(())
    }

    fn time(&mut self, hour: i64, minute: i64, second: i64) -> Option<()> {
        (self.hour, self.minute) = (Some(hour), Some(minute));
        self.second = Some(second);
        self.times += 1;
        (self.times == 1).then_some(())
    }

    /// Forgets the time.
    fn midnight(&mut self) {
        (self.hour, self.minute, self.second) = (Some(0), Some(0), Some(0));
        (self.micros, self.times) = (0, 0);
    }

    /// Reads the rest of `token` as a time such as `10:30:15.5` or `10:30 pm`.
    /// PHP takes a digit after the first `most` of a fraction for a zone.
    fn clock(&mut self, mut token: Token, rule: Rule, most: usize) -> Option<()> {
        let hour = token.number(2)?;
        let is_part = |token: &Token| token.0.starts_with([':', '.']);
        let (mut minute, mut second) = (0, 0);
        if is_part(&token) {
            minute = token.number(2)?;
        }
        // PHP takes what comes now for a zone, and there is none such.
        if rule == Rule::MonthDayTime24 && token.0.starts_with('.') {
            return None;
        }
        if is_part(&token) {
            second = token.number(2)?;
        }
        if is_part(&token) {
            self.micros = token.fraction(most)?;
        }
        if [Rule::Time12, Rule::TimeSql, Rule::MonthDayTime12].contains(&rule) {
            return self.time(hour + token.half_day(hour), minute, second);
        }
        if !token.0.is_empty() {
            self.zone = Some(token.zone()?);
        }
        self.time(hour, minute, second)
    }

    fn zone(&mut self, zone: Option<Zone>) -> Option<()> {
        self.zones += 1;
        match self.zones {
            1 => self.zone = Some(zone?),
            // PHP only warns, and doesn't look at the second one.
            2 => {}
            _ => return None,
        }
        Some(())
    }

    /// Adds `amount` of the unit that comes next.
    fn unit(&mut self, token: &mut Token, amount: i64, behaviour: Behaviour) -> Option<()> {
        let relative = &mut self.relative;
        let add = |to: &mut i64, times: i64| {
            *to = to.checked_add(amount.checked_mul(times)?)?;
            Some(())
        };
        match token.unit()? {
            Unit::Micros(times) => add(&mut relative.micros, times),
            Unit::Second => add(&mut relative.second, 1),
            Unit::Minute => add(&mut relative.minute, 1),
            Unit::Hour => add(&mut relative.hour, 1),
            Unit::Days(times) => add(&mut relative.day, times),
            Unit::Month => add(&mut relative.month, 1),
            Unit::Year => add(&mut relative.year, 1),
            Unit::Weekday(day) => {
                let weeks = if amount > 0 { amount - 1 } else { amount };
                relative.day = relative.day.checked_add(weeks.checked_mul(7)?)?;
                relative.weekday = Some(day);
                relative.behaviour = behaviour;
                self.midnight();
                Some(())
            }
            Unit::WorkingDay => {
                relative.working_days = Some(amount);
                relative.is_first_weekday_of = None;
                self.midnight();
                Some(())
            }
        }
    }

    /// Fills in what the text doesn't say, and counts.
    fn found(mut self, zone: &TimeZone, now: Timestamp) -> Option<Found> {
        if self.has_date && self.times == 0 {
            self.midnight();
        }
        let basis = if self.hour.is_none() || self.minute.is_none() || self.second.is_none() {
            Basis::Now
        } else if self.year.is_none() || self.month.is_none() || self.day.is_none() {
            Basis::Today
        } else {
            Basis::Fixed
        };
        let now = now.to_zoned_datetime(zone.clone());
        let year = self.year.unwrap_or_else(|| now.year().into());
        let mut month = self.month.unwrap_or_else(|| now.month().into());
        let mut day = self.day.unwrap_or_else(|| now.day().into());
        let hour = self.hour.unwrap_or_else(|| now.hour().into());
        let minute = self.minute.unwrap_or_else(|| now.minute().into());
        let second = self.second.unwrap_or_else(|| now.second().into());

        let relative = &mut self.relative;
        if let Some(is_first) = relative.is_first_weekday_of {
            day = 1;
            month = month.checked_add(std::mem::take(&mut relative.month))?;
            month = month.checked_add(i64::from(!is_first))?;
        }
        if let Some(is_first) = relative.is_first_day_of {
            (month, day) = first_or_last(month, is_first);
        }
        // Each step starts from a date that is there, and a time in its day.
        let clock = hour * 3600 + minute * 60 + second;
        let mut date = days(year, month, day)? + clock.div_euclid(86400);
        let has_weekday = relative.weekday.is_some() || relative.working_days.is_some();
        if has_weekday && civil(date).0 < 0 {
            // PHP's weekdays are wrong there.
            return None;
        }
        if let Some(wanted) = relative.weekday {
            date = relative.to_weekday(date, wanted);
        }
        let (year, month, day) = civil(date);
        let mut month = month.checked_add(relative.month)?;
        let mut day = day.checked_add(relative.day)?;
        if let Some(is_first) = relative.is_first_day_of {
            (month, day) = first_or_last(month, is_first);
        }
        let date = days(year.checked_add(relative.year)?, month, day)?;
        let mut clock = clock.rem_euclid(86400);
        for (added, seconds) in [
            (relative.hour, 3600),
            (relative.minute, 60),
            (relative.second, 1),
        ] {
            clock = clock.checked_add(added.checked_mul(seconds)?)?;
        }
        clock =
            clock.checked_add((self.micros.checked_add(relative.micros)?).div_euclid(1_000_000))?;
        let mut local = date.checked_mul(86400)?.checked_add(clock)?;
        if let Some(count) = relative.working_days {
            let more = after_working_days(weekday(local.div_euclid(86400)), count);
            local = local.checked_add(more.checked_mul(86400)?)?;
        }
        let zone = self.zone.as_ref().map_or(zone, |own| &own.zone);
        let seconds = local.checked_sub(offset_for(local, zone)?)?;
        let (zone, basis) = (self.zone, basis);
        Some(Found {
            seconds,
            zone,
            basis,
        })
    }
}

impl Relative {
    /// `ago`. PHP forgets the parts of a second.
    fn turn_back(&mut self) {
        for part in [
            &mut self.year,
            &mut self.month,
            &mut self.day,
            &mut self.hour,
            &mut self.minute,
            &mut self.second,
        ] {
            *part = part.saturating_neg();
        }
        // Sunday has to be less than 0 as well.
        self.weekday = self.weekday.map(|day| if day == 0 { -7 } else { -day });
        self.working_days = self.working_days.map(i64::saturating_neg);
    }

    /// The day `wanted`, counted from `date`.
    fn to_weekday(&self, date: i64, wanted: i64) -> i64 {
        let today = weekday(date);
        if self.behaviour == Behaviour::InWeek {
            // A week ends with Sunday.
            let wanted = match (today, wanted) {
                (0, 1..) => wanted - 7,
                (1.., 0) => 7,
                _ => wanted,
            };
            return date - today + wanted;
        }
        if wanted < 0 {
            return date - (7 - (wanted.abs() - today));
        }
        let difference = wanted - today;
        let is_past = if self.day < 0 {
            difference < 0
        } else {
            difference <= -i64::from(self.behaviour == Behaviour::From)
        };
        date + difference + if is_past { 7 } else { 0 }
    }
}

/// The month and day for the first or last day of a month. The day before the
/// first of the next month is its day 0.
fn first_or_last(month: i64, is_first: bool) -> (i64, i64) {
    if is_first {
        (month, 1)
    } else {
        (month.saturating_add(1), 0)
    }
}

/// How many days `count` working days are, from such a weekday.
fn after_working_days(today: i64, count: i64) -> i64 {
    let rest = count % 5;
    let more = if count > 0 {
        match (rest, today) {
            (0, 0) => -2,
            (0, 6) => -1,
            (0, _) => 0,
            (_, 6) => rest + 1,
            _ if today + rest > 5 => rest + 2,
            _ => rest,
        }
    } else {
        match (rest, today) {
            (0, 6) => 2,
            (0, 0) => 1,
            (0, _) => 0,
            (_, 0) => rest - 1,
            _ if today + rest < 1 => rest - 2,
            _ => rest,
        }
    };
    count / 5 * 7 + more
}

/// The seconds from UTC at a local time, which is given as if it were in UTC. If
/// the clock shows it twice, or never, this takes the same offset as PHP.
fn offset_for(local: i64, zone: &TimeZone) -> Option<i64> {
    let first = offset_at(local, zone)?;
    let second = offset_at(local.checked_sub(first)?, zone)?;
    let change = Timestamp::from_second(last_known(local - first) + 1).ok()?;
    let change = zone.preceding(change).next();
    let in_change = change.is_some_and(|change| {
        let (change, time) = (change.timestamp().as_second(), local - second);
        time >= change + first - second && time < change
    });
    Some(if in_change { first } else { second })
}

/// The seconds from UTC, as PHP 7.4 knows them.
fn offset_at(seconds: i64, zone: &TimeZone) -> Option<i64> {
    let at = Timestamp::from_second(last_known(seconds)).ok()?;
    Some(zone.to_offset(at).seconds().into())
}

/// PHP 7.4 knows no changes of the clock after 2037.
pub(super) fn last_known(seconds: i64) -> i64 {
    const END_OF_2037: i64 = 2_145_916_799;
    seconds.min(END_OF_2037)
}

/// The days from 1970-01-01 to this date. Months and days can be out of range,
/// and run into the next year or month. Fails for years which are far off.
fn days(year: i64, month: i64, day: i64) -> Option<i64> {
    let year = year.checked_add((month - 1).div_euclid(12))?;
    if year.abs() > 1_000_000 {
        return None;
    }
    // The year starts in March, so that a leap day is its last.
    let month = (month - 1).rem_euclid(12);
    let (year, month) = if month < 2 {
        (year - 1, month + 10)
    } else {
        (year, month - 2)
    };
    let (era, year) = (year.div_euclid(400), year.rem_euclid(400));
    let days = era * 146_097 + year * 365 + year / 4 - year / 100 + (153 * month + 2) / 5;
    (days - 719_468 - 1).checked_add(day)
}

/// The year, month and day of a day from 1970-01-01.
fn civil(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let (era, day) = (days.div_euclid(146_097), days.rem_euclid(146_097));
    let year = (day - day / 1460 + day / 36524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let (more, month) = if month < 10 {
        (0, month + 3)
    } else {
        (1, month - 9)
    };
    (era * 400 + year + more, month, day)
}

/// From 0 for Sunday.
fn weekday(days: i64) -> i64 {
    (days + 4).rem_euclid(7)
}

enum Unit {
    Micros(i64),
    Second,
    Minute,
    Hour,
    Days(i64),
    Month,
    Year,
    Weekday(i64),
    WorkingDay,
}

/// What is left of a piece of the text.
#[derive(Clone, Copy)]
struct Token<'a>(&'a str);

impl<'a> Token<'a> {
    /// The next number, with at most so many digits. Skips what is before it.
    fn number(&mut self, most: usize) -> Option<i64> {
        let start = self.0.find(|c: char| c.is_ascii_digit())?;
        let text = &self.0[start..];
        let digits = text.bytes().take(most).take_while(u8::is_ascii_digit);
        let (number, rest) = text.split_at(digits.count());
        self.0 = rest;
        number.parse().ok()
    }

    /// The next number, with the signs before it.
    fn signed(&mut self) -> Option<i64> {
        let start = self.0.find(|c: char| c.is_ascii_digit())?;
        let is_less = self.0[..start].matches('-').count() % 2 == 1;
        let number = self.number(24)?;
        Some(if is_less { -number } else { number })
    }

    /// A year, which can have fewer than four digits.
    fn year(&mut self) -> Option<i64> {
        let before = self.0;
        let year = self.number(4)?;
        let start = before.len()
            - before
                .trim_start_matches(|c: char| !c.is_ascii_digit())
                .len();
        let length = before.len() - start - self.0.len();
        Some(match year {
            0..70 if length < 4 => year + 2000,
            70..100 if length < 4 => year + 1900,
            _ => year,
        })
    }

    fn word(&mut self) -> &'a str {
        let is_letter = |c: char| c.is_ascii_alphabetic();
        let end = self.0.find(|c| !is_letter(c)).unwrap_or(self.0.len());
        let (word, rest) = self.0.split_at(end);
        self.0 = rest;
        word
    }

    fn day_suffix(&mut self) {
        let start = self.0.get(..2).unwrap_or("").to_ascii_lowercase();
        if ["st", "nd", "rd", "th"].contains(&&*start) {
            self.0 = &self.0[2..];
        }
    }

    fn month(&mut self) -> Option<i64> {
        const NAMES: [&str; 12] = [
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
        const ROMAN: [&str; 12] = [
            "i", "ii", "iii", "iv", "v", "vi", "vii", "viii", "ix", "x", "xi", "xii",
        ];
        self.0 = self.0.trim_start_matches([' ', '\t', '-', '.', '/']);
        let word = self.word().to_ascii_lowercase();
        if word == "sept" {
            return Some(9);
        }
        let is_name = |name: &&str| word == **name || word.len() == 3 && name.starts_with(&word);
        // `iii` and `vii` have three letters too.
        let index = ROMAN.iter().position(|name| word == *name);
        let index = index.or_else(|| NAMES.iter().position(is_name))?;
        i64::try_from(index + 1).ok()
    }

    fn month_or_number(&mut self) -> Option<i64> {
        self.0 = self.0.strip_prefix('-').unwrap_or(self.0);
        if self.0.starts_with(|c: char| c.is_ascii_digit()) {
            self.number(2)
        } else {
            self.month()
        }
    }

    /// Reads `.5`, with at most so many digits, in millionths.
    fn fraction(&mut self, most: usize) -> Option<i64> {
        let rest = self.0.strip_prefix(['.', ':'])?;
        let digits = rest.bytes().take(most).take_while(u8::is_ascii_digit);
        let (digits, rest) = rest.split_at(digits.count());
        self.0 = rest;
        format!("{digits:0<6}")[..6].parse().ok()
    }

    /// The hours that `am` or `pm` adds, if it is there.
    fn half_day(self, hour: i64) -> i64 {
        match (self.0.find(['a', 'A']), self.0.find(['p', 'P'])) {
            (Some(_), _) if hour == 12 => -12,
            (None, Some(_)) if hour != 12 => 12,
            _ => 0,
        }
    }

    /// A word such as `next` or `third`.
    fn amount(&mut self) -> (i64, Behaviour) {
        const NUMBERS: [&str; 12] = [
            "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth",
            "tenth", "eleventh", "twelfth",
        ];
        self.0 = self.0.trim_start_matches([' ', '\t', '-', '/']);
        let word = self.word().to_ascii_lowercase();
        match &*word {
            "next" => (1, Behaviour::After),
            "last" | "previous" => (-1, Behaviour::After),
            "this" => (0, Behaviour::From),
            _ => {
                let index = NUMBERS.iter().position(|name| *name == word);
                let number = index.map_or(0, |at| at as i64 + 1);
                (if word == "eight" { 8 } else { number }, Behaviour::After)
            }
        }
    }

    fn unit(&mut self) -> Option<Unit> {
        self.0 = self.0.trim_start_matches([' ', '\t']);
        let word = self.word().to_ascii_lowercase();
        let one = word.strip_suffix('s').unwrap_or(&word);
        const DAYS: [&str; 7] = [
            "sunday",
            "monday",
            "tuesday",
            "wednesday",
            "thursday",
            "friday",
            "saturday",
        ];
        let is_day = |name: &&str| *one == **name || word.len() == 3 && name.starts_with(&word);
        if let Some(day) = DAYS.iter().position(is_day) {
            return Some(Unit::Weekday(day as i64));
        }
        Some(match one {
            "m" | "msec" | "millisecond" => Unit::Micros(1000),
            "usec" | "microsecond" => Unit::Micros(1),
            "sec" | "second" => Unit::Second,
            "min" | "minute" => Unit::Minute,
            "hour" => Unit::Hour,
            "day" => Unit::Days(1),
            "week" => Unit::Days(7),
            "fortnight" | "forthnight" => Unit::Days(14),
            "month" => Unit::Month,
            "year" => Unit::Year,
            "weekday" => Unit::WorkingDay,
            _ => return None,
        })
    }

    fn zone(&mut self) -> Option<Zone> {
        let text = self.0.trim_start_matches([' ', '\t', '(']);
        zone(text.trim_end_matches([')', '\0']))
    }
}

/// A zone such as `+01:00`, `EST` or `Europe/London`, as PHP reads it.
pub(super) fn zone(text: &str) -> Option<Zone> {
    let signed = text
        .strip_prefix("GMT")
        .filter(|rest| rest.starts_with(['+', '-']))
        .unwrap_or(text);
    if let Some(digits) = signed.strip_prefix(['+', '-']) {
        let size = offset(digits)?;
        let seconds = if signed.starts_with('-') { -size } else { size };
        return Some(Zone {
            zone: TimeZone::fixed(Offset::from_seconds(seconds).ok()?),
            name: ZoneName::Offset,
        });
    }
    let lower = text.to_ascii_lowercase();
    // The one name in both lists that PHP looks up in the other one.
    if text != "UTC"
        && let Some((_, seconds, is_summer)) = ZONES.iter().find(|(name, ..)| *name == lower)
    {
        return Some(Zone {
            zone: TimeZone::fixed(Offset::from_seconds(*seconds).ok()?),
            name: ZoneName::Short(text.to_ascii_uppercase(), *is_summer),
        });
    }
    Some(Zone {
        zone: time_zone(text)?,
        name: ZoneName::Place(text.to_owned()),
    })
}

/// The seconds in `5`, `05`, `530`, `0530`, `5:30` or `05:30`.
fn offset(digits: &str) -> Option<i32> {
    let (hours, minutes) = match digits.split_once(':') {
        Some((hours, "")) => (hours.parse().ok()?, 0),
        Some((hours, minutes)) => (hours.parse().ok()?, minutes.parse().ok()?),
        None => {
            let number: i32 = digits.parse().ok()?;
            if digits.len() < 3 {
                (number, 0)
            } else {
                (number / 100, number % 100)
            }
        }
    };
    Some(hours * 3600 + minutes * 60)
}
