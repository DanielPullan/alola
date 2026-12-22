//! YAML as Pico reads it, for settings and front matter.
//!
//! Pico uses Symfony YAML 2.8, which keeps several unquoted values that are
//! errors in real YAML, reads unquoted dates as Unix times, and has its own
//! rules for numbers.

use std::collections::HashMap;

use jiff::tz::TimeZone;
use saphyr_parser::{Event, Parser, ScalarStyle, Tag};
use serde_json::{Map, Value};

use crate::date;

/// How deep lists and maps may go, aliases included.
const DEPTH_LIMIT: usize = 128;
/// The most a text may grow to once its aliases are copied out: the bytes of
/// its keys and values, and `NODE` more for each. What is kept for later
/// aliases counts too.
const SIZE_LIMIT: usize = 4 * 1024 * 1024;
const NODE: usize = 8;
/// The longest `%TAG` line, in bytes. The parser copies it onto every tag.
const TAG_LINE_LIMIT: usize = 256;

const TOO_DEEP: &str = "brackets, lists or maps go too deep";

/// Why a text can't be read.
#[derive(Debug)]
pub(crate) struct Fault {
    /// Counted from 1 within the text.
    pub line: usize,
    pub msg: String,
}

/// What a text says.
#[derive(Debug)]
pub(crate) struct Loaded {
    pub value: Value,
    /// Things that are wrong but were read all the same.
    pub warnings: Vec<Fault>,
}

/// Reads YAML of up to `limit` bytes.
pub(crate) fn parse(text: &str, limit: usize) -> Result<Loaded, Fault> {
    if text.len() > limit {
        let msg = format!("too large: more than {} KiB of YAML", limit / 1024);
        return Err(Fault { line: 1, msg });
    }
    // Like Symfony, take every kind of line end as one.
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    load(&text).or_else(|fault| {
        // Real YAML is never changed, only text that has failed.
        let quoted = quote_values(&text);
        if quoted == text {
            return Err(fault);
        }
        load(&quoted)
    })
}

fn load(text: &str) -> Result<Loaded, Fault> {
    let lines = text.lines().count().max(1);
    let fault = |line: usize, msg: &str| Fault {
        // The parser puts an unexpected end on the line after the last.
        line: line.clamp(1, lines),
        msg: msg.into(),
    };
    let is_long_tag = |line: &str| {
        line.len() > TAG_LINE_LIMIT && line.trim_start_matches('\u{feff}').starts_with("%TAG")
    };
    if let Some(index) = text.lines().position(is_long_tag) {
        return Err(fault(index + 1, "too large: a very long %TAG line"));
    }

    let mut loader = Loader::default();
    for event in Parser::new_from_str(text) {
        let (event, span) = event.map_err(|e| {
            let msg = match e.info() {
                // Only brackets are limited by the parser itself.
                "recursion limit exceeded" => TOO_DEEP,
                msg => msg,
            };
            fault(e.marker().line(), msg)
        })?;
        loader.line = span.start.line();
        loader.take(event).map_err(|msg| fault(loader.line, &msg))?;
    }
    Ok(Loaded {
        value: loader.root.unwrap_or_default(),
        warnings: loader.warnings,
    })
}

/// A finished value.
#[derive(Clone)]
struct Node {
    value: Value,
    /// What it counts towards `SIZE_LIMIT`.
    size: usize,
    /// The levels of lists and maps in it.
    depth: usize,
}

/// A list or map whose end has not been reached.
struct Open {
    /// `value` is the list or map so far, and `size` the total before it.
    node: Node,
    anchor: usize,
    /// In a map, the key that waits for its value.
    key: Option<String>,
    /// Whether the map has had a `<<`, after which later keys win.
    merged: bool,
}

/// Builds a value from the parser's events.
#[derive(Default)]
struct Loader {
    line: usize,
    open: Vec<Open>,
    root: Option<Value>,
    /// Finished values that have an anchor, by the parser's number for it.
    anchors: HashMap<usize, Node>,
    /// The size of the text so far, with its aliases copied out.
    size: usize,
    /// The size of the copies in `anchors`.
    kept: usize,
    warnings: Vec<Fault>,
}

