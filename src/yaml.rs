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

/// The work one call may do, over all its passes: a unit is about a byte read.
const BUDGET: usize = 2 * 1024 * 1024;
/// What a value costs to visit, on top of the bytes of its text. This also
/// holds what one pass can copy out of aliases to about 256,000 values.
const NODE: usize = 8;
const TOO_COSTLY: &str =
    "too large to read: aliases repeat too much, or too many values need quoting";

/// Why a text can't be parsed.
#[derive(Debug)]
pub(crate) struct Fault {
    /// Counted from 1 within the text.
    pub line: Option<usize>,
    pub msg: String,
}

impl From<Error> for Fault {
    fn from(error: Error) -> Self {
        Fault {
            line: error.location().map(|at| at.line()),
            msg: message(&error),
        }
    }
}

/// Parses YAML. The second value is the text that was parsed, which differs
/// from `text` only in quotes added within lines.
///
/// A value is only quoted where the strict parser rejects it and Pico keeps it.
pub(crate) fn parse(text: &str) -> Result<(Value, String), Fault> {
    let mut budget = Budget::new(text);
    let mut text = text.to_owned();
    let mut last_line = None;
    while let Err(e) = budget.check(&text) {
        let line = e.location().map(|at| at.line());
        let quoted = line.and_then(|line| quote_value(&text, line, &mut budget));
        if budget.spent {
            return Err(Fault {
                line: line.or(last_line),
                msg: TOO_COSTLY.into(),
            });
        }
        match quoted {
            Some(quoted) => text = quoted,
            None => return Err(e.into()),
        }
        last_line = line;
    }
    Ok((serde_yaml_ng::from_str(&text)?, text))
}

/// The work left to one call of `parse`.
struct Budget {
    left: usize,
    /// Set once something could not be paid for.
    spent: bool,
    /// The parser's time grows with how deep brackets go, so reading a byte
    /// costs this many 64ths of a unit.
    weight: usize,
    /// The bytes each load copies from tag directives onto tags.
    tags: usize,
    /// The most bytes a number can be written in. The parser reads a number
    /// from its text every time, but only hands us its value.
    number: usize,
}

impl Budget {
    fn new(text: &str) -> Budget {
        // A number in double quotes may run on after a `\` at a line's end.
        let joined = text
            .split('\n')
            .map(str::trim)
            .collect::<Vec<_>>()
            .join("\n")
            .replace("\\\n", "");
        // The longest `%TAG` line, which every tag may repeat.
        let prefix = text
            .match_indices("%TAG")
            .map(|(at, _)| text[at..].split(['\n', '\r']).next().unwrap_or("").len())
            .max()
            .unwrap_or(0);
        Budget {
            tags: prefix.saturating_mul(text.matches('!').count()),
            left: BUDGET,
            spent: false,
            weight: 64 + text.bytes().filter(|b| matches!(b, b'[' | b'{')).count(),
            number: joined
                .split(|c: char| !(c.is_ascii_alphanumeric() || "_+-.\\".contains(c)))
                .filter(|word| word.contains(|c: char| c.is_ascii_digit()))
                .map(str::len)
                .max()
                .unwrap_or(0),
        }
    }

    fn spend<E: de::Error>(&mut self, units: usize) -> Result<(), E> {
        match self.left.checked_sub(units) {
            Some(left) if !self.spent => {
                self.left = left;
                Ok(())
            }
            _ => {
                self.spent = true;
                Err(E::custom(TOO_COSTLY))
            }
        }
    }

    /// Looks for faults in `text`, following aliases but keeping nothing. Only
    /// a text which passes is safe to load.
    fn check(&mut self, text: &str) -> Result<(), Error> {
        // The whole text is read first, then visited as far as any fault.
        self.spend::<Error>((text.len() * self.weight / 64).saturating_add(self.tags))?;
        Measure(self).deserialize(serde_yaml_ng::Deserializer::from_str(text))
    }
}

/// Charges the budget for each value visited.
struct Measure<'a>(&'a mut Budget);

impl Measure<'_> {
    fn take<E: de::Error>(&mut self, bytes: usize) -> Result<(), E> {
        self.0.spend(NODE + bytes)
    }

    fn number<E: de::Error>(mut self) -> Result<(), E> {
        let bytes = self.0.number;
        self.take(bytes)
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

    fn visit_i64<E: de::Error>(self, _: i64) -> Result<(), E> {
        self.number()
    }

    fn visit_u64<E: de::Error>(self, _: u64) -> Result<(), E> {
        self.number()
    }

    fn visit_f64<E: de::Error>(self, _: f64) -> Result<(), E> {
        self.number()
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
fn message(error: &Error) -> String {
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
fn quote_value(text: &str, line: usize, budget: &mut Budget) -> Option<String> {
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
    let open = budget.check(&lines[..index].join("\n")).is_err();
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
