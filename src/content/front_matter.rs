//! The settings block at the top of a page, read as Pico 2.1.4's
//! `parseFileMeta` and `prepareFileContent` do.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::{Map, Value};

use crate::config::is_truthy;
use crate::date::{self, Basis};
use crate::php;
use crate::real_path::shown;
use crate::yaml::{self, Count, Ends};

/// The largest block read, in bytes.
const BLOCK_LIMIT: usize = 64 * 1024;

/// The largest page file read, in bytes. Making the HTML of a page can take
/// hundreds of times as much memory.
pub(super) const PAGE_LIMIT: u64 = 4 * 1024 * 1024;

/// A page split into what it says about itself and its text.
#[derive(Debug, PartialEq)]
pub struct ParsedPage {
    /// Registered headers are under their keys. Other names are as written.
    pub meta: Map<String, Value>,
    /// The page without its front matter.
    pub body: String,
    /// Keys of registered headers which only have a value because of
    /// `MetaOptions::lower_names`.
    pub filled: Vec<String>,
    /// Things that are wrong but don't stop the page, each naming the file
    /// and line.
    pub warnings: Vec<String>,
    /// Whether the page's date moves with the clock.
    pub(crate) basis: Basis,
}

/// What Pico's YAML parser counts on a page. `line_ends` says why it matters.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Counted {
    /// How many lines it leaves out at the start.
    pub(super) left_out: usize,
    /// The lines of the first file, which is this page if there are no settings.
    /// `None` if the page has nothing to read.
    pub(super) total: Option<usize>,
    /// Their lines are those in the file.
    pub(super) ends: Ends,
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
    /// Whether every name is there in lower case as well, as themes made for
    /// Pico 1.0 and before need it.
    pub lower_names: bool,
    /// The present, in Unix time, for dates such as `7 July`. If it isn't
    /// given, the clock says it.
    pub now: Option<i64>,
    /// How far Pico's YAML parser has counted when it comes to the page. Pico
    /// also counts on from one page to the next, so the answer could hang on
    /// which page was asked for. Here each page is read as when it is shown.
    pub count: Count,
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
            lower_names: false,
            now: None,
            count: Count::default(),
        }
    }
}

/// Why a page can't be read.
#[derive(Debug, thiserror::Error)]
pub enum ContentError {
    #[error("{}:{line}: {msg}", shown(.file))]
    Yaml {
        file: PathBuf,
        line: usize,
        msg: String,
    },
    #[error("{}: unknown timezone \"{name}\"", shown(.file))]
    Timezone { file: PathBuf, name: String },
    #[error("{}: date_format: {msg}", shown(.file))]
    DateFormat { file: PathBuf, msg: String },
    #[error("{}: cannot read the file: {source}", shown(.file))]
    Read {
        file: PathBuf,
        source: std::io::Error,
    },
    #[error(
        "{}: the file is too large: it has {size} bytes, and the limit is {} MiB",
        shown(.file),
        PAGE_LIMIT / 1024 / 1024
    )]
    TooLarge { file: PathBuf, size: u64 },
    #[error("{}:{line}: the text is not valid UTF-8", shown(.file))]
    NotUtf8 { file: PathBuf, line: usize },
}

/// Splits the text of a page. `file` is only used to name it in errors.
pub fn parse_page(raw: &str, file: &Path, opts: &MetaOptions) -> Result<ParsedPage, ContentError> {
    parse_counted(raw, file, opts, &mut Counted::default())
}

