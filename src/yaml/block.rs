//! Lists, maps and long texts over several lines, as Symfony's class `Parser`
//! reads them. A block in another one is cut out and read by itself.
//!
//! A port of Symfony YAML 2.8, under the MIT licence in `licences/symfony-yaml.txt`.

use serde_json::{Map, Value};

use super::inline::{Inline, key_text};
use super::{
    BLANKS, Count, Fault, LongText, Put, Shared, check_depth, is_space, is_wide_space, unite,
};

/// A line, without what is before the block it belongs to.
#[derive(Clone, Copy)]
pub(super) struct Line<'a> {
    pub(super) text: &'a str,
    /// Its place in the whole text, from 0.
    pub(super) number: usize,
}

/// A block. `'s` is for the lines left out of those it is in.
pub(super) struct Block<'a, 's> {
    /// The number that Symfony has for the first line. It counts on from there.
    offset: usize,
    lines: Vec<Line<'a>>,
    /// How many lines the whole text has, without what is cut off before it.
    /// `None` for the first text of all, until that is done.
    total: Option<usize>,
    depth: usize,
    /// The number of lines already begun. The last of them is the current one.
    begun: usize,
    /// Symfony's numbers of the comments that were left out of the blocks which
    /// this one is in, the outermost first. In each part they go up.
    left_out: Vec<&'s [usize]>,
    /// Those of the comments left out in this block.
    own_left_out: Vec<usize>,
}

/// The parts of `key: value`.
struct Entry<'a> {
    key: &'a str,
    value: Option<&'a str>,
}

/// The start of a long text, such as `|2-`.
struct Header {
    is_folded: bool,
    /// `+`, `-` or nothing.
    ending: Option<char>,
    indent: usize,
}

impl<'a, 's> Block<'a, 's> {
    pub(super) fn new(
        offset: usize,
        lines: Vec<Line<'a>>,
        total: Option<usize>,
        depth: usize,
        left_out: Vec<&'s [usize]>,
    ) -> Block<'a, 's> {
        Block {
            offset,
            lines,
            total,
            depth,
            begun: 0,
            left_out,
            own_left_out: Vec::new(),
        }
    }

    pub(super) fn parse(mut self, shared: &mut Shared) -> Result<Value, Fault> {
        self.clean_up(shared);
        self.total.get_or_insert(self.lines.len());
        if self.depth == 0 {
            shared.count = Count {
                total: self.total,
                offset: self.offset,
            };
        }
        check_depth(self.depth).map_err(|msg| self.fault(msg))?;
        let mut list = Vec::new();
        let mut map = Map::new();
        let (mut in_list, mut in_map, mut overwrites) = (false, false, false);
        while self.next() {
            if self.is_empty() {
                continue;
            }
            let line = self.text().trim_end_matches(BLANKS);
            if self.text().starts_with('\t') {
                return Err(self.fault("a tab can't be used to indent a line"));
            }
            if let Some(item) = item(line) {
                if in_map {
                    return Err(self.fault("a list item can't be among the entries of a map"));
                }
                in_list = true;
                let value = self.item(item, shared)?;
                list.push(value);
            } else if let Some(entry) = entry(line)
                && (!entry.key.contains(" #") || entry.key.starts_with(['"', '\'']))
            {
                if in_list {
                    return Err(self.fault("an entry of a map can't be among the items of a list"));
                }
                in_map = true;
                self.entry(entry, &mut map, &mut overwrites, shared)?;
            } else {
                if self.text() == "---" {
                    return Err(self.fault("there can only be one YAML document"));
                }
                // Also after a list item, if only blanks follow that Symfony takes for
                // text.
                let is_only = !in_map && self.is_one_line();
                if !is_only {
                    return Err(self.fault(self.unreadable()));
                }
                let (number, depth) = (self.number(), self.depth);
                return Inline::parse(self.lines[0].text, number, depth, shared)
                    .map_err(|msg| self.fault(msg));
            }
        }
        Ok(if in_list {
            Value::Array(list)
        } else if map.is_empty() {
            Value::Null
        } else {
            Value::Object(map)
        })
    }

