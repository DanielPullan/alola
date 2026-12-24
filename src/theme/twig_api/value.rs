//! Template values as PHP sees them.

use std::borrow::Cow;
use std::cell::Cell;
use std::sync::Arc;
use std::time::{Duration, Instant};

use minijinja::value::{Enumerator, Object, ObjectRepr, Value, ValueKind};
use minijinja::{Error, ErrorKind, State};

use super::dates::Date;
use crate::php::{self, Num};
use crate::theme::pico_api;

/// The longest text a helper may give, in bytes.
pub(crate) const TEXT_LIMIT: usize = 16 * 1024 * 1024;

/// The most items a helper may make out of nothing.
pub(crate) const ITEM_LIMIT: usize = 100_000;

/// How deep lists and maps may be nested. Front matter can be 128 deep.
const DEPTH_LIMIT: usize = 256;

pub(crate) fn fail(msg: impl Into<Cow<'static, str>>) -> Error {
    Error::new(ErrorKind::InvalidOperation, msg)
}

pub(crate) fn not_a_number() -> Error {
    fail("captured text is not a number to Twig; write `(a ~ '')` to make it plain text")
}

/// The most bytes that may be noted before they are charged for. It is about
/// what a page can pay for.
const NOTED_LIMIT: usize = 320 * 1024 * 1024;

/// What writing a number with a fraction as text counts for, in bytes.
pub(crate) const FLOAT_BYTES: usize = 256;

/// What going to one item counts for, in bytes.
const ITEM_BYTES: usize = 64;

thread_local! {
    /// When the page of this thread has to be done. Each render has its own
    /// thread. `None` if this thread doesn't render.
    static DEADLINE: Cell<Option<Instant>> = const { Cell::new(None) };
    /// The bytes which were read, copied or hashed since the last `charge`.
    static NOTED: Cell<usize> = const { Cell::new(0) };
}

/// Starts the time of a page.
pub(crate) fn start_clock(limit: Duration) {
    DEADLINE.set(Instant::now().checked_add(limit));
}

/// Forgets the page before, where one thread renders them all.
#[cfg(target_family = "wasm")]
pub(crate) fn stop_clock() {
    DEADLINE.set(None);
    NOTED.set(0);
}

/// Remembers that this many bytes are read, copied or hashed. The next `charge`
/// counts them.
///
/// What takes a value apart notes it here: `text`, `number`, `key`, `item`,
/// `entries`, `array` and `list`. So a helper which uses these can't forget it.
/// `Helper::call` counts the text among the arguments, and calls `charge` at
/// the end. A helper which reads the text in a list or map with `php` has to
/// note it itself.
pub(crate) fn note(bytes: usize) {
    if DEADLINE.get().is_some() {
        NOTED.set(NOTED.get().saturating_add(bytes));
    }
}

/// Notes the bytes of a text. Other values have none.
pub(crate) fn note_text(value: &Value) {
    if let Php::Text(text) | Php::Safe(text) = php(value) {
        note(text.len());
    }
}

/// Fails if far too much was noted, for loops which don't call `charge`.
fn check_noted() -> Result<(), Error> {
    if NOTED.get() > NOTED_LIMIT {
        return Err(ErrorKind::OutOfFuel.into());
    }
    Ok(())
}

/// Counts work which minijinja doesn't see towards the page's limit, and what
/// was noted. It also looks at the clock.
pub(crate) fn charge(state: &State, work: usize) -> Result<(), Error> {
    let noted = NOTED.get();
    NOTED.set(noted % 64);
    state.consume_fuel(work.saturating_add(noted / 64) as u64)?;
    if DEADLINE.get().is_some_and(|end| Instant::now() > end) {
        return Err(fail("this page took too long"));
    }
    Ok(())
}

pub(crate) fn check_length(length: usize) -> Result<(), Error> {
    if length > TEXT_LIMIT {
        let mib = TEXT_LIMIT / 1024 / 1024;
        return Err(fail(format!("the text is over the limit of {mib} MiB")));
    }
    Ok(())
}

pub(crate) fn check_count(count: usize) -> Result<(), Error> {
    if count > ITEM_LIMIT {
        return Err(fail(format!(
            "the list is over the limit of {ITEM_LIMIT} items"
        )));
    }
    Ok(())
}

/// What a value is to PHP.
pub(crate) enum Php<'a> {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(&'a str),
    /// PHP's `Markup` object: `content`, and captured text unless empty.
    Safe(&'a str),
    Array,
    /// PHP's `DateTime`, which `date()` gives.
    Date(&'a Date),
    /// A macro, which no PHP value stands for.
    Other,
}

impl From<Num> for Php<'_> {
    fn from(number: Num) -> Self {
        match number {
            Num::Int(whole) => Php::Int(whole),
            Num::Float(number) => Php::Float(number),
        }
    }
}