impl Loader {
    fn take(&mut self, event: Event) -> Result<(), String> {
        match event {
            Event::Scalar(text, style, anchor, tag) => {
                let value = self.scalar(&text, style, tag.as_deref());
                let size = NODE + value.as_str().map_or(0, str::len);
                let depth = 0;
                self.size += size;
                self.finish(Node { value, size, depth }, anchor)
            }
            Event::SequenceStart(anchor, _) => self.start(Value::Array(Vec::new()), anchor),
            Event::MappingStart(anchor, _) => self.start(Value::Object(Map::new()), anchor),
            Event::SequenceEnd | Event::MappingEnd => {
                let Some(Open {
                    mut node, anchor, ..
                }) = self.open.pop()
                else {
                    return Err("a list or map ends before it starts".into());
                };
                node.size = self.size - node.size;
                self.finish(node, anchor)
            }
            Event::Alias(anchor) => {
                let Some(node) = self.anchors.get(&anchor) else {
                    return Err("an alias can't be used inside its own anchor".into());
                };
                if self.open.len() + node.depth > DEPTH_LIMIT {
                    return Err(TOO_DEEP.into());
                }
                self.size += node.size;
                check_size(self.size + self.kept)?;
                let node = node.clone();
                self.finish(node, 0)
            }
            Event::DocumentStart(_) if self.root.is_some() => {
                Err("there can only be one YAML document".into())
            }
            _ => Ok(()),
        }
    }

    fn start(&mut self, value: Value, anchor: usize) -> Result<(), String> {
        if self.open.len() == DEPTH_LIMIT {
            return Err(TOO_DEEP.into());
        }
        let node = Node {
            value,
            size: self.size,
            depth: 1,
        };
        self.open.push(Open {
            node,
            anchor,
            key: None,
            merged: false,
        });
        self.size += NODE;
        Ok(())
    }

    /// Puts a finished value where it belongs.
    fn finish(&mut self, node: Node, anchor: usize) -> Result<(), String> {
        if anchor > 0 {
            self.kept += node.size;
            check_size(self.size + self.kept)?;
            self.anchors.insert(anchor, node.clone());
        }
        let Some(parent) = self.open.last_mut() else {
            self.root = Some(node.value);
            return Ok(());
        };
        parent.node.depth = parent.node.depth.max(node.depth + 1);
        match &mut parent.node.value {
            Value::Array(list) => list.push(node.value),
            Value::Object(map) => match parent.key.take() {
                None => {
                    let key = key_text(node.value)?;
                    parent.merged |= key == "<<";
                    if !parent.merged && map.get(&key).is_some_and(|value| !value.is_null()) {
                        let msg = format!("\"{key}\" is given twice, so only the first is used");
                        let line = self.line;
                        self.warnings.push(Fault { line, msg });
                    }
                    parent.key = Some(key);
                }
                Some(key) if key == "<<" => merge(map, node.value)?,
                // As in PHP, a key without a value does not count as given.
                Some(key) => {
                    if parent.merged || map.get(&key).is_none_or(Value::is_null) {
                        map.insert(key, node.value);
                    }
                }
            },
            _ => unreachable!("only lists and maps are opened"),
        }
        Ok(())
    }

    fn scalar(&mut self, text: &str, style: ScalarStyle, tag: Option<&Tag>) -> Value {
        let plain = style == ScalarStyle::Plain;
        match tag {
            Some(tag) if tag.is_yaml_core_schema() => {
                match (tag.suffix.as_str(), plain_value(text)) {
                    ("str", _) => text.into(),
                    (_, value) => value.unwrap_or_else(|| text.into()),
                }
            }
            Some(tag) if tag.handle == "!" && tag.suffix == "str" => text.into(),
            // Symfony keeps any other tag in the text, as in `!Hello World`.
            Some(tag) if plain && tag.handle == "!" => {
                format!("!{} {text}", tag.suffix).trim_end().into()
            }
            _ if !plain => text.into(),
            _ if date::is_yaml_timestamp(text) => {
                match date::strtotime(text, &TimeZone::UTC, jiff::Timestamp::now())
                    .map(|found| found.seconds)
                {
                    Some(time) => time.into(),
                    // As in Pico, a date that does not exist is `false`.
                    None => {
                        let msg = format!("cannot read the date \"{text}\"");
                        let line = self.line;
                        self.warnings.push(Fault { line, msg });
                        false.into()
                    }
                }
            }
            _ => plain_value(text).unwrap_or_else(|| text.into()),
        }
    }
}

/// To be asked before anything is copied.
fn check_size(size: usize) -> Result<(), String> {
    if size > SIZE_LIMIT {
        return Err("too large once its aliases are copied out".into());
    }
    Ok(())
}

