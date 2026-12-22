//! Comparing and sorting as PHP 8 does it.

use std::cmp::Ordering;

use minijinja::value::Value;
use minijinja::{Error, State};

use super::value::{
    Php, array, charge, check_count, entries, fail, is_array, is_empty_array, item, key, list,
    not_a_number, php, text, truth, values, whole,
};
use super::{Args, Helper, filter, function, test};
use crate::php::{Num, float_text, numeric};
use crate::theme::pico_api;

pub(super) const HELPERS: &[Helper] = &[
    function("twig_compare", &["", "", ""], twig_compare).quick(),
    function("twig_in", &["", ""], twig_in),
    function("twig_max", &[], twig_max),
    function("twig_min", &[], twig_min),
    function("twig_true", &[""], |_, args| Ok(truth(args.get(0)).into())).quick(),
    filter("sort", &[], sort),
    filter("sort_by", &["sortKeyPath", "fallback"], sort_by),
    test("none", &[], |_, args| {
        Ok(matches!(php(args.get(0)), Php::Null).into())
    })
    .quick(),
    test("empty", &[], |_, args| Ok(is_empty(args.get(0)).into())).quick(),
    test("iterable", &[], |_, args| Ok(is_array(args.get(0)).into())).quick(),
    test("same_as", &[""], |state, args| {
        identical(state, args.get(0), args.get(1)).map(Value::from)
    })
    .quick(),
];

/// What a comparison is for.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Want {
    /// Only whether the two are equal.
    Equality,
    Order,
}

/// PHP's `<=>`. `None` if neither is less and they aren't equal, as for maps
/// with other keys.
pub(super) fn compare(
    state: &State,
    a: &Value,
    b: &Value,
    want: Want,
) -> Result<Option<Ordering>, Error> {
    use Php::{Array, Bool, Float, Int, Null, Other, Safe, Text};
    charge(state, 1)?;
    let number = |a: Num, b: Num| match (a, b) {
        (Num::Int(a), Num::Int(b)) => Some(a.cmp(&b)),
        (a, b) => a.float().partial_cmp(&b.float()),
    };
    let with_text = |a: Num, b: &str| match numeric(b) {
        Some(b) => number(a, b),
        None => Some(number_text(a).as_bytes().cmp(b.as_bytes())),
    };
    Ok(match (php(a), php(b)) {
        (Other, _) | (_, Other) => return Err(fail("a macro can't be compared")),
        (Null, Text(b)) => Some("".cmp(b)),
        (Text(a), Null) => Some(a.cmp("")),
        (Null | Bool(_), _) | (_, Null | Bool(_)) => Some(truth(a).cmp(&truth(b))),
        (Safe(_), Int(_) | Float(_)) | (Int(_) | Float(_), Safe(_)) => return Err(not_a_number()),
        (Array, Array) => return compare_arrays(state, a, b, want),
        (Array, _) => Some(Ordering::Greater),
        (_, Array) => Some(Ordering::Less),
        (Int(a), Int(b)) => Some(a.cmp(&b)),
        (Int(a), Float(b)) => number(Num::Int(a), Num::Float(b)),
        (Float(a), Int(b)) => number(Num::Float(a), Num::Int(b)),
        (Float(a), Float(b)) => a.partial_cmp(&b),
        (Int(a), Text(b)) => with_text(Num::Int(a), b),
        (Float(a), Text(b)) => with_text(Num::Float(a), b),
        (Text(a), Int(b)) => with_text(Num::Int(b), a).map(Ordering::reverse),
        (Text(a), Float(b)) => with_text(Num::Float(b), a).map(Ordering::reverse),
        (Text(a) | Safe(a), Text(b) | Safe(b)) => {
            charge(state, a.len().min(b.len()) / 64)?;
            match (numeric(a), numeric(b)) {
                (Some(x), Some(y)) if !both_too_large(x, y) => number(x, y),
                _ => Some(a.as_bytes().cmp(b.as_bytes())),
            }
        }
    })
}

/// Numbers in text which don't fit are equal as floats, so PHP goes by the
/// text.
fn both_too_large(a: Num, b: Num) -> bool {
    match (a, b) {
        (Num::Float(a), Num::Float(b)) => a == b && a.abs() >= i64::MAX as f64,
        _ => false,
    }
}

