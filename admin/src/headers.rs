//! Reads and changes single values in front matter and in settings. All else stays byte
//! for byte: after each change, the text is read again, and only counts if nothing but
//! the wanted value is another one.

use std::ops::Range;

use alola::content::split;
use alola::themes::settings;
use alola::yaml_text;
use serde_json::{Map, Value, json};

/// How far a list or a map is moved in below its name.
const STEP: usize = 4;

/// There is no safe way to change this line, counted from 1.
#[derive(Debug, PartialEq, Eq)]
pub struct Stuck {
    pub line: usize,
}

/// What the page says about itself in the lines that each page can have. The other lines
/// are in `others`.
#[derive(Debug, Default, PartialEq)]
pub struct Fields {
    pub title: String,
    /// As it is written.
    pub date: String,
    pub tags: Vec<String>,
    pub description: String,
    pub image: String,
    pub others: Map<String, Value>,
}

const FIELDS: [&str; 5] = ["Title", "Date", "Tags", "Description", "Image"];

/// Headers that Pico, or a plugin that Alola stands in for, also takes in small letters.
const KNOWN: [&str; 11] = [
    "Title",
    "Date",
    "Tags",
    "Description",
    "Image",
    "Author",
    "Robots",
    "Template",
    "Hidden",
    "Filter",
    "Aliases",
];

/// The names of a header, the one that counts first.
fn spellings(name: &str, also: &[String]) -> Vec<String> {
    let mut names = also.to_vec();
    names.push(name.to_owned());
    if KNOWN.contains(&name) {
        names.push(name.to_lowercase());
    }
    names
}

/// The front matter of a page. Empty if it has none or if that can't be read.
pub fn front_matter(text: &str) -> Map<String, Value> {
    split(text).0.and_then(settings).unwrap_or_default()
}

fn to_text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

pub fn fields(text: &str) -> Fields {
    let mut all = front_matter(text);
    let [title, _, tags, description, image] = FIELDS.map(|name| {
        let found = spellings(name, &[]);
        let found: Vec<_> = found
            .iter()
            .filter_map(|name| all.shift_remove(name))
            .collect();
        let mut found = found.into_iter();
        found.find(|value| !value.is_null()).unwrap_or_default()
    });
    let tags = match &tags {
        Value::Array(tags) => tags.iter().map(to_text).collect(),
        other => {
            let text = to_text(other);
            let tags = text.split(',').map(str::trim);
            let tags = tags.filter(|tag| !tag.is_empty());
            tags.map(str::to_owned).collect()
        }
    };
    Fields {
        title: to_text(&title),
        date: written(text, "Date").unwrap_or_default(),
        tags,
        description: to_text(&description),
        image: to_text(&image),
        others: all,
    }
}

/// A value on one line as it is written, without its quotes and the comment after it.
fn written(text: &str, name: &str) -> Option<String> {
    let block = split(text).0?;
    let entries = entries(block, 0..block.len(), 0);
    let mut names = spellings(name, &[]).into_iter();
    let entry = names.find_map(|name| entries.iter().find(|entry| entry.name == name))?;
    let value = &block[value_of(block, entry)];
    let quoted = ['"', '\''].iter().find_map(|quote| {
        let inside = value.strip_prefix(*quote)?;
        inside.strip_suffix(*quote)
    });
    Some(quoted.unwrap_or(value).to_owned())
}

fn is_field(name: &str) -> bool {
    FIELDS
        .iter()
        .any(|field| spellings(field, &[]).iter().any(|own| own == name))
}

/// The lines at the top of a page that belong to one of `Fields`, and the others with their
/// comments. Each part is as it stands in the text.
fn sorted(block: &str) -> (String, String) {
    let (mut own, mut others) = (String::new(), String::new());
    let mut at = 0;
    for entry in entries(block, 0..block.len(), 0) {
        if is_field(&entry.name) {
            others += &block[at..entry.start];
            own += &block[entry.start..entry.end];
            at = entry.end;
        }
    }
    others += &block[at..];
    (own, others)
}

/// The lines at the top of a page for which there is no place in `Fields`.
pub fn others(text: &str) -> String {
    let others = split(text).0.map_or(String::new(), |block| sorted(block).1);
    others.trim_end_matches(['\r', '\n']).to_owned()
}