/// The same. `counted` is filled in for a page with an error too.
pub(super) fn parse_counted(
    raw: &str,
    file: &Path,
    opts: &MetaOptions,
    counted: &mut Counted,
) -> Result<ParsedPage, ContentError> {
    let zone = date::time_zone(&opts.timezone).ok_or_else(|| ContentError::Timezone {
        file: file.into(),
        name: opts.timezone.clone(),
    })?;
    let (block, body) = split(raw);
    let mut warnings = Vec::new();
    let mut filled = Vec::new();
    let mut basis = Basis::Fixed;
    let meta = match block {
        // As in Pico, a page with no block has every key, all empty.
        None => opts
            .headers
            .iter()
            .map(|(_, key)| (key.clone(), "".into()))
            .collect(),
        Some(block) => {
            let mut meta = read_block(block, file, opts.count, counted, &mut warnings)?;
            rename_headers(&mut meta, &opts.headers);
            let now = opts.now.and_then(|now| Timestamp::from_second(now).ok());
            let now = now.unwrap_or_else(Timestamp::now);
            let found = fill_dates(&mut meta, &opts.date_format, &zone, now).map_err(|msg| {
                ContentError::DateFormat {
                    file: file.into(),
                    msg,
                }
            })?;
            if let Some(warning) = date_warning(&found) {
                let line = date_line(block, &opts.headers);
                warnings.push(format!("{}:{line}: {warning}", shown(file)));
            }
            basis = found.basis.unwrap_or(Basis::Fixed);
            meta.values_mut().for_each(yaml::join_floats);
            if opts.lower_names {
                for (name, key) in lower_names(&mut meta, &opts.headers) {
                    if ["hidden", "time"].contains(&&*key) && is_truthy(&meta[&key]) {
                        let line = line_of(block, |other| other == name);
                        warnings.push(moves_page(file, line, &name, &key));
                    }
                    filled.push(key);
                }
            }
            meta
        }
    };
    Ok(ParsedPage {
        meta,
        body: body.into(),
        filled,
        warnings,
        basis,
    })
}

/// A date that had to be read.
struct ReadDate {
    text: String,
    /// `None` if it can't be read, or if nothing had to be.
    basis: Option<Basis>,
}

/// What is wrong with the date of a page. The time it is read as isn't in the
/// text, as then the warning would be another one each time.
fn date_warning(date: &ReadDate) -> Option<String> {
    let text = &date.text;
    let often = match date.basis {
        None if text.is_empty() => return None,
        None => return Some(format!("cannot read the date \"{text}\"")),
        Some(Basis::Fixed) => return None,
        Some(Basis::Today) => "",
        Some(Basis::Now) => ", which Alola works out once a minute",
    };
    // The comma in `7 July, 2016` makes PHP take the year for a time.
    let (utc, start) = (TimeZone::UTC, Timestamp::UNIX_EPOCH);
    let meant = date::strtotime(&text.replace(',', " "), &utc, start)
        .filter(|found| found.basis == Basis::Fixed && found.zone.is_none())
        .and_then(|found| date::format("%Y-%m-%d", found.seconds, &utc).ok())
        .unwrap_or_else(|| "2020-01-31 or 2020-01-31 10:30".into());
    Some(format!(
        "to Pico the date \"{text}\" is another day: PHP counts it from the present, so it moves \
         with the clock{often} (hint: write it like {meant})"
    ))
}

/// The line of the file which gives the page's date, or 1 if none is found.
fn date_line(block: &str, headers: &[(String, String)]) -> usize {
    line_of(block, |name| {
        name == "date" || headers.iter().any(|(n, key)| key == "date" && n == name)
    })
}

/// The first line of the file which gives a value to such a name, or 1.
fn line_of(block: &str, is_it: impl Fn(&str) -> bool) -> usize {
    let gives_value = |line: &str| {
        let name = line.split_once(':').map_or("", |(name, _)| name);
        is_it(name.trim_end().trim_matches(['"', '\'']))
    };
    // The block starts on the second line of the file.
    block.lines().position(gives_value).map_or(1, |at| at + 2)
}

/// The warning for a header that Pico only finds in the page being shown. It
/// then sorts the pages with it, so their order depends on the request.
fn moves_page(file: &Path, line: usize, name: &str, key: &str) -> String {
    format!(
        "{}:{line}: with this theme \"{name}\" only counts while the page itself is shown. Pico may \
         then also give the page another place among the others, and Alola doesn't (hint: write \
         \"{key}\", which always counts)",
        shown(file)
    )
}

/// The YAML between the delimiters, if any, and the text after them.
///
/// This is Pico's regular expression. A block opens with `---` or `/*` on the
/// first line and closes with the matching line. A closing line straight after
/// the opening one only counts if there is no later one, and then there is no
/// YAML. The YAML comes without its last line end.
pub(super) fn split(raw: &str) -> (Option<&str>, &str) {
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
                let block = &text[start..at - 1];
                let block = block.strip_suffix('\r').unwrap_or(block);
                return (Some(block), &text[after..]);
            }
            at_once = Some(after);
        }
        at = after;
    }
    at_once.map_or(none, |after| (None, &text[after..]))
}

