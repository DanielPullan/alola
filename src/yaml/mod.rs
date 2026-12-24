//! YAML as Pico reads it, for settings and front matter.
//!
//! Pico uses Symfony YAML 2.8, which goes its own way: it takes several texts
//! that are errors in real YAML, refuses others that are none, and has its own
//! rules for numbers and dates. So this takes the text apart just as that does,
//! function by function: `Block` is its class `Parser`, and `inline` holds its
//! classes `Inline` and `Unescaper`. Odd steps are Symfony's, unless it says
//! otherwise. Symfony YAML is by Fabien Potencier and under the MIT licence, which
//! is in `licences/symfony-yaml.txt`.

mod block;
mod inline;
#[cfg(test)]
mod tests;

use std::collections::HashMap;

use serde_json::{Map, Value};

use block::{Block, Line};

/// How deep lists and maps may go, aliases included.
const DEPTH_LIMIT: usize = 128;
/// The most that the copies of what has an anchor may take: the bytes of keys
/// and values, and `NODE` more for each.
const SIZE_LIMIT: usize = 4 * 1024 * 1024;
const NODE: usize = 8;
/// The most different warnings a text gets.
const WARNING_LIMIT: usize = 20;

/// How many more lines are named for the same warning.
const LINE_LIMIT: usize = 3;

/// Why a text can't be read.
#[derive(Debug)]
pub(crate) struct Fault {
    /// Counted from 1 within the text.
    pub line: usize,
    pub msg: String,
}

/// Something that is wrong in one or more lines, which was read all the same.
#[derive(Debug)]
pub(crate) struct Warning {
    line: usize,
    msg: String,
    /// The next lines with the same, up to `LINE_LIMIT`.
    also: Vec<usize>,
    /// The last line with it, and how many aren't in `also`.
    last: usize,
    more: usize,
}

impl Warning {
    fn new(line: usize, msg: String) -> Warning {
        let (also, last, more) = (Vec::new(), line, 0);
        Warning {
            line,
            msg,
            also,
            last,
            more,
        }
    }

    fn repeat(&mut self, line: usize) {
        if line == self.last {
            return;
        }
        self.last = line;
        if self.also.len() < LINE_LIMIT {
            self.also.push(line);
        } else {
            self.more += 1;
        }
    }

    /// The line and the warning, if the text starts after `before` lines of its
    /// file.
    pub(crate) fn at(&self, before: usize) -> String {
        let mut text = format!("{}: {}", self.line + before, self.msg);
        let mut lines: Vec<String> = self.also.iter().map(|n| (n + before).to_string()).collect();
        let Some(mut last) = lines.pop() else {
            return text;
        };
        if self.more > 0 {
            last += &format!(", and {} more", self.more);
        }
        text += &match lines.is_empty() {
            true => format!(" (also on line {last})"),
            false => format!(" (also on lines {} and {last})", lines.join(", ")),
        };
        text
    }
}

/// What a text says.
#[derive(Debug)]
pub(crate) struct Loaded {
    pub value: Value,
    /// Things that are wrong but were read all the same.
    pub warnings: Vec<Warning>,
    pub ends: Ends,
}

/// The long texts whose last line end hangs on how far Pico's parser has counted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Ends {
    /// Of those with a line end, the one that is the first to lose it.
    pub ended: Option<LongText>,
    /// Of those without, the one that is the first to get one.
    pub bare: Option<LongText>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LongText {
    /// The line of its `key: |`, counted from 0.
    pub line: usize,
    /// Pico's count at its end. It has a line end if that is below the total.
    pub at: usize,
}

/// How far Pico's parser has counted lines. One reads all files and never counts
/// from the start again, and by the count it finds out if a long text such as
/// `|` ends with the file. Then its last line has no line end.
#[derive(Debug, Clone, Copy, Default)]
pub struct Count {
    /// The lines of the first file, without what is left out before it.
    total: Option<usize>,
    /// How many lines were left out at the start of all files so far.
    offset: usize,
}

impl Count {
    /// The lines of the first file. `None` if none was read.
    pub(crate) fn total(self) -> Option<usize> {
        self.total
    }

    /// How many lines were left out since `before`.
    pub(crate) fn left_out_since(self, before: Count) -> usize {
        self.offset - before.offset
    }
}

/// Reads YAML of up to `limit` bytes. `count` is that of the files read before it.
pub(crate) fn parse(text: &str, limit: usize, count: &mut Count) -> Result<Loaded, Fault> {
    if text.len() > limit {
        let msg = format!("too large: more than {} KiB of YAML", limit / 1024);
        return Err(Fault { line: 1, msg });
    }
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines = text.split('\n').enumerate();
    let lines = lines.map(|(number, text)| Line { text, number });
    let mut shared = Shared {
        count: *count,
        ..Shared::default()
    };
    let block = Block::new(count.offset, lines.collect(), count.total, 0, Vec::new());
    let value = block.parse(&mut shared);
    *count = shared.count;
    let value = value?;
    let mut warnings = shared.warnings;
    if shared.unnamed > 1 {
        let more = &mut warnings[WARNING_LIMIT];
        more.msg = format!("{} more warnings from here on aren't shown", shared.unnamed);
    }
    Ok(Loaded {
        value,
        warnings,
        ends: shared.ends,
    })
}

/// What all parts of a text share.
#[derive(Default)]
struct Shared {
    /// What has an anchor, by the name of that.
    anchors: HashMap<String, Anchored>,
    /// How much was copied.
    copied: usize,
    /// Up to `WARNING_LIMIT`, and the first of the others.
    warnings: Vec<Warning>,
    /// How many more there are.
    unnamed: usize,
    count: Count,
    ends: Ends,
}