/// Adds what `<<` names to `map`. Keys that are already there win.
fn merge(map: &mut Map<String, Value>, value: Value) -> Result<(), String> {
    let maps = match value {
        Value::Array(list) => list,
        value => vec![value],
    };
    for value in maps {
        let Value::Object(other) = value else {
            return Err("\"<<\" needs a map or a list of maps".into());
        };
        for (key, value) in other {
            map.entry(key).or_insert(value);
        }
    }
    Ok(())
}

/// A key as PHP would keep it.
fn key_text(key: Value) -> Result<String, String> {
    match key {
        Value::String(text) => Ok(text),
        Value::Null => Ok(String::new()),
        Value::Bool(b) => Ok(if b { "1" } else { "0" }.into()),
        Value::Number(n) => Ok(n.to_string()),
        _ => Err("a key can't be a list or a map".into()),
    }
}

/// The value of unquoted `text`, by the rules in Symfony's `evaluateScalar`.
/// `None` means it is just text.
fn plain_value(text: &str) -> Option<Value> {
    let is = |word: &str| text.eq_ignore_ascii_case(word);
    if text.is_empty() || text == "~" || is("null") {
        return Some(Value::Null);
    }
    if is("true") || is("false") {
        return Some(is("true").into());
    }
    if !text.starts_with(|c: char| c.is_ascii_digit() || "+-.".contains(c)) {
        return None;
    }
    let all_digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let whole = text.strip_prefix('-').unwrap_or(text);
    if all_digits(whole) {
        // PHP keeps a number that is too long for it as text.
        return if whole.starts_with('0') {
            Some(in_base(whole, 8))
        } else {
            text.parse::<i64>().ok().map(Value::from)
        };
    }
    if let Some(hex) = text.strip_prefix("0x")
        && !hex.is_empty()
        && hex.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Some(in_base(hex, 16));
    }
    // Rust would also read `+inf`.
    if text
        .bytes()
        .all(|b| b.is_ascii_digit() || b"+-.eE".contains(&b))
        && let Ok(number) = text.parse::<f64>()
    {
        return Some(float(number));
    }
    // `1,000.50`
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    let (thousands, fraction) = unsigned.split_once('.').unwrap_or((unsigned, "0"));
    (all_digits(&thousands.replace(',', "")) && all_digits(fraction))
        .then(|| text.replace(',', "").parse().ok().map(float))?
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
/// number and a float with the same value.
fn float(number: f64) -> Value {
    if number.fract() == 0.0 && number.abs() < 1e15 {
        (number as i64).into()
    } else {
        number.into()
    }
}

/// Quotes each value that Pico takes as it stands and real YAML does not.
/// Quotes are only added within lines, so line numbers stay true.
///
/// This must not touch a line inside another value. So it stops at the first
/// line it can't be sure of and leaves the rest as it is.
fn quote_values(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    let mut lines = text.split_inclusive('\n').peekable();
    // Lines indented further than this carry on the value above them.
    let mut value_indent = None;
    while let Some(whole) = lines.next() {
        let line = whole.trim_end_matches('\n');
        if is_blank(line) || value_indent.is_some_and(|limit| indent_of(line) > limit) {
            out.push_str(whole);
            continue;
        }
        let Some(entry) = Entry::read(line) else {
            out.push_str(whole);
            break;
        };
        let value = before_comment(&line[entry.start..]);
        value_indent = (!value.is_empty()).then_some(entry.limit);

        // Blank lines and comments before the next value don't carry this on.
        let mut held = String::new();
        while let Some(blank) = lines.next_if(|next| is_blank(next)) {
            held.push_str(blank);
        }
        let carries_on = lines
            .peek()
            .is_some_and(|next| indent_of(next) > entry.limit);
        if !entry.tagged && needs_quotes(value, entry.in_map) && !carries_on {
            out.push_str(&line[..entry.start]);
            out.push('\'');
            out.push_str(&value.replace('\'', "''"));
            out.push('\'');
            out.push_str(&whole[entry.start + value.len()..]);
        } else {
            out.push_str(whole);
        }
        out.push_str(&held);
    }
    out.extend(lines);
    out
}

/// A line that holds a key or a list item.
struct Entry {
    /// Where the value starts. It may be empty, and be on the next line.
    start: usize,
    /// Whether the value has a key on this line.
    in_map: bool,
    tagged: bool,
    /// Lines indented further than this belong to the value.
    limit: usize,
}