/// The page with these lines in place of those of `others`. `None` if they can't be read,
/// or would be more than that.
pub fn set_others(text: &str, new: &str) -> Option<String> {
    let eol = line_end(text);
    let new = new.replace("\r\n", "\n");
    let new = new.trim_end_matches('\n');
    if new == others(text).replace("\r\n", "\n") {
        return Some(text.to_owned());
    }
    let mut lines = new.replace('\n', eol);
    if !lines.trim().is_empty() {
        lines += eol;
    } else {
        lines.clear();
    }
    // With a line of its own, the text has a place for them.
    let mut whole = text.to_owned();
    if split(text).0.is_none() {
        whole = set(text, "Title", &[], Some(&"x".into())).ok()?;
    }
    let (block, body) = split(&whole);
    let block = block?;
    let start = block.as_ptr() as usize - whole.as_ptr() as usize;
    let own = match split(text).0 {
        Some(block) => sorted(block).0,
        None => String::new(),
    };
    let between = if own.is_empty() || own.ends_with('\n') || lines.is_empty() {
        ""
    } else {
        eol
    };
    let yaml = format!("{own}{between}{lines}");
    let after = &whole[start + block.len()..];
    // What was the last line may have been without a line end of its own.
    let after = match yaml.ends_with('\n') || yaml.is_empty() {
        true => after
            .strip_prefix("\r\n")
            .or(after.strip_prefix('\n'))
            .unwrap_or(after),
        false => after,
    };
    let done = format!("{}{yaml}{after}", &whole[..start]);
    let has_field = entries(&lines, 0..lines.len(), 0)
        .iter()
        .any(|entry| is_field(&entry.name));
    let mut wanted = settings(&own)?;
    wanted.extend(settings(&lines)?);
    let is_right = !has_field
        && split(&done).1 == body
        && settings(split(&done).0.unwrap_or("")) == Some(wanted);
    is_right.then_some(done)
}

/// The page with another value for this header. `None` takes it out. A dot in the name goes
/// into a map. `also` has other names that Pico takes for this one, and the one that is
/// there stays.
pub fn set(
    text: &str,
    name: &str,
    also: &[String],
    value: Option<&Value>,
) -> Result<String, Stuck> {
    let stuck = Err(Stuck { line: 1 });
    let is_plain = |c: char| c.is_alphanumeric() || " -_.".contains(c);
    let is_name = name.starts_with(char::is_alphanumeric) && name.chars().all(is_plain);
    if !is_name || name.ends_with([' ', '.']) || name.contains("..") {
        return stuck;
    }
    let (block, body) = split(text);
    let eol = line_end(text);
    let mark = text.len() - text.trim_start_matches('\u{feff}').len();
    // What comes before the YAML, the YAML, and what comes after it.
    let (before, yaml, after) = match block {
        Some(block) => {
            let start = block.as_ptr() as usize - text.as_ptr() as usize;
            let end = start + block.len();
            (text[..start].to_owned(), block, text[end..].to_owned())
        }
        // The two lines are there, with nothing between them.
        None if body.len() < text.len() - mark => {
            let first = text.find('\n').map_or(text.len(), |at| at + 1);
            (text[..first].to_owned(), "", text[first..].to_owned())
        }
        None if value.is_none() => return Ok(text.to_owned()),
        None => (
            format!("{}---{eol}", &text[..mark]),
            "",
            format!("---{eol}{eol}{}", &text[mark..]),
        ),
    };
    let first_line = before.matches('\n').count();
    let below = |stuck: Stuck| Stuck {
        line: stuck.line + first_line,
    };

    let there = settings(yaml).ok_or(Stuck {
        line: first_line + 1,
    })?;
    let is_there = |name: &str| there.get(name).is_some_and(|value| !value.is_null());
    let path: Vec<&str> = match is_there(name) {
        true => vec![name],
        false => name.split('.').collect(),
    };
    let names = spellings(path[0], also);
    let new = match value {
        Some(_) => {
            let counts = names.iter().find(|name| is_there(name));
            let name = counts.unwrap_or(&names[0]);
            let path = [&[name.as_str()], &path[1..]].concat();
            change(yaml, &path, value, eol, true).map_err(below)?
        }
        None => {
            let mut new = yaml.to_owned();
            for name in &names {
                let path = [&[name.as_str()], &path[1..]].concat();
                new = change(&new, &path, None, eol, true).map_err(below)?;
            }
            new
        }
    };
    let after = match new.is_empty() && !yaml.is_empty() {
        true => {
            let rest = after.strip_prefix("\r\n").or(after.strip_prefix('\n'));
            rest.unwrap_or(&after)
        }
        false => &after,
    };
    let new = format!("{before}{new}{after}");
    let body = body.trim_start_matches('\u{feff}');
    match split(&new).1.strip_suffix(body).map(str::trim) {
        Some("") => Ok(new),
        _ => stuck,
    }
}