pub(crate) fn php(value: &Value) -> Php<'_> {
    match value.kind() {
        ValueKind::Undefined | ValueKind::None => Php::Null,
        ValueKind::Bool => Php::Bool(value.is_true()),
        ValueKind::Number => match i64::try_from(value.clone()) {
            Ok(whole) if value.is_integer() => Php::Int(whole),
            _ => Php::Float(f64::try_from(value.clone()).unwrap_or(f64::NAN)),
        },
        ValueKind::String => match value.as_str() {
            Some(text) if value.is_safe() && !text.is_empty() => Php::Safe(text),
            Some(text) => Php::Text(text),
            None => Php::Other,
        },
        ValueKind::Seq | ValueKind::Iterable => Php::Array,
        ValueKind::Map if is_macro(value) => Php::Other,
        ValueKind::Map => Php::Array,
        _ => {
            if let Some(content) = value.downcast_object_ref::<Content>() {
                return Php::Safe(&content.0);
            }
            value.downcast_object_ref().map_or(Php::Other, Php::Date)
        }
    }
}

/// Whether `value` prints as something which starts with `start`. It doesn't
/// print more than it needs, as a value can be very long.
fn prints_as(value: &Value, start: &str) -> bool {
    struct Start<'a>(&'a str);
    impl std::fmt::Write for Start<'_> {
        fn write_str(&mut self, text: &str) -> std::fmt::Result {
            let length = text.len().min(self.0.len());
            // An error ends the printing.
            if length == 0 && !text.is_empty() || !self.0.starts_with(&text[..length]) {
                return Err(std::fmt::Error);
            }
            self.0 = &self.0[length..];
            Ok(())
        }
    }
    let mut wanted = Start(start);
    let _ = std::fmt::write(&mut wanted, format_args!("{value}"));
    wanted.0.is_empty()
}

/// minijinja's macros look like maps with three keys, and have no public type.
fn is_macro(value: &Value) -> bool {
    value.downcast_object_ref::<Assoc>().is_none()
        && !pico_api::is_opaque(value)
        && value.len() == Some(3)
        && value.get_attr("arguments").is_ok_and(|v| !v.is_undefined())
        && value.get_attr("caller").is_ok_and(|v| !v.is_undefined())
        && prints_as(value, "<macro ")
}

pub(crate) fn is_array(value: &Value) -> bool {
    matches!(php(value), Php::Array)
}

/// PHP's truth. `Markup` is an object, so it is always true.
pub(crate) fn truth(value: &Value) -> bool {
    match php(value) {
        Php::Null => false,
        Php::Bool(b) => b,
        Php::Int(n) => n != 0,
        Php::Float(n) => n != 0.0,
        Php::Text(s) => !s.is_empty() && s != "0",
        Php::Safe(_) | Php::Date(_) | Php::Other => true,
        Php::Array => !is_empty_array(value),
    }
}

pub(crate) fn is_empty_array(value: &Value) -> bool {
    match value.len() {
        Some(len) => len == 0,
        None => entries(value).is_empty(),
    }
}

/// The text PHP makes of a value. Fails for arrays.
pub(crate) fn text(value: &Value) -> Result<Cow<'_, str>, Error> {
    note_text(value);
    check_noted()?;
    Ok(match php(value) {
        Php::Null | Php::Bool(false) => "".into(),
        Php::Bool(true) => "1".into(),
        Php::Int(n) => n.to_string().into(),
        Php::Float(n) => {
            note(FLOAT_BYTES);
            php::float_text(n).into()
        }
        Php::Text(s) | Php::Safe(s) => s.into(),
        Php::Array => return Err(fail("a list or map can't be used as text")),
        Php::Date(_) => {
            return Err(fail(
                "what `date()` gives can't be used as text; write it with the `date` filter",
            ));
        }
        Php::Other => return Err(fail("a macro can't be used as text; call it with `()`")),
    })
}

/// The text of a value which is printed or joined to another. PHP makes the
/// word `Array` of a list or map there, and so does this, with a warning.
pub(crate) fn printed<'a>(state: &State, value: &'a Value) -> Result<Cow<'a, str>, Error> {
    if !matches!(php(value), Php::Array) {
        return text(value);
    }
    if let Ok(request) = pico_api::request() {
        request.warn_of_array(state.name(), value);
    }
    Ok("Array".into())
}

