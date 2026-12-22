//! YAML as Pico reads it, for settings and front matter.
//!
//! Pico uses Symfony YAML 2.8, which goes its own way: it takes several texts
//! that are errors in real YAML, refuses others that are none, and has its own
//! rules for numbers and dates. So this takes the text apart just as that does,
//! function by function: `Block` is its class `Parser`, and `inline` holds its
//! classes `Inline` and `Unescaper`. Odd steps are Symfony's, unless it says
//! otherwise. Symfony YAML is by Fabien Potencier and under the MIT licence, which
//! is in `corpus/yaml/LICENSE-symfony-yaml.txt`.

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
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines = text.split('\n').enumerate();
    let lines = lines.map(|(number, text)| Line { text, number });
    let mut shared = Shared::default();
    let value = Block::new(0, lines.collect(), None, 0).parse(&mut shared)?;
    Ok(Loaded {
        value,
        warnings: shared.warnings,
    })
}

/// What all parts of a text share.
#[derive(Default)]
struct Shared {
    /// What has an anchor, by the name of that.
    anchors: HashMap<String, Anchored>,
    /// How much was copied.
    copied: usize,
    warnings: Vec<Fault>,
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
        self.warnings.push(Fault { line, msg });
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

/// What `\s` in a regular expression means.
fn is_space(c: char) -> bool {
    c.is_ascii_whitespace() || c == '\u{b}'
}