    fn unreadable(&self) -> &'static str {
        if self.begun == 1 && self.text().starts_with(' ') {
            "the first line can't be indented"
        } else if self.text().starts_with(' ') {
            "this line is indented, but the one it belongs to can't have lines below it"
        } else {
            "this is no `key: value`, no list item and not the only line"
        }
    }

    /// Reads `- …`.
    fn item(&mut self, item: Option<&'a str>, shared: &mut Shared) -> Result<Value, Fault> {
        let spaces = item.map_or(0, |item| item.len() - after_spaces(item).len());
        let mut value = item.map_or("", |item| &item[spaces..]);
        let mut anchor = None;
        if let Some((name, rest)) = anchored(value) {
            (anchor, value) = (Some(name), rest);
        }
        let found = if is_nothing(value) {
            let offset = self.real_number() + 1;
            let lines = self.next_block(None, true)?;
            self.inner(offset, lines, shared)?
        } else if entry(value.trim_end_matches(BLANKS)).is_some() {
            // `- key: value`, where more entries can follow.
            let mut lines = vec![Line {
                text: value,
                number: self.number(),
            }];
            if self.is_next_indented() {
                let block = self.next_block(Some(self.indent() + spaces + 1), false)?;
                let number = self.number();
                let nothing = || vec![Line { text: "", number }];
                lines.extend(block.unwrap_or_else(nothing));
            }
            // Symfony only counts now.
            self.inner(self.real_number(), Some(lines), shared)?
        } else {
            self.value(value, shared)?
        };
        if let Some(name) = anchor {
            shared.keep(name, &found).map_err(|msg| self.fault(msg))?;
        }
        Ok(found)
    }

    /// Reads `key: …` into `map`.
    fn entry(
        &mut self,
        entry: Entry<'a>,
        map: &mut Map<String, Value>,
        overwrites: &mut bool,
        shared: &mut Shared,
    ) -> Result<(), Fault> {
        let line = self.number();
        let key = Inline::key(entry.key, line, shared).map_err(|msg| self.fault(msg))?;
        let key = key_text(&key);
        let mut value = entry.value;
        let mut anchor = None;
        let is_merge = key == "<<";
        if let Some((name, rest)) = value.and_then(anchored) {
            (anchor, value) = (Some(name), Some(rest));
        } else if is_merge {
            *overwrites = true;
            return self.merge(value, map, shared);
        }

        let has_nothing = value.is_none_or(is_nothing);
        let found = if !has_nothing && !is_merge {
            self.value(value.unwrap_or_default(), shared)?
        } else if !self.is_next_indented() && !self.is_next_item() {
            Value::Null
        } else {
            let offset = self.real_number() + 1;
            let lines = self.next_block(None, false)?;
            let found = self.inner(offset, lines, shared)?;
            if is_merge {
                let anchor = anchor.unwrap_or_default();
                let kept = shared.keep(anchor, &found);
                let united = kept.and_then(|()| unite(map, found));
                return united.map_err(|msg| self.fault(msg));
            }
            found
        };
        let rule = Put {
            overwrites: *overwrites,
            line,
        };
        shared.put(map, (key.clone(), found), rule);
        if let Some(name) = anchor.filter(|_| !is_merge) {
            shared
                .keep(name, &map[&key])
                .map_err(|msg| self.fault(msg))?;
        }
        Ok(())
    }

    /// Reads `<<: …`.
    fn merge(
        &mut self,
        value: Option<&'a str>,
        map: &mut Map<String, Value>,
        shared: &mut Shared,
    ) -> Result<(), Fault> {
        const NO_MAP: &str = "\"<<\" needs a map or a list of maps";
        if let Some(name) = value.and_then(|value| value.strip_prefix('*')) {
            let found = shared.alias(name, self.depth);
            let united = found.and_then(|found| unite(map, found));
            return united.map_err(|msg| self.fault(msg));
        }
        let number = self.number();
        let lines = match value.filter(|value| !value.is_empty()) {
            Some(text) => Some(vec![Line { text, number }]),
            None => self.next_block(None, false)?,
        };
        // Symfony only counts now.
        let found = self.inner(self.real_number() + 1, lines, shared)?;
        let has_first = match &found {
            Value::Array(list) => !list.is_empty(),
            Value::Object(map) => map.get("0").is_some_and(|first| !first.is_null()),
            _ => return Err(self.fault(NO_MAP)),
        };
        let maps = match found {
            Value::Array(list) if has_first && !list[0].is_null() => list,
            Value::Object(map) if has_first => map.into_iter().map(|(_, value)| value).collect(),
            other => vec![other],
        };
        for other in maps {
            unite(map, other).map_err(|msg| self.fault(msg))?;
        }
        Ok(())
    }

    /// Reads a block inside this one. If there is none, it is null.
    fn inner(
        &self,
        offset: usize,
        lines: Option<Vec<Line<'a>>>,
        shared: &mut Shared,
    ) -> Result<Value, Fault> {
        let number = self.number();
        let lines = lines.unwrap_or_else(|| vec![Line { text: "", number }]);
        let from = self.own_left_out.partition_point(|line| *line < offset);
        let mut left_out = self.left_out.clone();
        left_out.push(&self.own_left_out[from..]);
        Block::new(offset, lines, self.total, self.depth + 1, left_out).parse(shared)
    }

    /// Reads what is after `key: ` or `- `.
    fn value(&mut self, value: &str, shared: &mut Shared) -> Result<Value, Fault> {
        if let Some(name) = value.strip_prefix('*') {
            let name = alias_name(name);
            return shared
                .alias(name, self.depth)
                .map_err(|msg| self.fault(msg));
        }
        if let Some(header) = Header::read(value) {
            return Ok(self.long_text(&header, shared).into());
        }
        let (number, depth) = (self.number(), self.depth);
        Inline::parse(value, number, depth, shared).map_err(|msg| self.fault(msg))
    }

    /// Reads the lines after `|` or `>`.
    fn long_text(&mut self, header: &Header, shared: &mut Shared) -> String {
        let line = self.number();
        let mut has_line = self.next();
        if !has_line {
            return String::new();
        }
        let mut lines: Vec<&str> = Vec::new();
        while has_line && self.is_blank() {
            has_line = self.next();
            if has_line {
                lines.push("");
            }
        }
        let indent = match header.indent {
            0 => self.indent(),
            indent => indent,
        };
        if indent > 0 {
            while has_line && (self.is_blank() || self.indent() >= indent) {
                lines.push(self.text().get(indent..).unwrap_or(""));
                has_line = self.next();
            }
        } else if has_line {
            lines.push("");
        }
        if has_line {
            lines.push("");
            self.back();
            return header.join(&lines);
        }
        let bare = header.join(&lines);
        lines.push("");
        let ended = header.join(&lines);
        let at = self.offset + self.begun;
        let is_ended = self.total.is_some_and(|total| at < total);
        if ended != bare {
            shared.note_end(LongText { line, at }, is_ended);
        }
        if is_ended { ended } else { bare }
    }

    /// Cuts out the lines which belong to the current one.
    fn next_block(
        &mut self,
        indent: Option<usize>,
        in_list: bool,
    ) -> Result<Option<Vec<Line<'a>>>, Fault> {
        const BAD: &str = "this line is indented less than the first one it belongs to";
        let outer = self.indent();
        // How far the lines are indented that start a long text.
        let mut texts = Vec::new();
        if has_header(self.text()) {
            texts.push(outer);
        }
        if !self.next() {
            return Ok(None);
        }
        let indent = match indent {
            Some(indent) => indent,
            None => {
                let indent = self.indent();
                if !self.is_empty() && indent == 0 && !self.is_item() {
                    return Err(self.fault("this line has to be indented"));
                }
                indent
            }
        };
        let current = |block: &Self| Line {
            text: block.text().get(indent..).unwrap_or(""),
            number: block.number(),
        };
        if self.indent() < indent {
            self.back();
            return Ok(None);
        }
        let mut lines = vec![current(self)];
        if in_list && outer == indent && lines[0].text.starts_with('-') {
            self.back();
            return Ok(None);
        }
        let is_list = self.is_item();
        if texts.is_empty() && has_header(self.text()) {
            texts.push(self.indent());
        }
        let mut before = self.indent();
        while self.next() {
            let now = self.indent();
            if now < before && !self.text().trim_matches(BLANKS).is_empty() {
                texts.retain(|text| *text < now);
            }
            if texts.is_empty() && !self.is_comment() && has_header(self.text()) {
                texts.push(now);
            }
            before = now;
            if is_list && !self.is_empty() && !self.is_item() && now == indent {
                self.back();
                break;
            }
            if self.is_blank() {
                lines.push(current(self));
            } else if texts.is_empty() && self.is_comment() {
                self.own_left_out.push(self.real_number());
            } else if now >= indent {
                lines.push(current(self));
            } else if now == 0 {
                self.back();
                break;
            } else {
                return Err(self.fault(BAD));
            }
        }
        Ok(Some(lines))
    }

    /// Takes away what can be before and after a document.
    fn clean_up(&mut self, shared: &mut Shared) {
        let is_version = |line: &str| {
            line.strip_prefix("%YAML")
                .and_then(|rest| rest.strip_prefix([':', ' ']))
                .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit() || c == '.'))
        };
        let last = self.lines.len() - 1;
        let mut first = 0;
        if first < last && is_version(self.lines[first].text) {
            first += 1;
        }
        while first < last && self.lines[first].text.starts_with('#') {
            first += 1;
        }
        let mut has_marker = false;
        if first < last
            && let Some(rest) = self.lines[first].text.strip_prefix("---")
        {
            has_marker = true;
            if !is_nothing(rest) {
                let msg = "what follows `---` on its line is left out, as in Pico".into();
                shared.warn(self.lines[first].number, msg);
            }
            first += 1;
        }
        self.lines.drain(..first);
        self.offset += first;
        if has_marker {
            // It can be the end of a text as well.
            let end = self.lines.iter().rposition(|line| {
                let text = line.text.trim_end_matches(is_space);
                !text.is_empty()
            });
            if let Some(end) = end
                && let text = self.lines[end].text
                && let Some(kept) = text.trim_end_matches(is_space).strip_suffix("...")
            {
                if !kept.is_empty() {
                    let msg = "the `...` at the end is left out, as in Pico".into();
                    shared.warn(self.lines[end].number, msg);
                }
                self.lines.truncate(end + 1);
                self.lines[end].text = kept;
            }
        }
    }

    /// Whether there is nothing but the first line.
    fn is_one_line(&self) -> bool {
        let is_blank = |line: &Line| line.text.trim_matches(BLANKS).is_empty();
        let first = self.lines[0].text;
        first == first.trim_matches(BLANKS) && self.lines[1..].iter().all(is_blank)
    }

    fn next(&mut self) -> bool {
        let has_line = self.begun < self.lines.len();
        self.begun += usize::from(has_line);
        has_line
    }

    fn back(&mut self) {
        if self.begun > 1 {
            self.begun -= 1;
        }
    }

    fn line(&self) -> Line<'a> {
        self.lines[self.begun.saturating_sub(1)]
    }

    fn text(&self) -> &'a str {
        self.line().text
    }

    /// The place of the current line in the whole text.
    fn number(&self) -> usize {
        self.line().number
    }

    /// Symfony's `getRealCurrentLineNb`: its number of the current line, with the
    /// comments that were left out before the block was cut out.
    fn real_number(&self) -> usize {
        let mut number = self.offset + self.begun.saturating_sub(1);
        for part in &self.left_out {
            // Each comment moves the number on by one, up to the first that comes
            // after it. As they go up, so does how far each is past its place.
            let (mut low, mut high) = (0, part.len());
            while low < high {
                let at = (low + high) / 2;
                if part[at] > number + at {
                    high = at;
                } else {
                    low = at + 1;
                }
            }
            number += low;
            if low < part.len() {
                break;
            }
        }
        number
    }

    fn fault(&self, msg: impl Into<String>) -> Fault {
        Fault {
            line: self.number() + 1,
            msg: msg.into(),
        }
    }

    fn indent(&self) -> usize {
        self.text().len() - self.text().trim_start_matches(' ').len()
    }

    fn is_blank(&self) -> bool {
        self.text().trim_start_matches(' ').is_empty()
    }

    fn is_comment(&self) -> bool {
        self.text().trim_start_matches(' ').starts_with('#')
    }

    fn is_empty(&self) -> bool {
        self.is_blank() || self.is_comment()
    }

    /// Whether the current line is an item that isn't indented.
    fn is_item(&self) -> bool {
        self.text().trim_end_matches(BLANKS) == "-" || self.text().starts_with("- ")
    }

    /// Looks at the next line which isn't empty. Those before it are skipped.
    fn look_ahead(&mut self, is_it: impl Fn(&Self) -> bool) -> bool {
        let mut has_line = self.next();
        while has_line && self.is_empty() {
            has_line = self.next();
        }
        if !has_line {
            return false;
        }
        let answer = is_it(self);
        self.back();
        answer
    }

    fn is_next_indented(&mut self) -> bool {
        let indent = self.indent();
        self.look_ahead(|block| block.indent() > indent)
    }

    fn is_next_item(&mut self) -> bool {
        let indent = self.indent();
        self.look_ahead(|block| block.indent() == indent && block.is_item())
    }
}

