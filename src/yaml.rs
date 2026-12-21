//! YAML as Pico reads it, for settings and front matter.
//!
//! Pico uses Symfony YAML 2.8, which keeps several unquoted values that are
//! errors in real YAML, and reads unquoted dates as Unix times.

use std::fmt;

use jiff::tz::TimeZone;
use saphyr_parser::{Event, Parser, ScalarStyle};
use serde::de::{
    self, DeserializeSeed, Deserializer, EnumAccess, MapAccess, SeqAccess, VariantAccess, Visitor,
};
use serde_yaml_ng::{Error, Value};

use crate::date;

/// The most values quoted in one text.
const FIX_LIMIT: usize = 100;
/// The most bytes parsed again while quoting, counting a byte for more the
/// more brackets there are, as the parser slows down with them.
const WORK_LIMIT: usize = 2 * 1024 * 1024;
/// The most a text may hold once its aliases are copied out: a byte for each
/// value, plus the bytes of each piece of text.
const SIZE_LIMIT: usize = 1024 * 1024;

/// Parses YAML. The second value is the text that was parsed, which differs
/// from `text` only in quotes added within lines.
///
/// A value is only quoted where the strict parser rejects it and Pico keeps it.
pub(crate) fn parse(text: &str) -> Result<(Value, String), Error> {
    let mut text = text.to_owned();
    let weight = 64 + text.bytes().filter(|b| matches!(b, b'[' | b'{')).count();
    let mut work = 0;
    let mut fixes = 0;
    while let Err(e) = check(&text) {
        // Each fix parses the lines above it, then the whole text again.
        work += 2 * text.len() * weight / 64;
        let quoted = e
            .location()
            .filter(|_| fixes < FIX_LIMIT && work <= WORK_LIMIT)
            .and_then(|at| quote_value(&text, at.line()));
        match quoted {
            Some(quoted) => text = quoted,
            None => return Err(e),
        }
        fixes += 1;
    }
    Ok((serde_yaml_ng::from_str(&text)?, text))
}

/// Looks for faults in `text`, following aliases but keeping nothing, and
/// stops once it holds too much. Only a text which passes is safe to load.
fn check(text: &str) -> Result<(), Error> {
    let mut room = SIZE_LIMIT;
    Measure(&mut room).deserialize(serde_yaml_ng::Deserializer::from_str(text))
}

/// Takes each value's size from the room left.
struct Measure<'a>(&'a mut usize);

impl Measure<'_> {
    fn take<E: de::Error>(&mut self, bytes: usize) -> Result<(), E> {
        *self.0 = self
            .0
            .checked_sub(bytes + 1)
            .ok_or_else(|| E::custom("too large once its aliases are copied out"))?;
        Ok(())
    }
}

impl<'de> DeserializeSeed<'de> for Measure<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Measure<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("any YAML")
    }

    fn visit_bool<E: de::Error>(mut self, _: bool) -> Result<(), E> {
        self.take(0)
    }

    fn visit_i64<E: de::Error>(mut self, _: i64) -> Result<(), E> {
        self.take(0)
    }

    fn visit_u64<E: de::Error>(mut self, _: u64) -> Result<(), E> {
        self.take(0)
    }

    fn visit_f64<E: de::Error>(mut self, _: f64) -> Result<(), E> {
        self.take(0)
    }

    fn visit_str<E: de::Error>(mut self, text: &str) -> Result<(), E> {
        self.take(text.len())
    }

    fn visit_unit<E: de::Error>(mut self) -> Result<(), E> {
        self.take(0)
    }

    fn visit_none<E: de::Error>(mut self) -> Result<(), E> {
        self.take(0)
    }

    fn visit_some<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        self.deserialize(deserializer)
    }

    fn visit_seq<A: SeqAccess<'de>>(mut self, mut list: A) -> Result<(), A::Error> {
        self.take(0)?;
        while list.next_element_seed(Measure(self.0))?.is_some() {}
        Ok(())
    }

    fn visit_map<A: MapAccess<'de>>(mut self, mut map: A) -> Result<(), A::Error> {
        self.take(0)?;
        while map.next_key_seed(Measure(self.0))?.is_some() {
            map.next_value_seed(Measure(self.0))?;
        }
        Ok(())
    }

    /// A value with a tag.
    fn visit_enum<A: EnumAccess<'de>>(self, tagged: A) -> Result<(), A::Error> {
        let ((), value) = tagged.variant_seed(Measure(self.0))?;
        value.newtype_variant_seed(Measure(self.0))
    }
}

/// What is wrong, without the parser's own line and column numbers, which
/// don't count from the top of the file.
pub(crate) fn message(error: &Error) -> String {
    let mut message = error.to_string();
    while let Some(start) = message.find(" at line ") {
        let mut rest = &message[start + " at line ".len()..];
        rest = rest.trim_start_matches(|c: char| c.is_ascii_digit());
        rest = rest.strip_prefix(" column ").unwrap_or(rest);
        rest = rest.trim_start_matches(|c: char| c.is_ascii_digit());
        message = format!("{}{rest}", &message[..start]);
    }
    message
}