fn number_text(number: Num) -> String {
    match number {
        Num::Int(whole) => whole.to_string(),
        Num::Float(number) => float_text(number),
    }
}

fn compare_arrays(
    state: &State,
    a: &Value,
    b: &Value,
    want: Want,
) -> Result<Option<Ordering>, Error> {
    if pico_api::is_opaque(a) || pico_api::is_opaque(b) {
        // Pages lead to other pages, so they can't be gone through.
        return match (pico_api::is_same(a, b), want) {
            (true, _) => Ok(Some(Ordering::Equal)),
            (false, Want::Equality) => Ok(None),
            (false, Want::Order) => Err(fail(
                "pages can't be put in order themselves; use `sort_by` with one of their values",
            )),
        };
    }
    if let (Some(a), Some(b)) = (a.len(), b.len())
        && a != b
    {
        return Ok(Some(a.cmp(&b)));
    }
    let (a, b_entries) = (entries(a), entries(b));
    charge(state, a.len() + b_entries.len())?;
    if a.len() != b_entries.len() {
        return Ok(Some(a.len().cmp(&b_entries.len())));
    }
    for (key, value) in a {
        let other = item(b, &key);
        if other.is_undefined() {
            return Ok(None);
        }
        let order = compare(state, &value, &other, want)?;
        if order != Some(Ordering::Equal) {
            return Ok(order);
        }
    }
    Ok(Some(Ordering::Equal))
}

fn equal(state: &State, a: &Value, b: &Value) -> Result<bool, Error> {
    Ok(compare(state, a, b, Want::Equality)? == Some(Ordering::Equal))
}

fn twig_compare(state: &State, args: &Args) -> Result<Value, Error> {
    let (a, b) = (args.get(0), args.get(2));
    let op = args.get(1).as_str().unwrap_or_default();
    if op == "==" || op == "!=" {
        return Ok((equal(state, a, b)? == (op == "==")).into());
    }
    let order = compare(state, a, b, Want::Order)?;
    let holds = |test: fn(Ordering) -> bool| order.is_some_and(test);
    Ok(match op {
        "<" => holds(Ordering::is_lt),
        "<=" => holds(Ordering::is_le),
        ">" => holds(Ordering::is_gt),
        ">=" => holds(Ordering::is_ge),
        _ => return Err(fail(format!("unknown comparison \"{op}\""))),
    }
    .into())
}

/// Safe text as plain text. Other values as they are.
fn plain(value: &Value) -> Value {
    match php(value) {
        Php::Safe(text) => text.into(),
        _ => value.clone(),
    }
}

fn twig_in(state: &State, args: &Args) -> Result<Value, Error> {
    let (wanted, place) = (plain(args.get(0)), plain(args.get(1)));
    if is_array(&place) {
        for value in values(&place) {
            if equal(state, &wanted, &value)? {
                return Ok(true.into());
            }
        }
        return Ok(false.into());
    }
    let found = match (php(&wanted), php(&place)) {
        (Php::Text(_) | Php::Int(_) | Php::Float(_), Php::Text(place)) => {
            charge(state, place.len() / 64)?;
            place.contains(&*text(&wanted)?)
        }
        _ => false,
    };
    Ok(found.into())
}

fn best(state: &State, args: &Args, better: Ordering) -> Result<Value, Error> {
    let items = match args.all() {
        [one] if is_array(one) => values(one),
        [_] => return Err(fail("`max` and `min` need a list, or several values")),
        several => several.to_vec(),
    };
    let mut items = items.into_iter();
    let mut best = items
        .next()
        .ok_or_else(|| fail("`max` and `min` need at least one value"))?;
    for item in items {
        if compare(state, &item, &best, Want::Order)? == Some(better) {
            best = item;
        }
    }
    Ok(best)
}

fn twig_max(state: &State, args: &Args) -> Result<Value, Error> {
    best(state, args, Ordering::Greater)
}

fn twig_min(state: &State, args: &Args) -> Result<Value, Error> {
    best(state, args, Ordering::Less)
}

pub(super) fn is_empty(value: &Value) -> bool {
    match php(value) {
        Php::Null | Php::Bool(false) => true,
        Php::Text(s) | Php::Safe(s) => s.is_empty(),
        Php::Array => is_empty_array(value),
        _ => false,
    }
}