/// What follows the `-` of a list item, with the space before it.
fn item(line: &str) -> Option<Option<&str>> {
    let rest = line.strip_prefix('-')?;
    if rest.is_empty() {
        return Some(None);
    }
    starts_value(rest).then_some(Some(rest))
}

/// Whether a text is a space and then something. That can be a space too.
fn starts_value(text: &str) -> bool {
    text.starts_with(is_wide_space) && text.chars().nth(1).is_some()
}

/// The value after its spaces. If there are only spaces, it is the last of them.
fn after_spaces(text: &str) -> &str {
    match text.trim_start_matches(is_wide_space) {
        "" => {
            let last = text.char_indices().next_back();
            last.map_or("", |(at, _)| &text[at..])
        }
        value => value,
    }
}

/// Takes `key: value` apart.
fn entry(line: &str) -> Option<Entry<'_>> {
    let first = line.chars().next()?;
    let ends_key = |rest: &str| rest.is_empty() || starts_value(rest);
    let (key, rest) = match first {
        '"' | '\'' => {
            let (key, rest) = line.split_at(super::inline::quoted_length(line)?);
            let rest = rest.trim_start_matches(' ').strip_prefix(':')?;
            (key, Some(rest).filter(|rest| ends_key(rest))?)
        }
        ' ' | '[' | '{' => return None,
        _ => {
            let mut colons = line.match_indices(':').map(|(at, _)| at);
            let is_end = |at: &usize| *at >= first.len_utf8() && ends_key(&line[at + 1..]);
            let colon = colons.find(is_end)?;
            let key = line[..colon].trim_end_matches(' ');
            (key, &line[colon + 1..])
        }
    };
    let value = after_spaces(rest);
    Some(Entry {
        key,
        value: Some(value).filter(|value| !value.is_empty()),
    })
}