struct Anchored {
    value: Value,
    size: usize,
    /// The levels of lists and maps in it.
    depth: usize,
}

impl Shared {
    fn warn(&mut self, line: usize, msg: String) {
        let line = line + 1;
        let mut named = self.warnings.iter_mut().take(WARNING_LIMIT);
        if let Some(warning) = named.find(|warning| warning.msg == msg) {
            warning.repeat(line);
            return;
        }
        self.unnamed += usize::from(self.warnings.len() >= WARNING_LIMIT);
        if self.warnings.len() <= WARNING_LIMIT {
            self.warnings.push(Warning::new(line, msg));
        }
    }

    /// Notes a long text for which the count matters.
    fn note_end(&mut self, text: LongText, is_ended: bool) {
        let (place, is_nearer): (_, fn(usize, usize) -> bool) = if is_ended {
            (&mut self.ends.ended, |new, old| new > old)
        } else {
            (&mut self.ends.bare, |new, old| new < old)
        };
        if place.is_none_or(|old| is_nearer(text.at, old.at)) {
            *place = Some(text);
        }
    }

    /// Keeps a copy of `value` for aliases.
    fn keep(&mut self, name: &str, value: &Value) -> Result<(), String> {
        let (size, depth) = measure(value);
        self.count(size)?;
        let value = value.clone();
        let anchored = Anchored { value, size, depth };
        self.anchors.insert(name.to_owned(), anchored);
        Ok(())
    }

    /// A copy of what an alias stands for, `depth` levels down.
    fn alias(&mut self, name: &str, depth: usize) -> Result<Value, String> {
        let Some(anchored) = self.anchors.get(name) else {
            return Err(format!("nothing before this has the anchor \"&{name}\""));
        };
        check_depth(depth + anchored.depth)?;
        let size = anchored.size;
        self.count(size)?;
        Ok(self.anchors[name].value.clone())
    }

    /// To be asked before anything is copied.
    fn count(&mut self, size: usize) -> Result<(), String> {
        self.copied += size;
        if self.copied > SIZE_LIMIT {
            return Err("too large once its aliases are copied out".into());
        }
        Ok(())
    }

    /// Puts a value in a map. The first one stays, unless the map has had a
    /// `<<`. As in PHP, a key without a value doesn't count as given.
    fn put(&mut self, map: &mut Map<String, Value>, entry: (String, Value), rule: Put) {
        let (key, value) = entry;
        if rule.overwrites || map.get(&key).is_none_or(Value::is_null) {
            map.insert(key, value);
        } else {
            let msg = format!("\"{key}\" is given twice, so only the first is used");
            self.warn(rule.line, msg);
        }
    }
}

struct Put {
    overwrites: bool,
    line: usize,
}

fn check_depth(depth: usize) -> Result<(), String> {
    if depth > DEPTH_LIMIT {
        return Err("brackets, lists or maps go too deep".into());
    }
    Ok(())
}

/// The size of a value as `SIZE_LIMIT` counts it, and its levels.
fn measure(value: &Value) -> (usize, usize) {
    let add = |(size, depth): (usize, usize), (other, below): (usize, usize)| {
        (size + other, depth.max(below + 1))
    };
    match value {
        Value::String(text) => (NODE + text.len(), 0),
        Value::Array(list) => list.iter().map(measure).fold((NODE, 1), add),
        Value::Object(map) => {
            let entries = map.iter().map(|(key, value)| {
                let (size, depth) = measure(value);
                (size + NODE + key.len(), depth)
            });
            entries.fold((NODE, 1), add)
        }
        _ => (NODE, 0),
    }
}

/// PHP's `+=` for arrays: adds the entries of `more` whose keys aren't there.
fn unite(map: &mut Map<String, Value>, more: Value) -> Result<(), String> {
    match more {
        Value::Object(more) => {
            for (key, value) in more {
                map.entry(key).or_insert(value);
            }
        }
        Value::Array(more) => {
            for (at, value) in more.into_iter().enumerate() {
                map.entry(at.to_string()).or_insert(value);
            }
        }
        _ => return Err("\"<<\" needs a map or a list of maps".into()),
    }
    Ok(())
}

/// What PHP's `trim` takes away.
const BLANKS: [char; 6] = [' ', '\t', '\n', '\r', '\0', '\u{b}'];

/// A text as a value in YAML, in quotes if it needs them.
pub(crate) fn text(text: &str) -> String {
    let is_plain = text.starts_with(char::is_alphanumeric)
        && !text.contains([':', '#', '"', '\\'])
        // This finds what would be a number, a date or the like.
        && parse(&format!("a: {text}"), usize::MAX, &mut Count::default())
            .is_ok_and(|loaded| loaded.value["a"] == text);
    match is_plain {
        true => text.to_owned(),
        false => format!("\"{}\"", text.replace('\\', r"\\").replace('"', "\\\"")),
    }
}

/// Makes whole numbers of the floats that are whole. PHP writes 1000.0 as `1000`,
/// so a theme sees no difference.
pub(crate) fn join_floats(value: &mut Value) {
    match value {
        Value::Number(number) => {
            if let Some(float) = number.as_f64().filter(|_| number.is_f64())
                && float.fract() == 0.0
                && float.abs() < 1e15
            {
                *value = (float as i64).into();
            }
        }
        Value::Array(list) => list.iter_mut().for_each(join_floats),
        Value::Object(map) => map.values_mut().for_each(join_floats),
        _ => {}
    }
}

/// What `\s` means in a regular expression with the flag `u`.
fn is_wide_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{180e}'
}

/// What it means in one without.
fn is_space(c: char) -> bool {
    c.is_ascii_whitespace() || c == '\u{b}'
}
