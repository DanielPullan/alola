//! Comparing and sorting as PHP 8 does it.

use std::cmp::Ordering;

use minijinja::value::Value;
use minijinja::{Error, State};

use super::value::{
    FLOAT_BYTES, Php, array, charge, check_count, entries, fail, is_array, is_empty_array, item,
    key, list, not_a_number, note, note_keys, note_text, php, text, truth, values, whole,
};
use super::{Args, Helper, filter, function, test};
use crate::php::{Num, float_text, numeric};
use crate::theme::pico_api;

pub(super) const HELPERS: &[Helper] = &[
    function("range", &["", ""], loop_range),
    function("twig_compare", &["", "", ""], twig_compare),
    function("twig_in", &["", ""], twig_in),
    function("twig_max", &[], twig_max),
    function("twig_min", &[], twig_min),
    function("twig_true", &[""], |_, args| Ok(truth(args.get(0)).into())),
    filter("sort", &[], sort),
    filter("sort_by", &["sortKeyPath", "fallback"], sort_by),
    test("none", &[], |_, args| {
        Ok(matches!(php(args.get(0)), Php::Null).into())
    }),
    test("empty", &[], |_, args| Ok(is_empty(args.get(0)).into())),
    test("iterable", &[], |_, args| Ok(is_array(args.get(0)).into())),
    test("same_as", &[""], |state, args| {
        identical(state, args.get(0), args.get(1)).map(Value::from)
    }),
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
///
/// Its answers can go in a circle. `compare` in `php.rs`, which puts pages in
/// order, never does, and so differs from PHP. A site has to load whatever its
/// pages say, but what a theme compares must come out as in PHP or be an error.
pub(super) fn compare(
    state: &State,
    a: &Value,
    b: &Value,
    want: Want,
) -> Result<Option<Ordering>, Error> {
    use Php::{Array, Bool, Date, Float, Int, Null, Other, Safe, Text};
    // Whether a text is a number needs all of it.
    note_text(a);
    note_text(b);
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
        (Date(a), Date(b)) => Some(a.moment().cmp(&b.moment())),
        // Any object is more than any text to PHP, whatever the text says.
        (Date(_), _) | (_, Date(_)) => {
            return Err(fail(
                "what `date()` gives can only be compared with another `date()`; put `date()` \
                 around the other value too",
            ));
        }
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
        (Text(a) | Safe(a), Text(b) | Safe(b)) => match (numeric(a), numeric(b)) {
            (Some(x), Some(y)) if !both_too_large(x, y) => number(x, y),
            _ => Some(a.as_bytes().cmp(b.as_bytes())),
        },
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
        Num::Float(number) => {
            note(FLOAT_BYTES);
            float_text(number)
        }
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
    note_text(a);
    note_text(b);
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
            note_keys(&a);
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
        (Php::Date(_), Php::Date(_)) => {
            return Err(fail(
                "`same as` can't tell whether two dates are the same object; compare them with `==`",
            ));
        }
        (Php::Other, _) | (_, Php::Other) => return Err(fail("a macro can't be compared")),
        _ => false,
    })
}

/// An item to sort. PHP keeps the order of items which are equal.
struct Entry {
    /// Its place before.
    at: usize,
    /// What it is sorted by, if it has that.
    by: Option<Value>,
    item: (Value, Value),
}

/// Whether `a` comes before or after `b`. `None` if PHP can't tell.
fn order(state: &State, a: &Entry, b: &Entry, fallback: &str) -> Result<Option<Ordering>, Error> {
    charge(state, 1)?;
    let by_value = match (&a.by, &b.by) {
        (Some(a), Some(b)) => match compare(state, a, b, Want::Order)? {
            Some(order) => order,
            None => return Ok(None),
        },
        (a, b) => match fallback {
            "top" => a.is_some().cmp(&b.is_some()),
            "bottom" => a.is_none().cmp(&b.is_none()),
            _ => Ordering::Equal,
        },
    };
    Ok(Some(by_value.then(a.at.cmp(&b.at))))
}