/// The settings with another value. `path` is the name of one, or the names of maps and a
/// name in the last one. `None` takes it out.
pub fn set_setting(text: &str, path: &[&str], value: Option<&Value>) -> Result<String, Stuck> {
    let start = text.len() - text.trim_start_matches('\u{feff}').len();
    let yaml = change(&text[start..], path, value, line_end(text), false)?;
    Ok(format!("{}{yaml}", &text[..start]))
}

/// The one that the text has already.
fn line_end(text: &str) -> &'static str {
    match text.find('\n') {
        Some(at) if text[..at].ends_with('\r') => "\r\n",
        _ => "\n",
    }
}

/// A name with its value, and all lines that belong to it.
#[derive(Debug, Clone)]
struct Entry {
    name: String,
    start: usize,
    /// After the colon.
    colon: usize,
    /// The end of the first line, without its line end.
    first: usize,
    /// The end of the last line, with its line end.
    end: usize,
}

fn width(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

fn is_item(line: &str) -> bool {
    line == "-" || line.starts_with("- ")
}

/// The lines in `range`, each with its place and without its line end.
fn lines(text: &str, range: Range<usize>) -> impl Iterator<Item = (usize, &str, usize)> {
    let mut at = range.start;
    text[range].split_inclusive('\n').map(move |line| {
        let start = at;
        at += line.len();
        (start, line.trim_end_matches(['\r', '\n']), at)
    })
}

/// The entries that are moved in by `indent`.
fn entries(text: &str, range: Range<usize>, indent: usize) -> Vec<Entry> {
    let mut found: Vec<Entry> = Vec::new();
    for (start, line, end) in lines(text, range) {
        let inner = line.trim_start_matches(' ');
        if inner.trim().is_empty() || inner.starts_with('#') && width(line) <= indent {
            continue;
        }
        let is_name = width(line) == indent && !is_item(inner);
        match is_name.then(|| key(inner)).flatten() {
            Some((name, colon)) => found.push(Entry {
                name,
                start,
                colon: start + indent + colon,
                first: start + line.len(),
                end,
            }),
            None => {
                if let Some(last) = found.last_mut() {
                    last.end = end;
                }
            }
        }
    }
    found
}

/// The name at the start of a line, and the place after its colon.
fn key(line: &str) -> Option<(String, usize)> {
    let ends = |rest: &str| rest.is_empty() || rest.starts_with([' ', '\t']);
    if let Some(quote) = line.chars().next().filter(|c| ['"', '\''].contains(c)) {
        let length = line[1..].find(quote)?;
        let rest = &line[length + 2..];
        let value = rest.trim_start().strip_prefix(':')?;
        return ends(value).then(|| (line[1..=length].to_owned(), line.len() - value.len()));
    }
    let mut colons = line.match_indices(':').map(|(at, _)| at);
    let at = colons.find(|at| ends(&line[at + 1..]))?;
    Some((line[..at].trim_end().to_owned(), at + 1))
}

/// Where the value is in the first line of an entry, without the comment after it.
fn value_of(text: &str, entry: &Entry) -> Range<usize> {
    let value = text[entry.colon..entry.first].trim_start();
    let start = entry.first - value.len();
    if value.is_empty() || value.starts_with('#') {
        return entry.colon..entry.colon;
    }
    let quote = value.chars().next().filter(|c| ['"', '\''].contains(c));
    let quoted = quote.and_then(|quote| {
        let mut is_escaped = false;
        let end = value[1..].char_indices().find(|(_, c)| {
            let is_end = *c == quote && !is_escaped;
            is_escaped = *c == '\\' && quote == '"' && !is_escaped;
            is_end
        })?;
        let length = end.0 + 2;
        let after = value[length..].trim_start();
        (after.is_empty() || after.starts_with('#')).then_some(length)
    });
    let length = quoted.unwrap_or_else(|| {
        let end = value.find(" #").unwrap_or(value.len());
        value[..end].trim_end().len()
    });
    start..start + length
}

/// PHP has one kind of empty list for both, and nothing is as empty.
fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Array(list) => list.is_empty(),
        Value::Object(map) => map.is_empty(),
        _ => false,
    }
}

