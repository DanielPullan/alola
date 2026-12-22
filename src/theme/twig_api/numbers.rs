//! Sums and numbers as PHP does them, and `random`.

use std::hash::{BuildHasher, Hasher, RandomState};

use minijinja::value::Value;
use minijinja::{Error, State};

use super::value::{
    Builder, Php, fail, is_array, not_a_number, note, number, php, text, values, whole,
};
use super::{Args, Helper, filter, function, test};
use crate::php::{Num, numeric};

pub(super) const HELPERS: &[Helper] = &[
    function("twig_math", &["", "", ""], twig_math),
    function("twig_random", &["values", "max"], random),
    filter("abs", &[], |_, args| {
        Ok(match number(args.get(0))? {
            Num::Int(n) => match n.checked_abs() {
                Some(n) => n.into(),
                None => (n as f64).abs().into(),
            },
            Num::Float(n) => n.abs().into(),
        })
    }),
    filter("bitwise_and", &["b"], |_, args| {
        Ok((whole(args.get(0))? & whole(args.get(1))?).into())
    }),
    filter("bitwise_or", &["b"], |_, args| {
        Ok((whole(args.get(0))? | whole(args.get(1))?).into())
    }),
    filter("bitwise_xor", &["b"], |_, args| {
        Ok((whole(args.get(0))? ^ whole(args.get(1))?).into())
    }),
    filter("round", &["precision", "method"], round),
    filter(
        "number_format",
        &["decimal", "decimalPoint", "thousandSep"],
        number_format,
    ),
    test("even", &[], |_, args| {
        Ok((whole(args.get(0))? % 2 == 0).into())
    }),
    test("odd", &[], |_, args| {
        Ok((whole(args.get(0))? % 2 != 0).into())
    }),
    test("divisible_by", &[""], |_, args| {
        Ok((remainder(args.get(0), args.get(1))? == 0).into())
    }),
];

/// A number from 0 to `last`. It is not for secrets.
fn roll(last: u64) -> u64 {
    // The standard library starts each of these with other keys.
    let number = RandomState::new().build_hasher().finish();
    last.checked_add(1).map_or(number, |count| number % count)
}

/// Twig's `random`: an item of a list, a letter of a text, or a whole number.
fn random(_: &State, args: &Args) -> Result<Value, Error> {
    /// The most that PHP's `mt_rand` gives.
    const LARGEST: i64 = i32::MAX as i64;
    let values_in = args.get(0);
    let max = args.not_null(1);
    let between = |low: i64, high: i64| {
        // PHP gives `false` then.
        if high < low {
            return Value::from(false);
        }
        low.wrapping_add_unsigned(roll(high.abs_diff(low))).into()
    };
    let items = match php(values_in) {
        Php::Null => return Ok(between(0, max.map_or(Ok(LARGEST), loose_whole)?)),
        Php::Int(_) | Php::Float(_) => {
            let first = whole(values_in)?;
            return Ok(match max {
                Some(max) => between(first, loose_whole(max)?),
                None => between(first.min(0), first.max(0)),
            });
        }
        Php::Text("") => return Ok("".into()),
        Php::Text(text) => {
            // Twig doesn't cut before a line end that is the last letter.
            let last = text.char_indices().next_back().map_or(0, |(at, _)| at);
            let has_end = last > 0 && text.ends_with('\n');
            let cuts = text.char_indices().map(|(at, _)| at);
            let cuts = cuts.filter(|at| !has_end || *at < last);
            let picked = roll(cuts.clone().count() as u64 - 1) as usize;
            let mut ends = cuts.skip(picked);
            let start = ends.next().unwrap_or(0);
            let end = ends.next().unwrap_or(text.len());
            return Ok(text[start..end].into());
        }
        _ if is_array(values_in) => values(values_in),
        _ => return Ok(values_in.clone()),
    };
    let Some(last) = items.len().checked_sub(1) else {
        return Err(fail("`random` can't pick from an empty list"));
    };
    Ok(items[roll(last as u64) as usize].clone())
}

/// `(int) $value`.
fn loose_whole(value: &Value) -> Result<i64, Error> {
    if is_array(value) {
        return Err(fail("the second argument of `random` must be a number"));
    }
    whole(&loose_number(value)?.into())
}

fn remainder(a: &Value, b: &Value) -> Result<i64, Error> {
    let (a, b) = (whole(a)?, whole(b)?);
    if b == 0 {
        return Err(by_zero());
    }
    // The only overflow is the lowest number by -1, which leaves nothing.
    Ok(a.checked_rem(b).unwrap_or(0))
}

fn by_zero() -> Error {
    fail("division by zero")
}