/// The number a value is in a sum.
pub(crate) fn number(value: &Value) -> Result<Num, Error> {
    note_text(value);
    check_noted()?;
    Ok(match php(value) {
        Php::Null => Num::Int(0),
        Php::Bool(b) => Num::Int(b.into()),
        Php::Int(n) => Num::Int(n),
        Php::Float(n) => Num::Float(n),
        Php::Text(s) => php::numeric(s).ok_or_else(|| {
            let start: String = s.chars().take(40).collect();
            fail(format!("\"{start}\" is not a number"))
        })?,
        Php::Safe(_) => return Err(not_a_number()),
        Php::Date(_) => {
            return Err(fail(
                "what `date()` gives is not a number; use its `timestamp`",
            ));
        }
        Php::Array | Php::Other => return Err(fail("a list, map or macro is not a number")),
    })
}

/// A number with its fraction cut off.
pub(crate) fn whole(value: &Value) -> Result<i64, Error> {
    match number(value)? {
        Num::Int(n) => Ok(n),
        // Beyond this PHP's answers have nothing to do with the number.
        Num::Float(n) if n.abs() < 9.2e18 => Ok(n as i64),
        Num::Float(_) => Err(fail("the number is too large")),
    }
}

/// The key PHP uses for `value` in an array: a whole number or text.
pub(crate) fn key(value: &Value) -> Result<Value, Error> {
    note_text(value);
    check_noted()?;
    Ok(match php(value) {
        Php::Null => "".into(),
        Php::Bool(b) => i64::from(b).into(),
        Php::Int(n) => n.into(),
        Php::Float(_) => whole(value)?.into(),
        Php::Text(s) => text_key(s),
        Php::Safe(_) => {
            return Err(fail(
                "captured text can't be a key; write `(a ~ '')` to make it plain text",
            ));
        }
        Php::Array | Php::Date(_) | Php::Other => {
            return Err(fail("a list, map, date or macro can't be a key"));
        }
    })
}

/// Text such as `12`, but not `012` or `-0`, is a whole number as a key.
pub(crate) fn text_key(text: &str) -> Value {
    match text.parse::<i64>() {
        Ok(whole) if whole.to_string() == text => whole.into(),
        _ => text.into(),
    }
}

/// `value[key]`, undefined if there is none. `key` must come from [`key`].
pub(crate) fn item(value: &Value, key: &Value) -> Value {
    if !is_array(value) {
        return Value::UNDEFINED;
    }
    // It is copied and hashed.
    note(2 * text_length(key));
    if value.kind() != ValueKind::Map {
        return match i64::try_from(key.clone()) {
            Ok(at) if key.is_integer() && at >= 0 => value.get_item(key).unwrap_or_default(),
            _ => Value::UNDEFINED,
        };
    }
    value.get_item(key).unwrap_or_default()
}

fn text_length(value: &Value) -> usize {
    value.as_str().map_or(0, str::len)
}

/// Notes the bytes of keys which are hashed.
pub(crate) fn note_keys(items: &[(Value, Value)]) {
    note(items.iter().map(|(key, _)| text_length(key)).sum());
}

/// The keys and values of an array, in order. Empty for all else.
pub(crate) fn entries(value: &Value) -> Vec<(Value, Value)> {
    let entries = read_entries(value);
    note(entries.len() * ITEM_BYTES);
    entries
}

fn read_entries(value: &Value) -> Vec<(Value, Value)> {
    if !is_array(value) {
        return Vec::new();
    }
    if let Some(entries) = pico_api::entries(value) {
        return entries;
    }
    if let Some(map) = value.downcast_object_ref::<Assoc>() {
        return map.items.clone();
    }
    let iter = value.try_iter().into_iter().flatten();
    if value.kind() == ValueKind::Map {
        iter.map(|key| {
            note(text_length(&key));
            let item = value.get_item(&key).unwrap_or_default();
            (key, null_if_missing(item))
        })
        .collect()
    } else {
        iter.enumerate()
            .map(|(at, item)| (Value::from(at as i64), null_if_missing(item)))
            .collect()
    }
}

pub(crate) fn values(value: &Value) -> Vec<Value> {
    entries(value).into_iter().map(|(_, value)| value).collect()
}

pub(crate) fn null_if_missing(value: Value) -> Value {
    if value.is_undefined() {
        Value::from(())
    } else {
        value
    }
}

/// An array with these keys and values. Each key must be there only once.
pub(crate) fn array(items: Vec<(Value, Value)>) -> Value {
    let is_list = items
        .iter()
        .enumerate()
        .all(|(at, (key, _))| key.is_integer() && *key == Value::from(at));
    if is_list {
        list(items.into_iter().map(|(_, value)| value).collect())
    } else {
        note(items.len() * ITEM_BYTES);
        note_keys(&items);
        Value::from_object(Assoc::new(items))
    }
}

pub(crate) fn list(items: Vec<Value>) -> Value {
    note(items.len() * ITEM_BYTES);
    Value::from(items)
}