impl Entry {
    /// Reads a line that is not inside a value. `None` means it is something
    /// else, or that a quote or bracket on it stays open.
    fn read(line: &str) -> Option<Entry> {
        let indent = indent_of(line);
        let mut rest = &line[indent..];
        while let Some(inner) = rest.strip_prefix("- ") {
            rest = inner.trim_start_matches(' ');
        }
        if rest == "-" {
            rest = "";
        }
        let is_item = rest.len() < line.len() - indent;
        let is_marker = line.trim_end() == "---";
        if rest.starts_with(['\t', '\u{feff}'])
            || rest.starts_with("-\t")
            || (line.starts_with("---") && !is_marker)
        {
            return None;
        }
        let (mut value, in_map, limit) = match after_key(rest) {
            Some(value) => (value, true, line.len() - rest.len()),
            None if is_item => (rest, false, indent),
            None if is_marker => ("", false, indent),
            None => return None,
        };

        // What an anchor or a tag belongs to may start on the next line.
        let mut tagged = false;
        while value.starts_with(['&', '!']) {
            tagged |= value.starts_with('!');
            let name = value.find([' ', '\t']).unwrap_or(value.len());
            if value[..name].contains(['[', ']', '{', '}', ',']) {
                return None;
            }
            value = value[name..].trim_start_matches([' ', '\t']);
        }

        let is_sure = match value.chars().next() {
            Some('"' | '\'' | '[' | '{') => is_whole(value),
            Some('*') => !before_comment(value).contains([' ', '\t']),
            Some('-' | '?') if !in_map => !starts_entry(value),
            _ => true,
        };
        is_sure.then_some(Entry {
            start: line.len() - value.len(),
            in_map,
            tagged,
            limit,
        })
    }
}

/// Whether every quote and bracket in `value` is closed. What an alias names
/// is not known here, so aliases are read as text.
fn is_whole(value: &str) -> bool {
    let value = value.replace('*', "x");
    Parser::new_from_str(&value).all(|event| event.is_ok())
}

fn is_blank(line: &str) -> bool {
    let line = line.trim_matches([' ', '\t', '\n']);
    line.is_empty() || line.starts_with('#')
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

/// The part of unquoted `text` before any comment. A comment starts at a `#`
/// that is first or follows a space or a tab.
fn before_comment(text: &str) -> &str {
    text.match_indices('#')
        .map(|(hash, _)| &text[..hash])
        .find(|head| head.is_empty() || head.ends_with([' ', '\t']))
        .unwrap_or(text)
        .trim_end_matches([' ', '\t'])
}

/// The value in `key: value`, which is empty if it is not on this line.
fn after_key(line: &str) -> Option<&str> {
    let ends_key = |rest: &str| rest.is_empty() || rest.starts_with([' ', '\t']);
    let colon = match line.chars().next()? {
        // None of these starts a plain key.
        c if ":[]{},&*!|>?%@`".contains(c) => return None,
        quote @ ('"' | '\'') => {
            let close = line[1..].find(quote)? + 2;
            let rest = line[close..].trim_start_matches([' ', '\t']);
            // A `\` may mean that the quote found is not the last.
            let is_key = rest.starts_with(':') && !line[..close].contains('\\');
            is_key.then(|| line.len() - rest.len())?
        }
        _ => before_comment(line)
            .match_indices(':')
            .map(|(at, _)| at)
            .find(|at| ends_key(&line[at + 1..]))?,
    };
    let rest = &line[colon + 1..];
    ends_key(rest).then(|| rest.trim_start_matches([' ', '\t']))
}

/// Whether `value` starts with `- ` or `? `.
fn starts_entry(value: &str) -> bool {
    value.starts_with(['-', '?']) && matches!(value.as_bytes().get(1), None | Some(b' ' | b'\t'))
}

/// Whether Pico takes unquoted `value` as text where real YAML gives an error.
fn needs_quotes(value: &str, in_map: bool) -> bool {
    let has_colon = value.contains(": ") || value.ends_with(':');
    if has_colon && !in_map {
        // `- @k: v` is a map to Pico, not text.
        return false;
    }
    match value.chars().next() {
        // These mean something to Pico too.
        None | Some('"' | '\'' | '[' | '{' | '*') => false,
        Some('@' | '`' | '%' | ',' | ']' | '}') => true,
        // `|` or `>` alone, with its modifiers, starts a block of text.
        Some('|' | '>') => !value[1..]
            .trim_start_matches(|c: char| c == '+' || c == '-' || c.is_ascii_digit())
            .is_empty(),
        Some(_) => in_map && (has_colon || starts_entry(value)),
    }
}