/// Quotes the value on `line` (counted from 1), if it is one Pico would take
/// as it stands.
fn quote_value(text: &str, line: usize) -> Option<String> {
    let lines: Vec<&str> = text.split('\n').collect();
    let index = line.checked_sub(1)?;
    let whole = *lines.get(index)?;
    let full = whole.strip_suffix('\r').unwrap_or(whole);

    let indent = indent_of(full);
    let mut rest = &full[indent..];
    let mut item = false;
    while let Some(inner) = rest.strip_prefix("- ") {
        rest = inner.trim_start_matches(' ');
        item = true;
    }
    let column = full.len() - rest.len();

    // `limit` is how far a following line may be indented without carrying
    // this value on.
    let (value, in_map, limit) = match after_key(rest) {
        Some(value) => (value, true, column),
        None if item => (rest, false, indent),
        None => return None,
    };
    let start = full.len() - value.len();

    // A comment starts at a `#` that follows a space or a tab.
    let end = value
        .match_indices('#')
        .map(|(hash, _)| &value[..hash])
        .find(|head| head.ends_with([' ', '\t']))
        .map_or(value.len(), str::len);
    let value = value[..end].trim_end_matches([' ', '\t']);
    // An item such as `- @k:` is a map to Pico, not text.
    if !needs_quotes(value, in_map) || (!in_map && value.ends_with(':')) {
        return None;
    }

    let carries_on = lines[index + 1..]
        .iter()
        .find(|next| {
            let next = next.trim();
            !next.is_empty() && !next.starts_with('#')
        })
        .is_some_and(|next| indent_of(next) > limit);
    // Inside an unclosed bracket or quote, the line is not what it looks like.
    let open = check(&lines[..index].join("\n")).is_err();
    if carries_on || open {
        return None;
    }

    let quoted = format!(
        "{}'{}'{}",
        &whole[..start],
        value.replace('\'', "''"),
        &whole[start + value.len()..]
    );
    let mut lines = lines;
    lines[index] = &quoted;
    Some(lines.join("\n"))
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

/// The value in `key: value`.
fn after_key(line: &str) -> Option<&str> {
    let colon = match line.chars().next()? {
        '[' | '{' => return None,
        quote @ ('"' | '\'') => {
            let close = line[1..].find(quote)? + 2;
            let rest = line[close..].trim_start_matches([' ', '\t']);
            rest.starts_with(':').then(|| line.len() - rest.len())?
        }
        _ => line
            .match_indices(':')
            .map(|(at, _)| at)
            .find(|at| line[at + 1..].starts_with([' ', '\t']))?,
    };
    let rest = &line[colon + 1..];
    let value = rest.trim_start_matches([' ', '\t']);
    (value.len() < rest.len()).then_some(value)
}

/// Whether Pico takes unquoted `value` as text where real YAML may not.
fn needs_quotes(value: &str, in_map: bool) -> bool {
    match value.chars().next() {
        // These mean something to Pico too.
        None | Some('"' | '\'' | '[' | '{' | '&' | '*' | '!' | '#') => false,
        Some('@' | '`' | '%' | ',' | ']' | '}') => true,
        // `|` or `>` alone, with its modifiers, starts a block of text.
        Some('|' | '>') => !value[1..]
            .trim_start_matches(|c: char| c == '+' || c == '-' || c.is_ascii_digit())
            .trim()
            .is_empty(),
        Some(first) => {
            (matches!(first, '-' | '?') && matches!(value.as_bytes().get(1), None | Some(b' ')))
                || (in_map && (value.contains(": ") || value.ends_with(':')))
        }
    }
}

/// An unquoted date that is no real date.
pub(crate) struct BadDate {
    /// Counted from 1 within the text.
    pub line: usize,
    pub text: String,
}

/// Writes every unquoted timestamp in `text`, at any depth, as the number
/// Pico reads it as, taking UTC if it names no zone. An impossible date
/// becomes `false`, as in Pico, and is returned.
///
/// `text` must already parse. `None` means it could not be read a second time.
pub(crate) fn number_dates(text: &str) -> Option<(String, Vec<BadDate>)> {
    let line_starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(at, _)| at + 1))
        .collect();
    let mut out = String::new();
    let mut bad = Vec::new();
    let mut copied = 0;
    // The last position found: line, column and byte offset.
    let mut last = (0, 0, 0);
    for event in Parser::new_from_str(text) {
        let (event, span) = event.ok()?;
        let Event::Scalar(value, ScalarStyle::Plain, _, None) = event else {
            continue;
        };
        if !date::is_yaml_timestamp(&value) {
            continue;
        }
        // The parser counts lines from 1 and columns in characters.
        // Values come in order, so count on from the last one on this line.
        let (line, column) = (span.start.line(), span.start.col());
        if line != last.0 || column < last.1 {
            last = (line, 0, *line_starts.get(line.checked_sub(1)?)?);
        }
        let ahead = text[last.2..].char_indices().nth(column - last.1)?.0;
        last = (line, column, last.2 + ahead);
        let mut start = last.2;
        // The position of a value with an anchor is that of the `&`.
        if let Some(anchored) = text[start..].strip_prefix('&') {
            let after = anchored
                .find(char::is_whitespace)
                .map(|at| &anchored[at..])?;
            start = text.len() - after.trim_start().len();
        }
        // A value folded over two lines is not written as it reads.
        if start < copied || !text[start..].starts_with(value.as_ref()) {
            continue;
        }
        out.push_str(&text[copied..start]);
        match date::parse(&value, &TimeZone::UTC) {
            Some(time) => out.push_str(&time.to_string()),
            None => {
                out.push_str("false");
                bad.push(BadDate {
                    line: span.start.line(),
                    text: value.to_string(),
                });
            }
        }
        copied = start + value.len();
    }
    out.push_str(&text[copied..]);
    Some((out, bad))
}