/// As `array_slice` and others do it: whole numbers are counted again, and
/// text keys are kept.
pub(crate) fn renumbered(items: Vec<(Value, Value)>) -> Value {
    let mut next = 0;
    let items = items.into_iter().map(|(key, value)| {
        if !key.is_integer() {
            return (key, value);
        }
        next += 1;
        (Value::from(next - 1), value)
    });
    array(items.collect())
}

/// Fails if lists and maps are nested too deep. Dropping them, or going
/// through them, would then need more stack than there is.
pub(crate) fn check_depth(state: &State, value: &Value) -> Result<(), Error> {
    fn check(state: &State, value: &Value, depth: usize) -> Result<(), Error> {
        if value.as_object().is_none() || pico_api::is_pico(value) || !is_array(value) {
            return Ok(());
        }
        if depth == DEPTH_LIMIT {
            return Err(fail(format!(
                "lists and maps are nested more than {DEPTH_LIMIT} deep"
            )));
        }
        if let Some(map) = value.downcast_object_ref::<Assoc>() {
            if map.is_flat {
                return Ok(());
            }
            charge(state, map.items.len())?;
            return map
                .items
                .iter()
                .try_for_each(|(_, item)| check(state, item, depth + 1));
        }
        charge(state, value.len().unwrap_or_default())?;
        if let Some(list) = value.downcast_object_ref::<Vec<Value>>() {
            return list
                .iter()
                .try_for_each(|item| check(state, item, depth + 1));
        }
        entries(value)
            .iter()
            .try_for_each(|(_, item)| check(state, item, depth + 1))
    }
    check(state, value, 0)
}

/// A PHP array which isn't a list.
#[derive(Debug)]
pub(crate) struct Assoc {
    items: Vec<(Value, Value)>,
    /// Where each key is in `items`.
    index: std::collections::HashMap<Value, usize>,
    /// Whether no value is a list, a map or another object.
    is_flat: bool,
}

impl Assoc {
    fn new(items: Vec<(Value, Value)>) -> Assoc {
        let index = items
            .iter()
            .enumerate()
            .map(|(at, (key, _))| (key.clone(), at))
            .collect();
        let is_flat = items.iter().all(|(_, value)| value.as_object().is_none());
        Assoc {
            items,
            index,
            is_flat,
        }
    }
}

impl Object for Assoc {
    fn get_value(self: &Arc<Self>, key: &Value) -> Option<Value> {
        let at = match key.as_str() {
            Some(text) => self.index.get(&text_key(text)),
            None => self.index.get(key),
        }?;
        Some(self.items[*at].1.clone())
    }

    fn enumerate(self: &Arc<Self>) -> Enumerator {
        Enumerator::Values(self.items.iter().map(|(key, _)| key.clone()).collect())
    }

    fn enumerator_len(self: &Arc<Self>) -> Option<usize> {
        Some(self.items.len())
    }
}

/// Safe text which is an object, so that it is true even if it is empty.
#[derive(Debug)]
pub(crate) struct Content(pub(crate) Arc<str>);

impl Object for Content {
    fn repr(self: &Arc<Self>) -> ObjectRepr {
        ObjectRepr::Plain
    }

    fn is_true(self: &Arc<Self>) -> bool {
        true
    }

    fn render(self: &Arc<Self>, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str(&self.0)
    }
}

/// Settings and front matter as template values.
pub(crate) fn from_json(json: &serde_json::Value) -> Value {
    use serde_json::Value as Json;
    match json {
        Json::Null => Value::from(()),
        Json::Bool(b) => Value::from(*b),
        Json::Number(n) => match n.as_i64() {
            Some(whole) => Value::from(whole),
            None => Value::from(n.as_f64().unwrap_or_default()),
        },
        Json::String(s) => Value::from(s.as_str()),
        Json::Array(items) => list(items.iter().map(from_json).collect()),
        Json::Object(map) => array(
            map.iter()
                .map(|(key, value)| (text_key(key), from_json(value)))
                .collect(),
        ),
    }
}

/// Text built piece by piece, up to the limit.
#[derive(Default)]
pub(crate) struct Builder(pub(crate) String);

impl Builder {
    pub(crate) fn push(&mut self, text: &str) -> Result<(), Error> {
        check_length(self.0.len() + text.len())?;
        self.0.push_str(text);
        Ok(())
    }
}

/// `htmlspecialchars` with both kinds of quotes.
pub(crate) fn escape(text: &str) -> Result<String, Error> {
    let mut out = Builder(String::with_capacity(text.len().min(TEXT_LIMIT)));
    let mut done = 0;
    for (at, byte) in text.bytes().enumerate() {
        let entity = match byte {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' => "&quot;",
            b'\'' => "&#039;",
            _ => continue,
        };
        out.push(&text[done..at])?;
        out.push(entity)?;
        done = at + 1;
    }
    out.push(&text[done..])?;
    Ok(out.0)
}
