//! PHP's `filter_var`, for Pico's `url_param` and `form_param`.
//!
//! Filters and flags which aren't here are errors. An unknown name gives
//! false, as in Pico.

use std::collections::HashMap;

use minijinja::Error;
use minijinja::value::Value;
use percent_encoding::percent_decode_str;

use super::twig_api::value::{
    Php, fail, is_array, item, not_a_number, number, php, text, truth, values, whole,
};
use super::twig_api::{Args, strip_tags};
use crate::php::{Num, numeric};

/// The most parameters read from a URL, as in PHP.
const PARAMS_LIMIT: usize = 1000;

/// The parameters of a query string, as in PHP's `$_GET`. Those which are
/// lists have no value, because Pico doesn't take them.
pub(crate) fn parse_query(query: &str) -> HashMap<String, Option<String>> {
    let decode = |text: &str| {
        let text = text.replace('+', " ");
        percent_decode_str(&text).decode_utf8_lossy().into_owned()
    };
    let mut params = HashMap::new();
    for part in query
        .split('&')
        .filter(|part| !part.is_empty())
        .take(PARAMS_LIMIT)
    {
        let (name, value) = part.split_once('=').unwrap_or((part, ""));
        let name = decode(name);
        let name = name
            .trim_start_matches(' ')
            .split('\0')
            .next()
            .unwrap_or("");
        let (start, rest) = match name.find('[') {
            Some(at) if at > 0 => name.split_at(at),
            _ => (name, ""),
        };
        if start.is_empty() {
            continue;
        }
        let mut name = start.replace([' ', '.'], "_");
        if rest.contains(']') {
            params.insert(name, None);
            continue;
        }
        // A bracket which isn't closed.
        name.push_str(&rest.replacen('[', "_", 1));
        params.insert(name, Some(decode(value)));
    }
    params
}

#[derive(Clone, Copy, PartialEq)]
enum Filter {
    Int,
    Bool,
    Float,
    Stripped,
    SpecialChars,
    Raw,
    NumberInt,
    /// A real filter which is not here.
    Unsupported,
}

/// The numbers and names of PHP 8's filters. `callback` is left out, as Pico
/// refuses it.
const FILTERS: &[(i64, &[&str], Filter)] = &[
    (257, &["int"], Filter::Int),
    (258, &["bool", "boolean"], Filter::Bool),
    (259, &["float"], Filter::Float),
    (513, &["string", "stripped"], Filter::Stripped),
    (515, &["special_chars"], Filter::SpecialChars),
    (516, &["unsafe_raw"], Filter::Raw),
    (519, &["number_int"], Filter::NumberInt),
    (272, &["validate_regexp"], Filter::Unsupported),
    (273, &["validate_url"], Filter::Unsupported),
    (274, &["validate_email"], Filter::Unsupported),
    (275, &["validate_ip"], Filter::Unsupported),
    (276, &["validate_mac"], Filter::Unsupported),
    (277, &["validate_domain"], Filter::Unsupported),
    (514, &["encoded"], Filter::Unsupported),
    (517, &["email"], Filter::Unsupported),
    (518, &["url"], Filter::Unsupported),
    (520, &["number_float"], Filter::Unsupported),
    (522, &["full_special_chars"], Filter::Unsupported),
    (523, &["add_slashes"], Filter::Unsupported),
];

/// `FILTER_NULL_ON_FAILURE`.
const NULL_ON_FAILURE: i64 = 0x800_0000;