/// Takes `&name value` apart.
fn anchored(value: &str) -> Option<(&str, &str)> {
    let rest = value.strip_prefix('&')?;
    let (name, rest) = rest.split_at(rest.find(' ').unwrap_or(rest.len()));
    (!name.is_empty()).then(|| (name, rest.trim_start_matches(' ')))
}

/// The name in `name #comment`. Symfony takes the character before the `#` for a
/// space.
pub(super) fn alias_name(text: &str) -> &str {
    match text.find('#') {
        Some(hash) => text.get(..hash.saturating_sub(1)).unwrap_or(text),
        None => text,
    }
}

/// Whether a value starts on the next line, or is a comment.
fn is_nothing(value: &str) -> bool {
    let value = value.trim_start_matches(' ');
    value.is_empty() || value.starts_with('#')
}

/// Whether a line ends like one that starts a long text.
fn has_header(line: &str) -> bool {
    let mut starts = line.match_indices(['|', '>']);
    starts.any(|(at, _)| Header::read(&line[at..]).is_some())
}

impl Header {
    /// Makes the text out of its lines.
    fn join(&self, lines: &[&str]) -> String {
        let mut text = if self.is_folded {
            fold(lines)
        } else {
            lines.join("\n")
        };
        if self.ending != Some('+') {
            let end = text.trim_end_matches('\n').len();
            let has_end = end < text.len();
            text.truncate(end);
            if has_end && self.ending.is_none() {
                text.push('\n');
            }
        }
        text
    }

