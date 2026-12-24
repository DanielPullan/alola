//! Lists and maps, and the filters which take either these or text.

use minijinja::value::Value;
use minijinja::{Error, State};

use super::compare::{is_empty, key_of, twig_range};
use super::value::{
    Builder, Php, array, check_count, entries, fail, is_array, item, key, list, note_keys,
    null_if_missing, number, php, printed, renumbered, text, truth, values, whole,
};
use super::{Args, Helper, arrows, filter, function};
use crate::php::Num;

pub(super) const HELPERS: &[Helper] = &[
    function("twig_values", &[""], |_, args| {
        Ok(list(values(args.get(0))))
    }),
    function("twig_items", &[""], |_, args| {
        let pairs = entries(args.get(0)).into_iter();
        Ok(list(pairs.map(|(k, v)| list(vec![k, v])).collect()))
    }),
    // The last argument is whether methods count, as with a dot.
    function("twig_get", &["", "", ""], |_, args| {
        // Looked up even if there is nothing to look in, as in PHP.
        let (from, key) = (args.get(0), key(args.get(1))?);
        match php(from) {
            Php::Date(date) if truth(args.get(2)) => date.get(&key.to_string()),
            // All that it has are methods.
            Php::Date(_) => Ok(Value::UNDEFINED),
            _ => Ok(item(from, &key)),
        }
    }),
    function("twig_key", &[""], |_, args| key(args.get(0))),
    function("twig_value", &[""], |_, args| Ok(args.get(0).clone())),
    function("twig_cycle", &["", ""], twig_cycle),
    function("twig_range", &["low", "high", "step"], twig_range),
    filter("batch", &["size", "fill", "preserveKeys"], batch),
    filter("default", &["default"], |_, args| {
        Ok(match (is_empty(args.get(0)), args.given(1)) {
            (false, _) => args.get(0).clone(),
            (true, Some(other)) => other.clone(),
            (true, None) => "".into(),
        })
    }),
    filter("first", &[], |_, args| one(args.get(0), 0)),
    filter("last", &[], |_, args| one(args.get(0), -1)),
    filter("join", &["glue", "and"], join),
    filter("keys", &[], |_, args| {
        let keys = entries(args.get(0)).into_iter().map(|(key, _)| key);
        Ok(list(keys.collect()))
    }),
    filter("length", &[], length),
    filter("map", &["mapKeyPath"], |state, args| {
        if let Some(mapped) = arrows::map(state, args)? {
            return Ok(mapped);
        }
        let mut items = args.array(0, "map")?;
        for (_, value) in &mut items {
            if let Some(found) = key_of(state, value, args.get(1))? {
                *value = found;
            }
        }
        Ok(array(items))
    }),
    filter("merge", &["arr2"], merge),
    filter("reverse", &["preserveKeys"], reverse),
    filter("slice", &["start", "length", "preserveKeys"], slice),
];

fn twig_cycle(_: &State, args: &Args) -> Result<Value, Error> {
    let items = args.get(0);
    if !is_array(items) {
        return Ok(items.clone());
    }
    let count = match items.len() {
        Some(count) => count,
        None => entries(items).len(),
    };
    let at = whole(args.get(1))?
        .checked_rem(count as i64)
        .ok_or_else(|| fail("`cycle` needs at least one value"))?;
    Ok(null_if_missing(item(items, &at.into())))
}

fn batch(_: &State, args: &Args) -> Result<Value, Error> {
    let items = args.array(0, "batch")?;
    let size = match number(args.get(1))? {
        Num::Int(size) => size as f64,
        Num::Float(size) => size.ceil(),
    };
    if size.is_nan() || size < 1.0 {
        return Err(fail("the size of a `batch` must be at least 1"));
    }
    // Larger numbers become the largest there is.
    let size = size as usize;
    let keep = args.given(3).is_none_or(truth);
    let mut parts: Vec<Vec<(Value, Value)>> = Vec::new();
    for (at, (key, value)) in items.into_iter().enumerate() {
        if at % size == 0 {
            parts.push(Vec::new());
        }
        if let Some(part) = parts.last_mut() {
            let key = if keep { key } else { part.len().into() };
            part.push((key, value));
        }
    }
    if let (Some(fill), Some(last)) = (args.not_null(2), parts.last_mut()) {
        let missing = size - last.len();
        check_count(missing)?;
        // PHP goes on from the highest number.
        let highest = last.iter().filter(|(key, _)| key.is_integer());
        let highest = highest.filter_map(|(key, _)| i64::try_from(key.clone()).ok());
        let next = highest.max().map_or(0, |n| n.saturating_add(1));
        let fills = (0..missing as i64).map(|at| (next.saturating_add(at).into(), fill.clone()));
        last.extend(fills);
    }
    Ok(list(parts.into_iter().map(array).collect()))
}