/// Pico's `urlParamFunction` and `filterVariable`. The arguments are name,
/// filter, options and flags.
///
/// All of them are checked before the value. So what isn't supported fails for
/// the author of the theme, and not only once a visitor sends the parameter.
pub(crate) fn param(value: Option<&str>, args: &Args) -> Result<Value, Error> {
    let filter = args.get(1);
    let filter = match php(filter) {
        _ if !truth(filter) => None,
        Php::Safe(_) => return Err(not_a_number()),
        Php::Text(name) => FILTERS.iter().find(|(_, names, _)| names.contains(&name)),
        _ => {
            let wanted = whole(filter)?;
            FILTERS.iter().find(|(id, _, _)| *id == wanted)
        }
    };
    let options = args.not_null(2);
    let default = match options {
        Some(options) if is_array(options) => {
            Some(item(options, &"default".into())).filter(|default| !default.is_undefined())
        }
        other => other.cloned(),
    };
    // Pico's functions for templates check this first, whether there is a
    // parameter or not. The default doesn't count then.
    let Some(&(_, names, filter)) = filter else {
        return Ok(false.into());
    };
    if filter == Filter::Unsupported {
        return Err(fail(format!(
            "the filter \"{}\" of `url_param` and `form_param` is not supported yet",
            names[0]
        )));
    }
    let null_on_failure = is_null_on_failure(filter, args.not_null(3))?;
    let limit = |name: &str| -> Result<Option<Num>, Error> {
        let limit = options.map(|options| item(options, &name.into()));
        match limit.filter(|limit| !limit.is_undefined()) {
            Some(limit) if filter == Filter::Int => Ok(Some(Num::Int(whole(&limit)?))),
            Some(limit) if filter == Filter::Float => number(&limit).map(Some),
            _ => Ok(None),
        }
    };
    let (min, max) = (limit("min_range")?, limit("max_range")?);

    let Some(value) = value else {
        return Ok(default.unwrap_or_else(|| ().into()));
    };
    let is_within = |number: Num| {
        let is_at_most = |a: Num, b: Num| match (a, b) {
            (Num::Int(a), Num::Int(b)) => a <= b,
            (a, b) => a.float() <= b.float(),
        };
        min.is_none_or(|min| is_at_most(min, number))
            && max.is_none_or(|max| is_at_most(number, max))
    };
    let trimmed = value.trim_matches([' ', '\t', '\n', '\r', '\u{b}']);
    let valid: Option<Value> = match filter {
        Filter::Int => read_int(trimmed)
            .filter(|n| is_within(Num::Int(*n)))
            .map(Value::from),
        Filter::Float => read_float(trimmed)
            .filter(|n| is_within(Num::Float(*n)))
            .map(Value::from),
        Filter::Bool => match trimmed.to_ascii_lowercase().as_str() {
            "1" | "true" | "on" | "yes" => Some(true.into()),
            "0" | "false" | "off" | "no" | "" => Some(false.into()),
            _ => None,
        },
        _ => return Ok(sanitise(value, filter).into()),
    };
    let result = match (valid, null_on_failure) {
        (Some(value), _) => value,
        (None, true) => ().into(),
        (None, false) => false.into(),
    };
    // PHP can't tell a false which is right from a failure.
    let failed = if null_on_failure {
        result.is_none()
    } else {
        matches!(php(&result), Php::Bool(false))
    };
    Ok(match default {
        Some(default) if failed => default,
        _ => result,
    })
}

/// Reads the flags. This is the only one there is, and only for `bool` if it
/// is given by its name.
fn is_null_on_failure(filter: Filter, flags: Option<&Value>) -> Result<bool, Error> {
    let flags = match flags {
        Some(flags) if is_array(flags) => values(flags),
        Some(flag) => vec![flag.clone()],
        None => Vec::new(),
    };
    let mut null_on_failure = false;
    for flag in flags {
        let name = text(&flag)?;
        match numeric(&name) {
            Some(_) if whole(&name.as_ref().into())? == 0 => {}
            Some(_) if whole(&name.as_ref().into())? == NULL_ON_FAILURE => null_on_failure = true,
            None if filter == Filter::Bool && name.eq_ignore_ascii_case("null_on_failure") => {
                null_on_failure = true;
            }
            None if name.eq_ignore_ascii_case("none") => {}
            _ => {
                return Err(fail(format!(
                    "the flag \"{name}\" of `url_param` and `form_param` is not supported yet"
                )));
            }
        }
    }
    Ok(null_on_failure)
}

fn read_int(text: &str) -> Option<i64> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    let is_plain = digits.bytes().all(|b| b.is_ascii_digit());
    if !is_plain || (digits.starts_with('0') && digits != "0") {
        return None;
    }
    text.parse().ok()
}

fn read_float(text: &str) -> Option<f64> {
    let number = numeric(text)?.float();
    let is_zero = !text.bytes().any(|b| (b'1'..=b'9').contains(&b));
    (number.is_finite() && (number != 0.0 || is_zero)).then_some(number)
}

/// It can't fail, as visitors choose the value.
fn sanitise(value: &str, filter: Filter) -> String {
    let numbered = |wanted: fn(char) -> bool| -> String {
        let mut out = String::new();
        for c in value.chars() {
            if wanted(c) {
                out.push_str(&format!("&#{};", c as u32));
            } else {
                out.push(c);
            }
        }
        out
    };
    match filter {
        Filter::Stripped => strip_tags(&numbered(|c| c == '"' || c == '\''), true),
        Filter::SpecialChars => numbered(|c| "'\"<>&".contains(c) || c < ' '),
        Filter::NumberInt => {
            let is_kept = |c: &char| c.is_ascii_digit() || ['+', '-'].contains(c);
            value.chars().filter(is_kept).collect()
        }
        _ => value.to_owned(),
    }
}