fn twig_math(_: &State, args: &Args) -> Result<Value, Error> {
    let op = args.get(1).as_str().unwrap_or_default();
    if op == "%" {
        return Ok(remainder(args.get(0), args.get(2))?.into());
    }
    let (a, b) = (number(args.get(0))?, number(args.get(2))?);
    let (x, y) = (a.float(), b.float());
    if matches!(op, "/" | "//") && y == 0.0 {
        return Err(by_zero());
    }
    // Whole numbers stay whole if the answer is and fits.
    let exact = match (a, b) {
        (Num::Int(a), Num::Int(b)) => match op {
            "+" => a.checked_add(b),
            "-" => a.checked_sub(b),
            "*" => a.checked_mul(b),
            "/" | "//" if a.checked_rem(b) == Some(0) => a.checked_div(b),
            "**" => u32::try_from(b).ok().and_then(|b| a.checked_pow(b)),
            _ => None,
        },
        _ => None,
    };
    if let Some(answer) = exact {
        return Ok(answer.into());
    }
    Ok(match op {
        "+" => x + y,
        "-" => x - y,
        "*" => x * y,
        "/" => x / y,
        "//" => return Ok(whole(&(x / y).floor().into())?.into()),
        "**" => x.powf(y),
        _ => return Err(fail(format!("unknown sum \"{op}\""))),
    }
    .into())
}

/// Rounds halves away from zero. A half is one in the shortest decimal text
/// of the number, so 1.005 is a half although its bits are a little less.
fn round_half_up(number: f64, places: i64) -> f64 {
    if !number.is_finite() || places > 400 {
        return number;
    }
    let short = format!("{:e}", number.abs());
    let (digits, exponent) = short.split_once('e').unwrap_or((&short, "0"));
    let exponent: i64 = exponent.parse().unwrap_or_default();
    let digits: Vec<u8> = digits.bytes().filter(u8::is_ascii_digit).collect();
    // How many of the digits stay.
    let kept = exponent.saturating_add(places).saturating_add(1);
    if kept >= digits.len() as i64 {
        return number;
    }
    let up = usize::try_from(kept).is_ok_and(|at| digits[at] >= b'5');
    let kept = usize::try_from(kept).unwrap_or(0);
    let start: u64 = digits[..kept]
        .iter()
        .fold(0, |sum, digit| sum * 10 + u64::from(digit - b'0'));
    let rounded = format!("{}e{}", start + u64::from(up), -places);
    let rounded: f64 = rounded.parse().unwrap_or(number);
    rounded.copysign(number)
}

fn round(_: &State, args: &Args) -> Result<Value, Error> {
    let value = number(args.get(0))?.float();
    let places = whole(args.get(1))?;
    let method = match args.given(2) {
        Some(method) => text(method)?,
        None => "common".into(),
    };
    let scaled = |cut: fn(f64) -> f64| {
        let by = 10_f64.powf(places as f64);
        cut(value * by) / by
    };
    let rounded = match &*method {
        "common" => round_half_up(value, places),
        "ceil" => scaled(f64::ceil),
        "floor" => scaled(f64::floor),
        _ => {
            return Err(fail(
                "the `round` filter only knows \"common\", \"ceil\" and \"floor\"",
            ));
        }
    };
    if rounded.is_nan() {
        return Err(fail("the precision of `round` is too large"));
    }
    Ok(rounded.into())
}

/// `(float) $value`: the number that text starts with, or 0.
fn loose_number(value: &Value) -> Result<f64, Error> {
    let text = match php(value) {
        Php::Safe(_) => return Err(not_a_number()),
        Php::Text(text) => text,
        _ => return Ok(number(value)?.float()),
    };
    let text = text.trim_start_matches([' ', '\t', '\n', '\r', '\u{b}', '\u{c}']);
    let digits = |from: usize| {
        let rest = text.as_bytes().get(from..).unwrap_or_default();
        rest.iter().take_while(|b| b.is_ascii_digit()).count()
    };
    let sign = |at: usize| usize::from(matches!(text.as_bytes().get(at), Some(b'+' | b'-')));
    let mut end = sign(0);
    end += digits(end);
    if text.as_bytes().get(end) == Some(&b'.') {
        end += 1 + digits(end + 1);
    }
    if matches!(text.as_bytes().get(end), Some(b'e' | b'E')) {
        let power = end + 1 + sign(end + 1);
        if digits(power) > 0 {
            end = power + digits(power);
        }
    }
    Ok(numeric(&text[..end]).map_or(0.0, Num::float))
}

fn number_format(_: &State, args: &Args) -> Result<Value, Error> {
    let value = loose_number(args.get(0))?;
    if !value.is_finite() {
        return Err(fail("`number_format` needs an ordinary number"));
    }
    let places = args.not_null(1).map_or(Ok(0), whole)?;
    let Ok(places @ 0..=100) = usize::try_from(places) else {
        return Err(fail("`number_format` takes from 0 to 100 decimals"));
    };
    let or = |at, default: &'static str| args.not_null(at).map_or(Ok(default.into()), text);
    let (point, separator) = (or(2, ".")?, or(3, ",")?);

    let rounded = round_half_up(value, places as i64);
    let digits = format!("{:.places$}", rounded.abs());
    // Working out so many digits takes a while.
    note(digits.len() * 64);
    let (before, after) = digits.split_once('.').unwrap_or((&digits, ""));
    let mut out = Builder::default();
    if rounded < 0.0 {
        out.push("-")?;
    }
    for (at, digit) in before.char_indices() {
        if at > 0 && (before.len() - at) % 3 == 0 {
            out.push(&separator)?;
        }
        out.push(digit.encode_utf8(&mut [0; 4]))?;
    }
    if places > 0 {
        out.push(&point)?;
        out.push(after)?;
    }
    Ok(out.0.into())
}