fn read_block(
    block: &str,
    file: &Path,
    before: Count,
    counted: &mut Counted,
    warnings: &mut Vec<String>,
) -> Result<Map<String, Value>, ContentError> {
    let mut count = before;
    let loaded = yaml::parse(block, BLOCK_LIMIT, &mut count);
    counted.left_out = count.left_out_since(before);
    counted.total = count.total();
    // The block starts on the second line of the file.
    let loaded = loaded.map_err(|fault| ContentError::Yaml {
        file: file.into(),
        line: fault.line + 1,
        msg: format!("invalid YAML: {}", fault.msg),
    })?;
    counted.ends = loaded.ends;
    let Ends { ended, bare } = &mut counted.ends;
    for text in ended.iter_mut().chain(bare) {
        text.line += 2;
    }
    for warning in loaded.warnings {
        warnings.push(format!("{}:{}", shown(file), warning.at(1)));
    }

    let meta = match loaded.value {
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

/// Gives every name in lower case as well, as `lowerFileMeta` in Pico's plugin
/// PicoDeprecated does. A name which is a registered header in other letters
/// gives its value to that header. What already has a value keeps it.
///
/// Returns the names that gave a value to a header, with the key of the header.
fn lower_names(
    meta: &mut Map<String, Value>,
    headers: &[(String, String)],
) -> Vec<(String, String)> {
    let is_empty = |value: &Value| value.as_str() == Some("");
    let keys: HashSet<&str> = headers.iter().map(|(_, key)| key.as_str()).collect();
    // Of two headers which only differ in this, the last one counts.
    let lowered: HashMap<String, &str> = headers
        .iter()
        .map(|(name, key)| (name.to_ascii_lowercase(), key.as_str()))
        .collect();
    let others: Vec<String> = meta
        .keys()
        .filter(|name| !keys.contains(name.as_str()))
        .cloned()
        .collect();
    let mut filled = Vec::new();
    for name in others {
        // As in PHP, only the letters A to Z change.
        let lower = name.to_ascii_lowercase();
        let (target, is_free) = match lowered.get(&lower) {
            Some(key) => ((*key).to_owned(), meta.get(*key).is_some_and(is_empty)),
            None => {
                let there = meta.get(&lower);
                let is_free = there.is_none_or(|value| value.is_null() || is_empty(value));
                (lower.clone(), is_free && lower != name)
            }
        };
        if is_free && let Some(value) = meta.get(&name).cloned() {
            if keys.contains(target.as_str()) {
                filled.push((name, target.clone()));
            }
            meta.insert(target, value);
        }
    }
    filled
}

/// Fills `date`, `time` and `date_formatted` from whichever the page gives.
fn fill_dates(
    meta: &mut Map<String, Value>,
    format: &str,
    zone: &TimeZone,
    now: Timestamp,
) -> Result<ReadDate, String> {
    let mut read = ReadDate {
        text: String::new(),
        basis: None,
    };
    let mut date = meta.get("date").cloned().unwrap_or_else(|| "".into());
    let mut time = meta.get("time").cloned().unwrap_or_else(|| "".into());

    if is_truthy(&date) || is_truthy(&time) {
        if date.is_i64() || date.is_u64() {
            time = std::mem::replace(&mut date, "".into());
        }
        if !is_truthy(&time) {
            // Like PHP, a time of 0 counts as no time.
            let found = php::to_text(&date).and_then(|text| date::strtotime(&text, zone, now));
            if is_truthy(&date) {
                read.basis = found.as_ref().map(|found| found.basis);
                read.text = match &date {
                    Value::String(text) => text.clone(),
                    other => php::to_text(other).unwrap_or_default(),
                };
            }
            let seconds = found.map(|found| found.seconds);
            time = seconds
                .filter(|&seconds| seconds != 0)
                .map_or_else(|| "".into(), Value::from);
        } else if !is_truthy(&date)
            && let Some(seconds) = unix_time(&time)
            && let Ok(midnight) = date::format("%H:%M:%S", seconds, zone)
        {
            let hour = if midnight == "00:00:00" {
                ""
            } else {
                " %H:%M:%S"
            };
            // PHP's `date` writes years with four digits, also those before 0.
            let year = date::year(seconds, zone)?;
            let sign = if year < 0 { "-" } else { "" };
            let shape = format!("{sign}{:04}-%m-%d{hour}", year.unsigned_abs());
            date = date::format(&shape, seconds, zone)?.into();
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
    Ok(read)
}

/// A `time` value as a number, if it is one.
pub(super) fn unix_time(time: &Value) -> Option<i64> {
    match time {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|n| n as i64)),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}
