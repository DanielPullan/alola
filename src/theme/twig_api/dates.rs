//! Twig's `date`, as a filter and as a function.

use std::sync::Arc;

use minijinja::value::{Object, ObjectRepr, Value};
use minijinja::{Error, State};

use super::value::{Php, charge, fail, php, text};
use super::{Helper, filter, function};
use crate::date::{self, Zone};
use crate::theme::pico_api::request;

pub(super) const HELPERS: &[Helper] = &[
    filter("date", &["format", "timezone"], |state, args| {
        let date = Date::read(state, args.get(0), args.not_null(2))?;
        let format = args.not_null(1).map_or(Ok(FORMAT.into()), text)?;
        charge(state, format.len())?;
        date.format(&format)
    }),
    function("twig_date", &["date", "timezone"], |state, args| {
        Date::read(state, args.get(0), args.not_null(1)).map(Value::from_object)
    }),
];

/// Twig's own default. Pico's `date_format` is for `date_formatted` only.
const FORMAT: &str = "F j, Y H:i";

/// PHP's `DateTime`. It can be compared and given to `date`, but not printed.
#[derive(Debug, Clone)]
pub(crate) struct Date {
    /// In Unix time.
    seconds: i64,
    /// Only the present moment has them.
    micros: i32,
    zone: Zone,
}

/// Whether this is a method of PHP's `DateTime`, as Twig looks for one, or a
/// property, which a date sometimes has.
pub(crate) fn is_member(name: &str) -> bool {
    const NAMES: [&str; 19] = [
        "__construct",
        "__set_state",
        "__wakeup",
        "add",
        "createfromformat",
        "createfromimmutable",
        "diff",
        "format",
        "lasterrors",
        "modify",
        "offset",
        "setdate",
        "setisodate",
        "settime",
        "settimestamp",
        "settimezone",
        "sub",
        "timestamp",
        "timezone",
    ];
    let lower = name.to_ascii_lowercase();
    let without_get = lower.strip_prefix("get").unwrap_or(&lower);
    NAMES.contains(&without_get) || matches!(name, "date" | "timezone_type")
}

impl Date {
    /// Twig's `twig_date_converter`.
    fn read(state: &State, value: &Value, zone: Option<&Value>) -> Result<Date, Error> {
        // Looking up zones takes a while.
        charge(state, 50)?;
        let request = request()?;
        let site_name = request.timezone();
        let site = Zone::new(site_name).ok_or_else(|| fail("the site's timezone is unknown"))?;
        let mut date = match php(value) {
            Php::Date(date) => date.clone(),
            _ => {
                let text = text(value)?;
                charge(state, text.len() * 4)?;
                Date::from_text(&text, site_name, &site)?
            }
        };
        match zone {
            None => date.zone = site,
            Some(zone) if matches!(php(zone), Php::Bool(false)) => {}
            Some(zone) => {
                let name = text(zone)?;
                date.zone =
                    Zone::new(&name).ok_or_else(|| fail(format!("unknown timezone \"{name}\"")))?;
            }
        }
        Ok(date)
    }

    fn from_text(value: &str, site_name: &str, site: &Zone) -> Result<Date, Error> {
        let at = |seconds, zone: Option<Zone>| Date {
            seconds,
            micros: 0,
            zone: zone.unwrap_or_else(|| site.clone()),
        };
        if value.is_empty() || value == "now" {
            let now = jiff::Timestamp::now();
            return Ok(Date {
                micros: now.subsec_microsecond(),
                ..at(now.as_second(), None)
            });
        }
        let digits = value.strip_prefix('-').unwrap_or(value);
        if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
            let time = value.parse().map_err(|_| fail("the date is too far off"))?;
            return Ok(at(time, Some(Zone::of_timestamps())));
        }
        let site_zone = date::time_zone(site_name).unwrap_or(jiff::tz::TimeZone::UTC);
        let found =
            date::strtotime(value, &site_zone, jiff::Timestamp::now()).ok_or_else(|| {
                let start: String = value.chars().take(40).collect();
                fail(format!(
                    "can't read the date \"{start}\"; write it like 2020-01-31 or 2020-01-31 10:30"
                ))
            })?;
        Ok(at(found.seconds, found.zone))
    }

    fn format(&self, format: &str) -> Result<Value, Error> {
        date::php_format(format, self.seconds, &self.zone)
            .map(Value::from)
            .map_err(fail)
    }

    /// What Twig finds as the methods `getTimestamp` and `getOffset`, whose case
    /// doesn't matter. The other members are errors, and all else is undefined.
    pub(super) fn get(&self, name: &str) -> Result<Value, Error> {
        let lower = name.to_ascii_lowercase();
        let letter = match lower.strip_prefix("get").unwrap_or(&lower) {
            "timestamp" => "U",
            "offset" => "Z",
            _ if !is_member(name) => return Ok(Value::UNDEFINED),
            _ => {
                return Err(fail(format!(
                    "a date has no `{name}` here, only `timestamp` and `offset`; the `date` filter \
                     gives the rest"
                )));
            }
        };
        let number = date::php_format(letter, self.seconds, &self.zone).map_err(fail)?;
        Ok(number.parse::<i64>().unwrap_or_default().into())
    }

    /// What dates are compared by.
    pub(super) fn moment(&self) -> (i64, i32) {
        (self.seconds, self.micros)
    }
}

impl Object for Date {
    fn repr(self: &Arc<Self>) -> ObjectRepr {
        ObjectRepr::Plain
    }

    fn get_value(self: &Arc<Self>, key: &Value) -> Option<Value> {
        Some(self.get(&key.to_string()).unwrap_or_else(Value::from))
    }

    fn is_true(self: &Arc<Self>) -> bool {
        true
    }
}