fn alike(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Object(a), Value::Object(b)) if a.len() == b.len() => {
            let same =
                |(key, value): (&String, _)| b.get(key).is_some_and(|other| alike(value, other));
            a.iter().all(same)
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            a.iter().zip(b).all(|(a, b)| alike(a, b))
        }
        _ => a == b || is_empty(a) && is_empty(b),
    }
}

/// A date without quotes, as `alola post` writes it.
fn is_date(text: &str) -> bool {
    let shape = text.bytes().map(|b| match b.is_ascii_digit() {
        true => b'0',
        false => b,
    });
    shape.eq(*b"0000-00-00")
}

fn find<'a>(map: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(map, |map, name| map.get(name))
}

fn change(
    text: &str,
    path: &[&str],
    value: Option<&Value>,
    eol: &str,
    is_page: bool,
) -> Result<String, Stuck> {
    let before = Value::Object(settings(text).ok_or(Stuck { line: 1 })?);
    let all = entries(text, 0..text.len(), 0);
    let entry = all.iter().find(|entry| entry.name == path[0]);
    let stuck = || Stuck {
        line: entry.map_or(1, |entry| text[..entry.start].matches('\n').count() + 1),
    };
    let old = find(&before, path);

    let is_plain_date = is_page
        && path[0].eq_ignore_ascii_case("date")
        && value.and_then(Value::as_str).is_some_and(is_date)
        && !entry.is_some_and(|entry| text[value_of(text, entry)].starts_with(['"', '\'']));
    // As it is read, which for such a date is a number.
    let read = match value {
        Some(Value::String(date)) if is_plain_date => {
            settings(&format!("a: {date}")).and_then(|all| all.get("a").cloned())
        }
        other => other.cloned(),
    };
    match (&read, old) {
        (Some(new), Some(old)) if alike(new, old) && in_order(new, old) => {
            return Ok(text.to_owned());
        }
        (None, None) => return Ok(text.to_owned()),
        _ => {}
    }
    // The lines of a map that stay keep their form.
    if let (Some(Value::Object(new)), Some(Value::Object(old))) = (&read, old)
        && !new.is_empty()
        && keeps_order(new, old)
    {
        let mut text = text.to_owned();
        let gone = old.keys().filter(|key| !new.contains_key(*key));
        let gone = gone.map(|key| (key, None));
        for (key, value) in gone.chain(new.iter().map(|(key, value)| (key, Some(value)))) {
            let path = [path, &[key.as_str()]].concat();
            text = change(&text, &path, value, eol, is_page)?;
        }
        return Ok(text);
    }

    let mut wanted = before.clone();
    put(&mut wanted, path, read).ok_or_else(stuck)?;
    let writer = Writer { eol, is_plain_date };
    let is_right =
        |new: &String| settings(new).is_some_and(|after| alike(&Value::Object(after), &wanted));
    // A text at the end is read in another way once something follows it.
    let mut ways = [true, false].into_iter().filter_map(|is_at_end| {
        let whole = 0..text.len();
        writer.write(text, whole, 0, (path, value), &before, is_at_end)
    });
    ways.find(is_right).ok_or_else(stuck)
}

/// Whether maps have their names in the same order, which is that of a menu.
fn in_order(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => a.keys().eq(b.keys()),
        _ => true,
    }
}

/// Whether what stays is in the same order, and what is new comes last.
fn keeps_order(new: &Map<String, Value>, old: &Map<String, Value>) -> bool {
    let stay = old.keys().filter(|key| new.contains_key(*key));
    let added = new.keys().filter(|key| !old.contains_key(*key));
    !old.is_empty() && new.keys().eq(stay.chain(added))
}

