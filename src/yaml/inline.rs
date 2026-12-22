//! Values on one line, as Symfony's classes `Inline` and `Unescaper` read them.

use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::{Map, Value};

use super::block::alias_name;
use super::{BLANKS, Put, Shared, check_depth, is_space, unite};
use crate::date;
use crate::php;

/// Symfony ends such a value with the line.
const OPEN: &str = "a bracket is not closed on its line";

/// Reads one value.
pub(super) struct Inline<'a, 's> {
    text: &'a str,
    /// The place in `text` where to go on.
    at: usize,
    line: usize,
    depth: usize,
    shared: &'s mut Shared,
}

impl<'a, 's> Inline<'a, 's> {
    /// `depth` is how many lists and maps it is in.
    pub(super) fn parse(
        text: &'a str,
        line: usize,
        depth: usize,
        shared: &'s mut Shared,
    ) -> Result<Value, String> {
        let text = text.trim_matches(BLANKS);
        let mut inline = Inline {
            text,
            at: 0,
            line,
            depth,
            shared,
        };
        let value = match text.chars().next() {
            None => return Ok("".into()),
            Some('[') => inline.list()?,
            Some('{') => inline.map()?,
            Some(_) => inline.scalar(&[])?,
        };
        let rest = inline.rest();
        let comment = rest.trim_start_matches(is_space);
        let is_comment = comment.len() < rest.len() && comment.starts_with('#');
        // PHP takes the text `0` for nothing.
        if !is_comment && !rest.is_empty() && rest != "0" {
            return Err("there is something after the value".into());
        }
        Ok(value)
    }

    /// Reads the key of a line `key: value`. It can't be an alias.
    pub(super) fn key(text: &'a str, line: usize, shared: &'s mut Shared) -> Result<Value, String> {
        if text.starts_with('*') {
            return Err("a key can't be an alias".into());
        }
        let mut inline = Inline {
            text,
            at: 0,
            line,
            depth: 0,
            shared,
        };
        inline.scalar(&[])
    }

    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    /// Reads a value that isn't a list or map, up to one of `ends`.
    fn scalar(&mut self, ends: &[char]) -> Result<Value, String> {
        if self.rest().starts_with(['"', '\'']) {
            return Ok(self.quoted(ends)?.into());
        }
        let text = self.plain(ends)?;
        self.evaluate(text)
    }

    fn quoted(&mut self, ends: &[char]) -> Result<String, String> {
        let rest = self.rest();
        let length = quoted_length(rest).ok_or("a quote is not closed on its line")?;
        let inner = &rest[1..length - 1];
        let text = if rest.starts_with('"') {
            unescape(inner)?
        } else {
            inner.replace("''", "'")
        };
        self.at += length;
        if !ends.is_empty() && !self.rest().trim_start_matches(' ').starts_with(ends) {
            return Err("there is something after the closing quote".into());
        }
        Ok(text)
    }

