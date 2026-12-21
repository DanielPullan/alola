//! The settings block at the top of a page, read as Pico 2.1.4's
//! `parseFileMeta` and `prepareFileContent` do.

use std::path::{Path, PathBuf};

use jiff::tz::TimeZone;
use serde_json::{Map, Number, Value};
use serde_yaml_ng::Value as Yaml;

use crate::config::is_truthy;
use crate::date;
use crate::yaml::{self, BadDate};

/// The largest block read, in bytes. Aliases multiply what a block holds.
const BLOCK_LIMIT: usize = 64 * 1024;
/// The most `[` and `{` in a block. The YAML parser's time grows with the
/// block's size times how deep its brackets go.
const BRACKET_LIMIT: usize = 1000;
/// The most text a block may hold once its aliases are copied out.
const TEXT_LIMIT: usize = 1024 * 1024;

/// A page split into what it says about itself and its text.
#[derive(Debug, PartialEq)]
pub struct ParsedPage {
    /// Registered headers are under their keys. Other names are as written.
    pub meta: Map<String, Value>,
    /// The page without its front matter.
    pub body: String,
    /// Things that are wrong but don't stop the page, each naming the file
    /// and line.
    pub warnings: Vec<String>,
}

/// The settings that change how front matter is read.
#[derive(Debug, Clone)]
pub struct MetaOptions {
    /// Header names and the keys they become, Pico's first, then the theme's.
    pub headers: Vec<(String, String)>,
    /// A `strftime` format for `date_formatted`.
    pub date_format: String,
    /// The zone for dates that name none.
    pub timezone: String,
}

impl Default for MetaOptions {
    fn default() -> Self {
        let headers = [
            ("Title", "title"),
            ("Description", "description"),
            ("Author", "author"),
            ("Date", "date"),
            ("Formatted Date", "date_formatted"),
            ("Time", "time"),
            ("Robots", "robots"),
            ("Template", "template"),
            ("Hidden", "hidden"),
        ];
        MetaOptions {
            headers: headers.map(|(name, key)| (name.into(), key.into())).into(),
            date_format: "%D %T".into(),
            timezone: "UTC".into(),
        }
    }
}

/// Why a page can't be read.
#[derive(Debug, thiserror::Error)]
pub enum ContentError {
    #[error("{file}:{line}: {msg}")]
    Yaml {
        file: PathBuf,
        line: usize,
        msg: String,
    },
    #[error("{file}: unknown timezone \"{name}\"")]
    Timezone { file: PathBuf, name: String },
    #[error("{file}: date_format: {msg}")]
    DateFormat { file: PathBuf, msg: String },
}

/// Splits the text of a page. `file` is only used to name it in errors.
pub fn parse_page(raw: &str, file: &Path, opts: &MetaOptions) -> Result<ParsedPage, ContentError> {
    let zone = date::time_zone(&opts.timezone).ok_or_else(|| ContentError::Timezone {
        file: file.into(),
        name: opts.timezone.clone(),
    })?;
    let (block, body) = split(raw);
    let mut warnings = Vec::new();
    let meta = match block {
        // As in Pico, a page with no block has every key, all empty.
        None => opts
            .headers
            .iter()
            .map(|(_, key)| (key.clone(), "".into()))
            .collect(),
        Some(block) => {
            let mut meta = read_block(block, file, &mut warnings)?;
            rename_headers(&mut meta, &opts.headers);
            let unreadable = fill_dates(&mut meta, &opts.date_format, &zone).map_err(|msg| {
                ContentError::DateFormat {
                    file: file.into(),
                    msg,
                }
            })?;
            if let Some(date) = unreadable {
                let line = date_line(block, &opts.headers);
                warnings.push(unreadable_date(file, line, &date));
            }
            meta
        }
    };
    Ok(ParsedPage {
        meta,
        body: body.into(),
        warnings,
    })
}

fn unreadable_date(file: &Path, line: usize, date: &str) -> String {
    format!("{}:{line}: cannot read the date \"{date}\"", file.display())
}