/// Puts a value into the map, or takes it out. `None` if something else is in the way.
fn put(map: &mut Value, path: &[&str], value: Option<Value>) -> Option<()> {
    let (name, below) = path.split_first()?;
    if is_empty(map) {
        *map = json!({});
    }
    let map = map.as_object_mut()?;
    match value {
        value if !below.is_empty() => {
            return put(map.entry(*name).or_insert(Value::Null), below, value);
        }
        Some(value) => map.insert((*name).to_owned(), value),
        None => map.shift_remove(*name),
    };
    Some(())
}

/// Lines moved in by some blanks, for a name in a map.
fn named(name: &str, indent: usize) -> String {
    format!("{}{}:", " ".repeat(indent), quoted_key(name))
}

struct Writer<'a> {
    eol: &'a str,
    is_plain_date: bool,
}

impl Writer<'_> {
    /// One way to write it. Whether it is right is seen afterwards. `map` is what the
    /// lines in `range` say.
    fn write(
        &self,
        text: &str,
        range: Range<usize>,
        indent: usize,
        (path, value): (&[&str], Option<&Value>),
        map: &Value,
        is_at_end: bool,
    ) -> Option<String> {
        let (name, below) = path.split_first()?;
        let all = entries(text, range.clone(), indent);
        let Some(entry) = all.iter().find(|entry| entry.name == *name) else {
            let mut line = named(name, indent);
            let mut indent = indent;
            for name in below {
                indent += STEP;
                line += &format!("{}{}", self.eol, named(name, indent));
            }
            line += &self.after_colon(value?, true, indent);
            let at = match is_at_end {
                true => range.end,
                false => range.start,
            };
            return Some(self.insert(text, at, &line));
        };
        let inside = map.get(*name).unwrap_or(&Value::Null);
        if below.is_empty() {
            return self.replace(text, entry, indent, value, inside);
        }
        if !value_of(text, entry).is_empty() {
            // All of it is on one line, or somewhere else.
            let mut whole = inside.clone();
            put(&mut whole, below, value.cloned())?;
            return self.replace(text, entry, indent, Some(&whole), inside);
        }
        let start = (entry.first + self.eol.len()).min(entry.end);
        let mut inner = lines(text, start..entry.end).filter(|(_, line, _)| {
            let line = line.trim();
            !line.is_empty() && !line.starts_with('#')
        });
        let inner = inner.next().map(|(_, line, _)| width(line));
        let indent = inner.unwrap_or(indent + STEP);
        self.write(
            text,
            start..entry.end,
            indent,
            (below, value),
            inside,
            is_at_end,
        )
    }

    /// Puts whole lines at the start of a line, or at the end of the text.
    fn insert(&self, text: &str, at: usize, line: &str) -> String {
        let (before, after) = text.split_at(at);
        match before.is_empty() || before.ends_with('\n') {
            true => format!("{before}{line}{}{after}", self.eol),
            false => format!("{before}{}{line}{after}", self.eol),
        }
    }

    fn replace(
        &self,
        text: &str,
        entry: &Entry,
        indent: usize,
        value: Option<&Value>,
        old: &Value,
    ) -> Option<String> {
        let Some(value) = value else {
            let mut new = format!("{}{}", &text[..entry.start], &text[entry.end..]);
            if !text.ends_with('\n') && new.ends_with('\n') {
                let length = new.trim_end_matches('\n').trim_end_matches('\r').len();
                new.truncate(length.max(new.len() - self.eol.len()));
            }
            return Some(new);
        };
        let place = value_of(text, entry);
        let whole = text[..entry.end].trim_end_matches(['\r', '\n']).len();
        let has_mark = text[place.clone()].starts_with(['|', '>', '&', '*', '!']);
        if whole <= entry.first && !has_mark {
            let written = &text[place.clone()];
            if let Some(new) = self.keeps_quotes(value, written) {
                return Some(format!(
                    "{}{new}{}",
                    &text[..place.start],
                    &text[place.end..]
                ));
            }
            let new = self.after_colon(value, place.is_empty(), indent);
            // The blanks before a value that is there stay.
            let new = match place.is_empty() {
                true => &new,
                false => new.strip_prefix(' ')?,
            };
            return Some(format!(
                "{}{new}{}",
                &text[..place.start],
                &text[place.end..]
            ));
        }
        if place.is_empty()
            && let (Value::Array(new), Value::Array(old)) = (value, old)
            && let Some(items) = self.items(text, entry, new, old)
        {
            return Some(items);
        }
        let new = self.after_colon(value, true, indent);
        Some(format!("{}{new}{}", &text[..entry.colon], &text[whole..]))
    }

    /// A list with a line for each item. Those that stay keep their lines and comments.
    fn items(&self, text: &str, entry: &Entry, new: &[Value], old: &[Value]) -> Option<String> {
        let start = entry.first + text[entry.first..entry.end].find('\n')? + 1;
        let mut parts: Vec<Range<usize>> = Vec::new();
        let mut indent = None;
        let mut next = start;
        for (_, line, end) in lines(text, start..entry.end) {
            let inner = line.trim_start_matches(' ');
            if is_item(inner) && indent.is_none_or(|indent| indent == width(line)) {
                indent = Some(width(line));
                parts.push(next..end);
            } else if inner.is_empty() || inner.starts_with('#') {
                // It belongs to the one after it.
                continue;
            } else {
                parts.last_mut()?.end = end;
            }
            next = end;
        }
        if new.is_empty() || parts.len() != old.len() || next != entry.end {
            return None;
        }
        let mut left: Vec<_> = old.iter().zip(&parts).map(Some).collect();
        let mut result = text[..start].to_owned();
        for item in new {
            let same = left.iter_mut().find(|place| {
                place.is_some_and(|(value, _)| alike(value, item) && in_order(value, item))
            });
            match same.and_then(Option::take) {
                Some((_, place)) => result += &text[place.clone()],
                None => result += &format!("{}- {}", " ".repeat(indent?), flow(item)),
            }
            if !result.ends_with('\n') {
                result += self.eol;
            }
        }
        if !text[..entry.end].ends_with('\n') {
            result.truncate(result.len() - self.eol.len());
        }
        Some(result + &text[entry.end..])
    }

    /// The value in the quotes that the old one has.
    fn keeps_quotes(&self, value: &Value, old: &str) -> Option<String> {
        let text = value.as_str()?;
        let quote = old.chars().next().filter(|c| ['"', '\''].contains(c))?;
        let is_simple = !text.contains(['"', '\'', '\\']) && !text.contains(char::is_control);
        is_simple.then(|| format!("{quote}{text}{quote}"))
    }

    /// What follows the colon, with the blank or line end before it.
    fn after_colon(&self, value: &Value, may_have_lines: bool, indent: usize) -> String {
        let is_deep = |item: &Value| item.is_object() || item.is_array();
        match value {
            Value::String(text) if self.is_plain_date => format!(" {text}"),
            Value::String(text) if !text.contains(char::is_control) => {
                format!(" {}", yaml_text(text))
            }
            Value::Array(items) if may_have_lines && items.iter().any(is_deep) => {
                let before = format!("{}{}- ", self.eol, " ".repeat(indent + STEP));
                let items = items.iter().map(|item| before.clone() + &flow(item));
                items.collect()
            }
            other => format!(" {}", flow(other)),
        }
    }
}