    fn plain(&mut self, ends: &[char]) -> Result<&'a str, String> {
        let rest = self.rest();
        if ends.is_empty() {
            self.at = self.text.len();
            return Ok(before_comment(rest));
        }
        // It has at least one character, whatever that is.
        let first = rest.chars().next().map_or(0, char::len_utf8);
        let end = rest[first..].find(ends);
        let end = end.ok_or(OPEN)? + first;
        self.at += end;
        Ok(&rest[..end])
    }

    fn list(&mut self) -> Result<Value, String> {
        self.deeper()?;
        let mut list = Vec::new();
        self.at += 1;
        while let Some(c) = self.rest().chars().next() {
            match c {
                '[' => list.push(self.list()?),
                '{' => list.push(self.map()?),
                ']' => {
                    self.at += 1;
                    self.depth -= 1;
                    return Ok(list.into());
                }
                ',' | ' ' => self.at += 1,
                _ => {
                    let is_quoted = c == '"' || c == '\'';
                    let mut value = self.scalar(&[',', ']'])?;
                    if !is_quoted
                        && let Value::String(text) = &value
                        && text.contains(": ")
                    {
                        // `[key: value]`
                        let text = format!("{{{text}}}");
                        let mut inline = Inline {
                            text: &text,
                            at: 0,
                            line: self.line,
                            depth: self.depth,
                            shared: &mut *self.shared,
                        };
                        value = inline.map()?;
                    }
                    list.push(value);
                }
            }
        }
        Err(OPEN.into())
    }

    fn map(&mut self) -> Result<Value, String> {
        self.deeper()?;
        let mut map = Map::new();
        let mut overwrites = false;
        self.at += 1;
        while let Some(c) = self.rest().chars().next() {
            match c {
                ' ' | ',' => {
                    self.at += 1;
                    continue;
                }
                '}' => {
                    self.at += 1;
                    self.depth -= 1;
                    return Ok(map.into());
                }
                _ => {}
            }
            let key = if c == '"' || c == '\'' {
                self.quoted(&[':', ' '])?
            } else {
                self.plain(&[':', ' '])?.to_owned()
            };
            let is_merge = key == "<<";
            overwrites |= is_merge;
            if !self.rest().trim_start_matches(' ').starts_with(':') {
                self.warn_of_space(&key);
            }
            self.at += self.rest().len() - self.rest().trim_start_matches([':', ' ']).len();
            // Only a list that is written out can hold several maps.
            let is_list = self.rest().starts_with('[');
            let value = match self.rest().chars().next() {
                None => break,
                Some('[') => self.list()?,
                Some('{') => self.map()?,
                Some(_) => self.scalar(&[',', '}'])?,
            };
            match value {
                Value::Array(maps) if is_merge && is_list => {
                    for other in maps {
                        unite(&mut map, other)?;
                    }
                }
                other if is_merge => unite(&mut map, other)?,
                value => {
                    let line = self.line;
                    self.shared
                        .put(&mut map, (key, value), Put { overwrites, line });
                }
            }
        }
        Err(OPEN.into())
    }

    /// `{My Logo: x}` is `{"My": "Logo: x"}`.
    fn warn_of_space(&mut self, key: &str) {
        let msg = format!(
            "in braces a name ends at the first space, as in Pico, so \"{key}\" is the name and what \
             follows is its value (hint: put a name with spaces in quotes, and `:` after each name)"
        );
        self.shared.warn(self.line, msg);
    }

    fn deeper(&mut self) -> Result<(), String> {
        self.depth += 1;
        check_depth(self.depth)
    }

    /// What unquoted text means.
    fn evaluate(&mut self, text: &str) -> Result<Value, String> {
        let text = text.trim_matches(BLANKS);
        if let Some(name) = text.strip_prefix('*') {
            return match alias_name(name) {
                "" => Err("`*` needs the name of an anchor, or quotes".into()),
                name => self.shared.alias(name, self.depth),
            };
        }
        let is = |word: &str| text.eq_ignore_ascii_case(word);
        if text.is_empty() || text == "~" || is("null") {
            return Ok(Value::Null);
        }
        if is("true") || is("false") {
            return Ok(is("true").into());
        }
        if !text.starts_with(|c: char| c.is_ascii_digit() || "+-.!".contains(c)) {
            return Ok(text.into());
        }
        if let Some(rest) = text.strip_prefix("!str") {
            // One more is taken for a space.
            let mut rest = rest.chars();
            rest.next();
            return Ok(rest.as_str().into());
        }
        if let Some(rest) = text.strip_prefix("! ") {
            let (line, depth) = (self.line, self.depth);
            let mut inline = Inline {
                text: rest,
                at: 0,
                line,
                depth,
                shared: &mut *self.shared,
            };
            let value = inline.scalar(&[])?;
            return Ok(whole_number(&value).into());
        }
        if text.starts_with("!php/object:") || text.starts_with("!!php/object:") {
            return Ok(Value::Null);
        }
        if let Some(rest) = text.strip_prefix("!!float ") {
            return Ok(float(leading_number(rest)));
        }
        if let Some(number) = number(text) {
            return Ok(number);
        }
        if date::is_yaml_timestamp(text) {
            // It always names a day, so the present doesn't matter.
            let found = date::strtotime(text, &TimeZone::UTC, Timestamp::UNIX_EPOCH);
            return Ok(found.map_or_else(
                || {
                    let msg = format!("cannot read the date \"{text}\"");
                    self.shared.warn(self.line, msg);
                    false.into()
                },
                |found| found.seconds.into(),
            ));
        }
        Ok(text.into())
    }
}