/// The line of the file which gives the page's date, or 1 if none is found.
fn date_line(block: &str, headers: &[(String, String)]) -> usize {
    let gives_date = |line: &str| {
        let name = line.split_once(':').map_or("", |(name, _)| name);
        let name = name.trim_end().trim_matches(['"', '\'']);
        name == "date" || headers.iter().any(|(n, key)| key == "date" && n == name)
    };
    // The block starts on the second line of the file.
    block.lines().position(gives_date).map_or(1, |at| at + 2)
}

/// The YAML between the delimiters, if any, and the text after them.
///
/// This is Pico's regular expression. A block opens with `---` or `/*` on the
/// first line and closes with the matching line. A closing line straight after
/// the opening one only counts if there is no later one.
fn split(raw: &str) -> (Option<&str>, &str) {
    /// A line without its ending and any blanks before it.
    fn delimiter(line: &str) -> &str {
        let line = match line.strip_suffix('\n') {
            Some(line) => line.strip_suffix('\r').unwrap_or(line),
            None => line,
        };
        line.trim_end_matches([' ', '\t'])
    }

    let none = (None, raw);
    let text = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let mut lines = text.split_inclusive('\n');
    let Some(first) = lines.next().filter(|line| line.ends_with('\n')) else {
        return none;
    };
    let close = match delimiter(first) {
        "---" => "---",
        "/*" => "*/",
        _ => return none,
    };

    let start = first.len();
    let mut at = start;
    let mut at_once = None;
    for line in lines {
        let after = at + line.len();
        if delimiter(line) == close {
            if at > start {
                return (Some(&text[start..at]), &text[after..]);
            }
            at_once = Some(after);
        }
        at = after;
    }
    at_once.map_or(none, |after| (Some(""), &text[after..]))
}

fn read_block(
    block: &str,
    file: &Path,
    warnings: &mut Vec<String>,
) -> Result<Map<String, Value>, ContentError> {
    let error = |line, msg: String| ContentError::Yaml {
        file: file.into(),
        line,
        msg,
    };
    if block.len() > BLOCK_LIMIT {
        return Err(error(1, "front matter is too large".into()));
    }
    if block.bytes().filter(|b| matches!(b, b'[' | b'{')).count() > BRACKET_LIMIT {
        return Err(error(1, "front matter has too many brackets".into()));
    }
    let invalid = |e: serde_yaml_ng::Error| {
        // The block starts on the second line of the file.
        let line = e.location().map_or(1, |at| at.line() + 1);
        error(line, format!("invalid YAML: {}", yaml::message(&e)))
    };
    let (mut yaml, text) = yaml::parse(block).map_err(invalid)?;
    match yaml::number_dates(&text) {
        Some((numbered, bad)) => {
            if numbered != text {
                yaml = serde_yaml_ng::from_str(&numbered).map_err(invalid)?;
            }
            for BadDate { line, text } in bad {
                warnings.push(unreadable_date(file, line + 1, &text));
            }
        }
        None => warnings.push(format!(
            "{}:1: unquoted dates in the front matter are left as text",
            file.display()
        )),
    }

    let mut room = TEXT_LIMIT;
    let value = to_json(yaml, &mut room).map_err(|msg| error(2, msg.into()))?;
    let meta = match value {
        // Pico drops anything PHP counts as false.
        value if !is_truthy(&value) => Map::new(),
        Value::Object(map) => map,
        Value::Array(list) => list
            .into_iter()
            .enumerate()
            .map(|(index, value)| (index.to_string(), value))
            .collect(),
        value => Map::from_iter([("title".to_string(), value)]),
    };
    Ok(meta)
}

