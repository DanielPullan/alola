//! Twig's `date` filter.

use minijinja::value::Value;
use minijinja::{Error, State};

use super::value::{Php, charge, fail, php, text};
use super::{Args, Helper, filter};
use crate::date::{self, Zone};
use crate::theme::pico_api::request;

pub(super) const HELPERS: &[Helper] = &[filter("date", &["format", "timezone"], date)];

/// Twig's own default. Pico's `date_format` is for `date_formatted` only.
const FORMAT: &str = "F j, Y H:i";

fn date(state: &State, args: &Args) -> Result<Value, Error> {
    // Looking up zones takes a while.
    charge(state, 50)?;
    let request = request()?;
    let site_name = request.timezone();
    let site = Zone::new(site_name).ok_or_else(|| fail("the site's timezone is unknown"))?;
    let site_zone = date::time_zone(site_name).unwrap_or(jiff::tz::TimeZone::UTC);

    let value = text(args.get(0))?;
    let digits = value.strip_prefix('-').unwrap_or(&value);
    let (time, own_zone) = if value.is_empty() || value == "now" {
        (jiff::Timestamp::now().as_second(), None)
    } else if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
        let time = value.parse().map_err(|_| fail("the date is too far off"))?;
        (time, Some(Zone::of_timestamps()))
    } else {
        date::parse_zoned(&value, &site_zone).ok_or_else(|| {
            let start: String = value.chars().take(40).collect();
            fail(format!(
                "can't read the date \"{start}\"; write it like 2020-01-31 or 2020-01-31 10:30"
            ))
        })?
    };
    let zone = match args.not_null(2) {
        None => site,
        Some(zone) if matches!(php(zone), Php::Bool(false)) => own_zone.unwrap_or(site),
        Some(zone) => {
            let name = text(zone)?;
            Zone::new(&name).ok_or_else(|| fail(format!("unknown timezone \"{name}\"")))?
        }
    };
    let format = args.not_null(1).map_or(Ok(FORMAT.into()), text)?;
    charge(state, format.len() / 2)?;
    date::php_format(&format, time, &zone)
        .map(Value::from)
        .map_err(fail)
}