/// The first item or letter from `start`.
fn one(value: &Value, start: i64) -> Result<Value, Error> {
    if !is_array(value) {
        return Ok(cut_text(&text(value)?, start, Some(1)).into());
    }
    let mut items = entries(value);
    let item = match start {
        0 => items.into_iter().next(),
        _ => items.pop(),
    };
    Ok(item.map_or(Value::from(false), |(_, value)| value))
}

fn join(state: &State, args: &Args) -> Result<Value, Error> {
    let items = match php(args.get(0)) {
        Php::Array => values(args.get(0)),
        Php::Null => Vec::new(),
        Php::Safe(_) => {
            return Err(fail(
                "captured text can't be joined, as it is an object to Twig; write `(a ~ '')` to \
                 make it plain text",
            ));
        }
        _ => vec![args.get(0).clone()],
    };
    let glue = text(args.get(1))?;
    // Twig compares the two with `===`.
    let and = match args.not_null(2) {
        Some(and) if matches!(php(and), Php::Text(and) if and == glue) => None,
        and => and,
    };
    if let (Some(_), [only]) = (and, items.as_slice()) {
        return Ok(only.clone());
    }
    let mut out = Builder::default();
    for (at, value) in items.iter().enumerate() {
        if at > 0 {
            match and {
                Some(and) if at == items.len() - 1 => out.push(&text(and)?)?,
                _ => out.push(&glue)?,
            }
        }
        out.push(&printed(state, value)?)?;
    }
    Ok(out.0.into())
}

fn length(_: &State, args: &Args) -> Result<Value, Error> {
    let value = args.get(0);
    let length = match (is_array(value), value.len()) {
        (true, Some(count)) => count,
        (true, None) => entries(value).len(),
        _ => text(value)?.chars().count(),
    };
    Ok(length.into())
}

fn merge(_: &State, args: &Args) -> Result<Value, Error> {
    let mut merged = args.array(0, "merge")?;
    let added = args.array(1, "merge")?;
    note_keys(&merged);
    note_keys(&added);
    let mut places: std::collections::HashMap<Value, usize> = merged
        .iter()
        .enumerate()
        .filter(|(_, (key, _))| !key.is_integer())
        .map(|(at, (key, _))| (key.clone(), at))
        .collect();
    for (key, value) in added {
        match places.get(&key) {
            Some(&at) => merged[at].1 = value,
            None => {
                if !key.is_integer() {
                    places.insert(key.clone(), merged.len());
                }
                merged.push((key, value));
            }
        }
    }
    Ok(renumbered(merged))
}

fn reverse(_: &State, args: &Args) -> Result<Value, Error> {
    let value = args.get(0);
    if !is_array(value) {
        return Ok(text(value)?.chars().rev().collect::<String>().into());
    }
    let items = entries(value).into_iter().rev().collect();
    Ok(if truth(args.get(1)) {
        array(items)
    } else {
        renumbered(items)
    })
}

fn slice(_: &State, args: &Args) -> Result<Value, Error> {
    let value = args.get(0);
    let start = whole(args.get(1))?;
    let length = args.not_null(2).map(whole).transpose()?;
    if !is_array(value) {
        return Ok(cut_text(&text(value)?, start, length).into());
    }
    let items = entries(value);
    let (from, to) = bounds(items.len(), start, length);
    let items = items.into_iter().take(to).skip(from).collect();
    Ok(if truth(args.get(3)) {
        array(items)
    } else {
        renumbered(items)
    })
}

/// Where a part starts and ends. Negative numbers count from the end.
fn bounds(count: usize, start: i64, length: Option<i64>) -> (usize, usize) {
    let place = |from: usize, by: i64| match by {
        by if by < 0 => count.saturating_sub(by.unsigned_abs() as usize),
        by => from.saturating_add(by as usize).min(count),
    };
    let from = place(0, start);
    let to = length.map_or(count, |length| place(from, length));
    (from, to.max(from))
}

/// PHP's `mb_substr`.
fn cut_text(text: &str, start: i64, length: Option<i64>) -> String {
    let (from, to) = bounds(text.chars().count(), start, length);
    text.chars().take(to).skip(from).collect()
}