/// The length of the quoted text at the start, with its quotes.
pub(super) fn quoted_length(text: &str) -> Option<usize> {
    let quote = text.chars().next()?;
    let mut chars = text.char_indices().skip(1).peekable();
    while let Some((at, c)) = chars.next() {
        if c == '\\' && quote == '"' {
            chars.next();
        } else if c == quote && (quote == '"' || chars.next_if(|(_, c)| *c == quote).is_none()) {
            return Some(at + 1);
        }
    }
    None
}

/// Unquoted text before its comment.
fn before_comment(text: &str) -> &str {
    let mut hashes = text.match_indices('#').map(|(at, _)| &text[..at]);
    let found = hashes.find(|before| before.ends_with([' ', '\t']));
    found.map_or(text, |before| before.trim_end_matches([' ', '\t']))
}

/// Reads what is between double quotes.
fn unescape(text: &str) -> Result<String, String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('\\') {
        out += &rest[..at];
        rest = &rest[at + 1..];
        let Some(letter) = rest.chars().next() else {
            out.push('\\');
            break;
        };
        let after = &rest[letter.len_utf8()..];
        let digits = match letter {
            'x' => 2,
            'u' => 4,
            'U' => 8,
            _ => 0,
        };
        let code = after
            .get(..digits)
            .filter(|code| digits > 0 && code.bytes().all(|b| b.is_ascii_hexdigit()));
        if let Some(code) = code {
            let number = u32::from_str_radix(code, 16).unwrap_or(0) % 0x20_0000;
            let c = char::from_u32(number);
            out.push(c.ok_or_else(|| format!("\"\\{letter}{code}\" is no character"))?);
            rest = &after[digits..];
            continue;
        }
        match letter {
            '0' => out.push('\0'),
            'a' => out.push('\x07'),
            'b' => out.push('\x08'),
            't' | '\t' => out.push('\t'),
            'n' => out.push('\n'),
            'v' => out.push('\x0b'),
            'f' => out.push('\x0c'),
            'r' => out.push('\r'),
            'e' => out.push('\x1b'),
            ' ' | '"' | '/' | '\\' => out.push(letter),
            'N' => out.push('\u{85}'),
            '_' => out.push('\u{a0}'),
            'L' => out.push('\u{2028}'),
            'P' => out.push('\u{2029}'),
            // Without its digits it is a character with the number 0.
            'x' | 'u' | 'U' => out.push('\0'),
            other => out.extend(['\\', other]),
        }
        rest = after;
    }
    out += rest;
    Ok(out)
}

/// A key as PHP keeps it.
pub(super) fn key_text(key: &Value) -> String {
    match key {
        Value::Bool(false) => "0".into(),
        other => php::to_text(other).unwrap_or_default(),
    }
}