/// PHP's `===`.
fn identical(state: &State, a: &Value, b: &Value) -> Result<bool, Error> {
    charge(state, 1)?;
    Ok(match (php(a), php(b)) {
        (Php::Null, Php::Null) => true,
        (Php::Bool(a), Php::Bool(b)) => a == b,
        (Php::Int(a), Php::Int(b)) => a == b,
        (Php::Float(a), Php::Float(b)) => a == b,
        (Php::Text(a), Php::Text(b)) => a == b,
        // Two objects. If the texts differ, so do the objects.
        (Php::Safe(a), Php::Safe(b)) if a != b => false,
        (Php::Safe(_), Php::Safe(_)) => {
            return Err(fail(
                "`same as` can't tell whether two captured texts are the same object; compare \
                 them with `==`",
            ));
        }
        (Php::Array, Php::Array) => {
            if pico_api::is_opaque(a) || pico_api::is_opaque(b) {
                return Ok(pico_api::is_same(a, b));
            }
            if a.len() != b.len() {
                return Ok(false);
            }
            let (a, b) = (entries(a), entries(b));
            charge(state, a.len())?;
            if a.len() != b.len() {
                return Ok(false);
            }
            for ((key_a, a), (key_b, b)) in a.iter().zip(&b) {
                if key_a != key_b || !identical(state, a, b)? {
                    return Ok(false);
                }
            }
            true
        }
        (Php::Other, _) | (_, Php::Other) => return Err(fail("a macro can't be compared")),
        _ => false,
    })
}

type Entry<T> = (T, (Value, Value));

/// Sorts by the first part of each item. Items which are equal keep their
/// order.
///
/// PHP's comparisons can go in a circle, and Rust's own sort may panic then.
/// This one always ends. It is PHP's order whenever there is only one.
fn merge_sort<T>(
    items: Vec<Entry<T>>,
    is_after: &mut dyn FnMut(&T, &T) -> Result<bool, Error>,
) -> Result<Vec<Entry<T>>, Error> {
    if items.len() < 2 {
        return Ok(items);
    }
    let mut left = items;
    let right = left.split_off(left.len() / 2);
    let mut sorted = Vec::with_capacity(left.len() + right.len());
    let mut left = merge_sort(left, is_after)?.into_iter().peekable();
    let mut right = merge_sort(right, is_after)?.into_iter().peekable();
    while let (Some(a), Some(b)) = (left.peek(), right.peek()) {
        let next = if is_after(&a.0, &b.0)? {
            right.next()
        } else {
            left.next()
        };
        sorted.extend(next);
    }
    sorted.extend(left);
    sorted.extend(right);
    Ok(sorted)
}

fn sort(state: &State, args: &Args) -> Result<Value, Error> {
    let items = args.array(0, "sort")?;
    let items = items
        .into_iter()
        .map(|(key, value)| (plain(&value), (key, value)))
        .collect();
    let sorted = merge_sort(items, &mut |a, b| {
        Ok(compare(state, a, b, Want::Order)? == Some(Ordering::Greater))
    })?;
    Ok(array(sorted.into_iter().map(|(_, item)| item).collect()))
}

fn sort_by(state: &State, args: &Args) -> Result<Value, Error> {
    let items = args.array(0, "sort_by")?;
    let fallback = match args.given(2) {
        Some(fallback) => match php(fallback) {
            Php::Text(name) => name.to_owned(),
            _ => String::new(),
        },
        None => "bottom".into(),
    };
    if !["top", "bottom", "keep", "remove"].contains(&fallback.as_str()) {
        return Err(fail(
            "the `sort_by` filter only knows the fallbacks \"top\", \"bottom\", \"keep\" and \
             \"remove\"",
        ));
    }
    let mut keyed = Vec::with_capacity(items.len());
    for (at, (key, value)) in items.into_iter().enumerate() {
        let by = key_of(state, &value, args.get(1))?.map(|by| plain(&by));
        keyed.push(((at, by), (key, value)));
    }
    // PHP only removes items while it compares them, so never the only one.
    if fallback == "remove" && keyed.len() > 1 {
        keyed.retain(|((_, by), _)| by.is_some());
    }
    let sorted = merge_sort(keyed, &mut |(at_a, a), (at_b, b)| {
        let order = match (a, b) {
            (Some(a), Some(b)) => match compare(state, a, b, Want::Order)? {
                Some(Ordering::Equal) => None,
                // PHP takes what it can't compare as less.
                order => Some(order == Some(Ordering::Greater)),
            },
            (None, None) => None,
            (a, _) => match fallback.as_str() {
                "top" => Some(a.is_some()),
                "bottom" => Some(a.is_none()),
                _ => None,
            },
        };
        Ok(order.unwrap_or(at_a > at_b))
    })?;
    Ok(array(sorted.into_iter().map(|(_, item)| item).collect()))
}