/// PHP's comparisons can go in a circle, and Rust's own sort may panic then.
/// This one always ends.
fn merge_sort(state: &State, items: Vec<Entry>, fallback: &str) -> Result<Vec<Entry>, Error> {
    if items.len() < 2 {
        return Ok(items);
    }
    let mut left = items;
    let right = left.split_off(left.len() / 2);
    let mut sorted = Vec::with_capacity(left.len() + right.len());
    let mut left = merge_sort(state, left, fallback)?.into_iter().peekable();
    let mut right = merge_sort(state, right, fallback)?.into_iter().peekable();
    while let (Some(a), Some(b)) = (left.peek(), right.peek()) {
        let next = if order(state, a, b, fallback)? == Some(Ordering::Greater) {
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

/// Values which PHP always puts in the same order among themselves.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Items without a value.
    Missing,
    /// Numbers, also as text, which are exact as floats.
    Number,
    /// Text which isn't a number.
    Word,
}

fn kind(entry: &Entry) -> Option<Kind> {
    let Some(by) = &entry.by else {
        return Some(Kind::Missing);
    };
    note_text(by);
    let number = match php(by) {
        Php::Int(n) => Num::Int(n),
        Php::Float(n) => Num::Float(n),
        Php::Text(text) => match numeric(text) {
            Some(number) => number,
            None => return Some(Kind::Word),
        },
        _ => return None,
    };
    (number.float().abs() < 9e15).then_some(Kind::Number)
}

/// Whether every item comes before all those after it. Then this is the only
/// order there is, and PHP gives it too, whatever way it sorts.
fn is_only_order(state: &State, sorted: &[Entry], fallback: &str) -> Result<bool, Error> {
    let is_before = |a: usize, b: usize| -> Result<bool, Error> {
        let order = order(state, &sorted[a], &sorted[b], fallback)?;
        Ok(order == Some(Ordering::Less))
    };
    let kinds: Option<Vec<Kind>> = sorted.iter().map(kind).collect();
    let Some(kinds) = kinds else {
        for b in 0..sorted.len() {
            for a in 0..b {
                if !is_before(a, b)? {
                    return Ok(false);
                }
            }
        }
        return Ok(true);
    };
    if kinds.iter().all(|kind| *kind == kinds[0]) {
        return Ok(true);
    }
    // Numbers and words are compared as text, and items without a value by
    // their place. So if an item and the nearest of each kind on both sides are
    // right, then so are all. This keeps the check quick for large sites.
    let count = sorted.len();
    for is_backwards in [false, true] {
        let mut nearest = [None; 3];
        for at in 0..count {
            let at = if is_backwards { count - 1 - at } else { at };
            for other in nearest.into_iter().flatten() {
                let (a, b) = if is_backwards {
                    (at, other)
                } else {
                    (other, at)
                };
                if !is_before(a, b)? {
                    return Ok(false);
                }
            }
            nearest[kinds[at] as usize] = Some(at);
        }
    }
    Ok(true)
}

fn sorted(state: &State, items: Vec<Entry>, fallback: &str) -> Result<Value, Error> {
    let sorted = merge_sort(state, items, fallback)?;
    if !is_only_order(state, &sorted, fallback)? {
        return Err(fail(
            if fallback == "keep" && sorted.iter().any(|entry| entry.by.is_none()) {
                "the items without a value can't keep their places, as there is no single order \
                 then; use the fallback \"bottom\", \"top\" or \"remove\""
            } else {
                "there is no single order for these values, as PHP compares numbers, text and \
                 other values in different ways; sort by values which are all numbers or all text"
            },
        ));
    }
    Ok(array(sorted.into_iter().map(|entry| entry.item).collect()))
}

fn sort(state: &State, args: &Args) -> Result<Value, Error> {
    let items = args.array(0, "sort")?.into_iter().enumerate();
    let items = items.map(|(at, item)| Entry {
        at,
        by: Some(plain(&item.1)),
        item,
    });
    sorted(state, items.collect(), "bottom")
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
    let mut entries = Vec::with_capacity(items.len());
    for (at, item) in items.into_iter().enumerate() {
        let by = key_of(state, &item.1, args.get(1))?.map(|by| plain(&by));
        entries.push(Entry { at, by, item });
    }
    // PHP only removes items while it compares them, so never the only one.
    if fallback == "remove" && entries.len() > 1 {
        entries.retain(|entry| entry.by.is_some());
    }
    sorted(state, entries, &fallback)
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
    charge(state, 1)?;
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

/// What `1..9` in a loop is translated to. The last number isn't in it. Unlike
/// minijinja's own, it gives a list, where looking up an item takes no time.
fn loop_range(_: &State, args: &Args) -> Result<Value, Error> {
    let (from, to) = (whole(args.get(0))?, whole(args.get(1))?);
    check_count(usize::try_from(from.abs_diff(to)).unwrap_or(usize::MAX))?;
    Ok(list((from..to).map(Value::from).collect()))
}

/// PHP's `range`.
pub(super) fn twig_range(_: &State, args: &Args) -> Result<Value, Error> {
    let (low, high) = (args.get(0), args.get(1));
    let step = match args.given(2) {
        Some(step) => super::value::number(step)?,
        None => Num::Int(1),
    };
    let zero = || fail("the step of `range` can't be 0");
    let first = match php(low) {
        Php::Text(low) if numeric(low).is_none() => {
            format!("'{}'", low.chars().take(1).collect::<String>())
        }
        _ => text(low)?.into_owned(),
    };
    let too_far = || {
        fail(format!(
            "the step of `range` is larger than the range; use a smaller step, or write \
             `[{first}]` for only the first value"
        ))
    };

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

#[cfg(test)]
mod tests {
    use super::*;

    /// The quick check of the order finds what comparing every pair finds.
    #[test]
    fn the_quick_check_is_right() {
        let env = minijinja::Environment::new();
        let state = env.empty_state();
        let pool: Vec<Option<Value>> = vec![
            None,
            Some(2.into()),
            Some(10.into()),
            Some((-3).into()),
            Some(2.5.into()),
            Some("2".into()),
            Some("10".into()),
            Some(" 9".into()),
            Some("1e1".into()),
            Some("1a".into()),
            Some("9z".into()),
            Some("".into()),
            Some("b".into()),
            Some("-".into()),
        ];
        let mut seed = 1_u64;
        let mut roll = |count: usize| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize % count
        };
        let (mut with, mut without) = (0, 0);
        for round in 0..20_000 {
            let fallback = ["keep", "top", "bottom"][round % 3];
            let count = 2 + roll(5);
            let entries = (0..count).map(|at| Entry {
                at,
                by: pool[roll(pool.len())].clone(),
                item: (at.into(), at.into()),
            });
            let sorted = merge_sort(&state, entries.collect(), fallback).unwrap();
            let is_right = (0..count).all(|b| {
                (0..b).all(|a| {
                    let order = order(&state, &sorted[a], &sorted[b], fallback).unwrap();
                    order == Some(Ordering::Less)
                })
            });
            assert!(sorted.iter().all(|entry| kind(entry).is_some()));
            let quick = is_only_order(&state, &sorted, fallback).unwrap();
            let by: Vec<_> = sorted.iter().map(|entry| (entry.at, &entry.by)).collect();
            assert_eq!(quick, is_right, "{fallback} {by:?}");
            if is_right { with += 1 } else { without += 1 }
        }
        assert!(with > 1000 && without > 1000, "{with} {without}");
    }
}