/// Unquoted text that is a number.
fn number(text: &str) -> Option<Value> {
    let is = |word: &str| text.eq_ignore_ascii_case(word);
    let all_digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let whole = text.strip_prefix('-').unwrap_or(text);
    if all_digits(whole) {
        if whole.starts_with('0') {
            return Some(in_base(whole, 8));
        }
        // PHP keeps a number that is too long for it as text.
        let number = text.parse::<i64>();
        return Some(number.map_or_else(|_| text.into(), Value::from));
    }
    if is_numeric(text) {
        return Some(float(text.parse().unwrap_or(0.0)));
    }
    if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X"))
        && !hex.is_empty()
        && hex.bytes().all(|b| b.is_ascii_hexdigit())
    {
        let is_read = text.starts_with("0x");
        return Some(if is_read { in_base(hex, 16) } else { 0.into() });
    }
    if is(".inf") || is(".nan") {
        return Some(float(f64::INFINITY));
    }
    if is("-.inf") {
        return Some(float(f64::NEG_INFINITY));
    }
    // `1,000.50`
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    let (thousands, fraction) = unsigned.split_once('.').unwrap_or((unsigned, "0"));
    let is_grouped = !thousands.is_empty()
        && thousands.bytes().all(|b| b.is_ascii_digit() || b == b',')
        && all_digits(fraction);
    is_grouped.then(|| float(leading_number(&text.replace(',', ""))))
}

/// PHP's `is_numeric`, for text without blanks around it.
fn is_numeric(text: &str) -> bool {
    // Rust would also read `+inf`.
    let is_written = |b: u8| b.is_ascii_digit() || b"+-.eE".contains(&b);
    text.bytes().all(is_written) && text.parse::<f64>().is_ok()
}

/// The number that a text starts with, or 0, as PHP turns text into one.
fn leading_number(text: &str) -> f64 {
    let text = text.trim_start_matches(is_space);
    let end = text
        .find(|c: char| !c.is_ascii_digit() && !"+-.eE".contains(c))
        .unwrap_or(text.len());
    // No number is that long with an `e` or a sign after it.
    let mut ends = (0..=end).rev().take(400);
    let found = ends.find(|end| is_numeric(&text[..*end]));
    found.map_or(0.0, |end| text[..end].parse().unwrap_or(0.0))
}

/// PHP's `(int)`.
fn whole_number(value: &Value) -> i64 {
    match value {
        Value::Null => 0,
        Value::Bool(value) => i64::from(*value),
        Value::Number(number) => number
            .as_i64()
            .unwrap_or_else(|| number.as_f64().unwrap_or(0.0) as i64),
        Value::String(text) => {
            let sign = usize::from(text.starts_with(['+', '-']));
            let digits = text[sign..].bytes().take_while(u8::is_ascii_digit).count();
            let whole = text[..sign + digits].parse();
            let has_more = text[sign + digits..].starts_with(['.', 'e', 'E']);
            match whole {
                Ok(whole) if !has_more => whole,
                _ => leading_number(text) as i64,
            }
        }
        Value::Array(list) => i64::from(!list.is_empty()),
        Value::Object(map) => i64::from(!map.is_empty()),
    }
}

/// Reads `digits` as PHP's `octdec` and `hexdec` do: digits the base does not
/// have are left out, and a number too large to be whole becomes a float.
fn in_base(digits: &str, base: u32) -> Value {
    let digits = digits.chars().filter_map(|c| c.to_digit(base));
    let whole = digits.clone().try_fold(0_i64, |number, digit| {
        number.checked_mul(base.into())?.checked_add(digit.into())
    });
    let rounded = || digits.fold(0.0, |n, digit| n * f64::from(base) + f64::from(digit));
    whole.map_or_else(|| float(rounded()), Value::from)
}

/// PHP writes 1000.0 as `1000`, so a theme sees no difference between a whole
/// number and a float with the same value. JSON has no endless numbers, so they
/// are the text that PHP prints for them.
fn float(number: f64) -> Value {
    if number.is_infinite() {
        if number > 0.0 { "INF" } else { "-INF" }.into()
    } else if number.fract() == 0.0 && number.abs() < 1e15 {
        (number as i64).into()
    } else {
        number.into()
    }
}