    fn read(text: &str) -> Option<Header> {
        let rest = text.strip_prefix(['|', '>'])?;
        let is_sign = |c: char| c == '+' || c == '-';
        let before = rest.chars().next().filter(|c| is_sign(*c));
        let rest = rest.strip_prefix(is_sign).unwrap_or(rest);
        let after_digits = rest.trim_start_matches(|c: char| c.is_ascii_digit());
        let digits = &rest[..rest.len() - after_digits.len()];
        let mut rest = after_digits;
        let mut ending = before;
        if before.is_none() && !digits.is_empty() {
            ending = rest.chars().next().filter(|c| is_sign(*c));
            rest = rest.strip_prefix(is_sign).unwrap_or(rest);
        }
        let comment = rest.trim_start_matches(' ');
        let has_comment = comment.len() < rest.len() && comment.starts_with('#');
        (rest.is_empty() || has_comment).then(|| Header {
            is_folded: text.starts_with('>'),
            ending,
            indent: if digits.is_empty() {
                0
            } else {
                digits.parse().unwrap_or(usize::MAX)
            },
        })
    }
}

/// Puts the lines after `>` together.
fn fold(lines: &[&str]) -> String {
    let mut text = String::new();
    let (mut was_indented, mut was_blank) = (false, false);
    for (at, line) in lines.iter().enumerate() {
        let is_indented = line.starts_with(' ');
        if line.is_empty() || is_indented || was_indented {
            text.push('\n');
        } else if !was_blank && at > 0 {
            text.push(' ');
        }
        text += line;
        was_indented = is_indented;
        was_blank = line.is_empty();
    }
    text
}