fn quoted_key(name: &str) -> String {
    let is_plain = |c: char| c.is_alphanumeric() || " _-.".contains(c);
    match name.starts_with(char::is_alphabetic) && name.chars().all(is_plain) {
        true => name.to_owned(),
        false => quoted(name),
    }
}

fn quoted(text: &str) -> String {
    let mut new = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' => new.extend(['\\', c]),
            '\n' => new += "\\n",
            '\r' => new += "\\r",
            '\t' => new += "\\t",
            c if c.is_ascii_control() => new += &format!("\\x{:02x}", c as u32),
            c => new.push(c),
        }
    }
    new + "\""
}

/// A value on one line, also inside brackets.
fn flow(value: &Value) -> String {
    match value {
        Value::String(text) => {
            let is_plain =
                !text.contains([',', '[', ']', '{', '}']) && !text.contains(char::is_control);
            match is_plain && yaml_text(text) == *text {
                true => text.clone(),
                false => quoted(text),
            }
        }
        Value::Array(items) => {
            let items: Vec<String> = items.iter().map(flow).collect();
            format!("[{}]", items.join(", "))
        }
        Value::Object(map) if map.is_empty() => "{}".into(),
        Value::Object(map) => {
            let all = map.iter();
            let all = all.map(|(key, value)| format!("{}: {}", quoted_key(key), flow(value)));
            format!("{{ {} }}", all.collect::<Vec<_>>().join(", "))
        }
        other => other.to_string(),
    }
}