/// Turns YAML into the values themes see, keeping the order of keys.
fn to_json(yaml: Yaml, room: &mut usize) -> Result<Value, &'static str> {
    let mut spend = |bytes: usize| {
        *room = room
            .checked_sub(bytes + 1)
            .ok_or("front matter is too large once its aliases are copied out")?;
        Ok::<(), &'static str>(())
    };
    Ok(match yaml {
        Yaml::Null => {
            spend(0)?;
            Value::Null
        }
        Yaml::Bool(b) => {
            spend(0)?;
            b.into()
        }
        Yaml::Number(n) => {
            spend(0)?;
            if let Some(n) = n.as_i64() {
                n.into()
            } else if let Some(n) = n.as_u64() {
                n.into()
            } else {
                n.as_f64()
                    .and_then(Number::from_f64)
                    .map_or(Value::Null, Value::Number)
            }
        }
        Yaml::String(s) => {
            spend(s.len())?;
            s.into()
        }
        Yaml::Sequence(list) => {
            spend(0)?;
            let list = list.into_iter().map(|value| to_json(value, room));
            Value::Array(list.collect::<Result<_, _>>()?)
        }
        Yaml::Mapping(map) => {
            spend(0)?;
            let mut object = Map::new();
            for (key, value) in map {
                let key = match to_json(key, room)? {
                    Value::String(s) => s,
                    Value::Null => String::new(),
                    Value::Bool(b) => b.to_string(),
                    Value::Number(n) => n.to_string(),
                    _ => return Err("a key can't be a list or a map"),
                };
                object.insert(key, to_json(value, room)?);
            }
            Value::Object(object)
        }
        Yaml::Tagged(tagged) => to_json(tagged.value, room)?,
    })
}

/// Moves registered headers to their keys and gives each key a value.
fn rename_headers(meta: &mut Map<String, Value>, headers: &[(String, String)]) {
    for (name, key) in headers {
        if meta.get(name).is_some_and(|value| !value.is_null()) {
            if key != name
                && let Some(value) = meta.shift_remove(name)
            {
                meta.insert(key.clone(), value);
            }
        } else if meta.get(key).is_none_or(Value::is_null) {
            meta.insert(key.clone(), "".into());
        }
    }
}

/// Fills `date`, `time` and `date_formatted` from whichever the page gives.
/// Returns the date if it was needed and could not be read.
fn fill_dates(
    meta: &mut Map<String, Value>,
    format: &str,
    zone: &TimeZone,
) -> Result<Option<String>, String> {
    let mut unreadable = None;
    let mut date = meta.get("date").cloned().unwrap_or_else(|| "".into());
    let mut time = meta.get("time").cloned().unwrap_or_else(|| "".into());

    if is_truthy(&date) || is_truthy(&time) {
        if date.is_i64() || date.is_u64() {
            time = std::mem::replace(&mut date, "".into());
        }
        if !is_truthy(&time) {
            // Like PHP, a time of 0 counts as no time.
            let seconds = date.as_str().and_then(|text| date::parse(text, zone));
            if seconds.is_none() && is_truthy(&date) {
                unreadable = Some(match &date {
                    Value::String(text) => text.clone(),
                    other => other.to_string(),
                });
            }
            time = seconds
                .filter(|&seconds| seconds != 0)
                .map_or_else(|| "".into(), Value::from);
        } else if !is_truthy(&date)
            && let Some(seconds) = unix_time(&time)
            && let Ok(midnight) = date::format("%H:%M:%S", seconds, zone)
        {
            let shape = if midnight == "00:00:00" {
                "%Y-%m-%d"
            } else {
                "%Y-%m-%d %H:%M:%S"
            };
            date = date::format(shape, seconds, zone)?.into();
        }
    } else {
        date = "".into();
        time = "".into();
    }

    if !meta.get("date_formatted").is_some_and(is_truthy) {
        let formatted = match unix_time(&time) {
            // A time too far off to be a date gives nothing.
            Some(seconds) if seconds != 0 && date::in_range(seconds) => {
                date::format(format, seconds, zone)?
            }
            _ => String::new(),
        };
        meta.insert("date_formatted".into(), formatted.into());
    }
    meta.insert("date".into(), date);
    meta.insert("time".into(), time);
    Ok(unreadable)
}

fn unix_time(time: &Value) -> Option<i64> {
    match time {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|n| n as i64)),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}