/// Pico's `getKeyOfVar`: goes down by one key or a list of them. `None` if
/// something on the way is missing or null, or there is no key.
pub(super) fn key_of(state: &State, value: &Value, path: &Value) -> Result<Option<Value>, Error> {
    if !truth(path) {
        return Ok(None);
    }
    let path = if is_array(path) {
        values(path)
    } else {
        vec![path.clone()]
    };
    charge(state, path.len())?;
    let mut value = value.clone();
    for name in path {
        if !is_array(&value) {
            return Ok(None);
        }
        value = item(&value, &key(&name)?);
        if matches!(php(&value), Php::Null) {
            return Ok(None);
        }
    }
    Ok(Some(value))
}

/// PHP's `range`.
pub(super) fn twig_range(state: &State, args: &Args) -> Result<Value, Error> {
    let (low, high) = (args.get(0), args.get(1));
    let step = match args.given(2) {
        Some(step) => super::value::number(step)?,
        None => Num::Int(1),
    };
    let zero = || fail("the step of `range` can't be 0");
    let too_far = || fail("the step of `range` is larger than the range");

    if let (Php::Text(a), Php::Text(b)) = (php(low), php(high))
        && let (Some(&first), Some(&last)) = (a.as_bytes().first(), b.as_bytes().first())
        && (numeric(a).is_none() || numeric(b).is_none())
    {
        if numeric(a).is_some() || numeric(b).is_some() {
            return Err(fail("`range` can't go from a number to a letter"));
        }
        if !first.is_ascii() || !last.is_ascii() {
            return Err(fail("`range` only knows the letters a to z"));
        }
        let step = whole(args.given(2).unwrap_or(&Value::from(1)))?.unsigned_abs();
        let codes = whole_range(first.into(), last.into(), step, zero, too_far)?;
        let letters = codes.into_iter().filter_map(|code| u8::try_from(code).ok());
        return Ok(list(
            letters
                .map(|code| char::from(code).to_string().into())
                .collect(),
        ));
    }

    let (a, b) = (super::value::number(low)?, super::value::number(high)?);
    if let (Num::Int(a), Num::Int(b), Num::Int(step)) = (a, b, step) {
        let numbers = whole_range(a, b, step.unsigned_abs(), zero, too_far)?;
        charge(state, numbers.len())?;
        return Ok(list(numbers.into_iter().map(Value::from).collect()));
    }
    let (a, b, step) = (a.float(), b.float(), step.float().abs());
    if a == b {
        return Ok(list(vec![a.into()]));
    }
    if step == 0.0 {
        return Err(zero());
    }
    let steps = (b - a).abs() / step;
    if !steps.is_finite() {
        return Err(fail("`range` needs ordinary numbers"));
    }
    if steps < 1.0 {
        return Err(too_far());
    }
    check_count(steps as usize)?;
    // Versions of PHP differ on whether to go past the end.
    let count = (steps + 1e-9).floor();
    if steps - count >= 0.5 {
        return Err(fail("the steps of `range` don't end near its last number"));
    }
    charge(state, count as usize)?;
    let step = if a < b { step } else { -step };
    let numbers = (0..=count as u32).map(|at| Value::from(a + f64::from(at) * step));
    Ok(list(numbers.collect()))
}

fn whole_range(
    a: i64,
    b: i64,
    step: u64,
    zero: impl Fn() -> Error,
    too_far: impl Fn() -> Error,
) -> Result<Vec<i64>, Error> {
    let distance = a.abs_diff(b);
    if distance == 0 {
        return Ok(vec![a]);
    }
    if step == 0 {
        return Err(zero());
    }
    if step > distance {
        return Err(too_far());
    }
    let count = distance / step;
    check_count(usize::try_from(count).unwrap_or(usize::MAX))?;
    Ok((0..=count)
        .map(|at| {
            if a < b {
                a.wrapping_add_unsigned(at * step)
            } else {
                a.wrapping_sub_unsigned(at * step)
            }
        })
        .collect())
}
