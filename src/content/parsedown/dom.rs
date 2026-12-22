//! What PHP's `DOMDocument` makes of a piece of HTML, for `processTag` of
//! Parsedown Extra.
//!
//! This follows the HTML parser of libxml2 2.9.10, which knows HTML 4 and mends
//! in its own ways what isn't right. It goes only as far as Parsedown Extra can
//! reach. `Html::mended` says where something had to be mended.
//!
//! `processTag` prints each element inside of the first one, and reads that again.
//! This gives what the first reading gave, but for one thing: libxml2 prints an
//! empty `li` without its end tag. Read again, it takes in what comes after it. So
//! all is done in one go here, and `Open::late_item` stands for such an element.

use std::collections::HashSet;
use std::fmt::Write;

use super::blocks::TEXT_LEVEL_ELEMENTS;
use super::entities::ENTITIES;
use super::{Parser, Refused, escape};

const MENDED: &str = "the HTML from here on isn't in order, such as an element without its end \
     tag. Pico mends it in its own way, and the page may differ from Pico's";

/// More elements than this in each other end the document.
const DEPTH: usize = 255;

/// The longest name. The rest of a longer one is read as something else.
const NAME_LENGTH: usize = 100;

/// Elements without an end tag, as far as libxml2 knows them.
const VOID: &[&str] = &[
    "area", "base", "basefont", "br", "col", "frame", "hr", "img", "input", "isindex", "link",
    "meta", "param",
];

/// These are left out, as a document has them already. Pico has no page for some of
/// the texts with them, so they always give a warning.
const ONLY_ONCE: &[&str] = &["html", "head", "body"];

/// These too, but for those inside of elements which stay as they are.
const FRAMES: &[&str] = &["frame", "frameset", "noframes"];

/// Attributes that are printed without their value.
const BOOLEAN: &[&str] = &[
    "checked", "compact", "declare", "defer", "disabled", "ismap", "multiple", "nohref",
    "noresize", "noshade", "nowrap", "readonly", "selected",
];

/// HTML may leave out the end tags of these. The last ones never have one, but
/// are too new for libxml2.
const OPTIONAL_END: &[&str] = &[
    "p", "li", "dt", "dd", "tr", "td", "th", "thead", "tbody", "tfoot", "caption", "colgroup",
    "option", "optgroup", "rt", "rp", "embed", "keygen", "source", "track", "wbr",
];

/// The elements that end `open` when they start right inside of it. Pico's
/// container gave this list, by trying each pair.
fn closed_by(open: &str) -> &'static [&'static str] {
    match open {
        "a" => &["a", "fieldset", "table", "td", "th"],
        "address" => &["dd", "dl", "dt", "form", "li", "ul"],
        "b" | "i" => &["center", "p", "td", "th"],
        "big" | "s" | "small" | "strike" | "tt" => &["p"],
        "caption" => &["col", "colgroup", "tbody", "tfoot", "thead", "tr"],
        "colgroup" => &["colgroup", "tbody", "tfoot", "thead", "tr"],
        "dd" => &["dt"],
        "dir" | "menu" => &["dd", "dl", "dt", "form", "ul"],
        "dl" => &["form", "li"],
        "dt" => &["dd", "dl"],
        "font" => &["center", "td", "th"],
        "form" => &["form"],
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => &["fieldset", "form", "li", "p", "table"],
        "legend" => &["fieldset"],
        "li" => &["li"],
        "listing" | "pre" | "xmp" => &["dd", "dl", "dt", "fieldset", "form", "li", "table", "ul"],
        "ol" => &["form", "ul"],
        "option" => &["optgroup", "option"],
        "p" => &[
            "address",
            "blockquote",
            "body",
            "caption",
            "center",
            "col",
            "colgroup",
            "dd",
            "dir",
            "div",
            "dl",
            "dt",
            "fieldset",
            "form",
            "frameset",
            "h1",
            "h2",
            "h3",
            "h4",
            "h5",
            "h6",
            "head",
            "hr",
            "li",
            "listing",
            "menu",
            "ol",
            "p",
            "pre",
            "table",
            "tbody",
            "td",
            "tfoot",
            "th",
            "title",
            "tr",
            "ul",
            "xmp",
        ],
        "script" => &["noscript"],
        "span" => &["td", "th"],
        "style" | "title" => &["body", "frameset"],
        "tbody" | "thead" => &["tbody", "tfoot"],
        "td" | "th" => &["tbody", "td", "tfoot", "th", "tr"],
        "tfoot" => &["tbody"],
        "tr" => &["tbody", "tfoot", "tr"],
        "u" => &["p", "td", "th"],
        "ul" => &["address", "form", "menu", "ol", "pre"],
        _ => &[],
    }
}

/// An end tag doesn't reach beyond an element with a higher one.
fn priority(name: &str) -> u8 {
    match name {
        "div" => 15,
        "td" | "th" => 16,
        "tr" => 17,
        "tbody" | "tfoot" | "thead" => 18,
        "table" => 19,
        _ => 10,
    }
}

/// The HTML of an element.
pub(super) struct Html {
    pub html: String,
    /// The line, from 0, of the first thing that had to be mended.
    pub mended: Option<usize>,
}

/// An element that was started.
struct Open {
    name: String,
    /// Where its content starts in `out`.
    start: usize,
    /// Whether its Markdown is to be read.
    has_markdown: bool,
    /// Whether nothing is done with it, as it is inside of an element that stays as
    /// it is. That is one which is part of a text, or one whose Markdown is read,
    /// where this element is found again.
    is_kept: bool,
    /// The line where its content starts.
    line: usize,
    /// An empty `li` in it, which takes in all up to the next one.
    late_item: Option<Box<Open>>,
}

impl Open {
    /// Whether an element that starts in it stays as it is.
    fn keeps(&self) -> bool {
        let late_item = self.late_item.as_ref();
        self.is_kept || self.has_markdown || late_item.is_some_and(|item| item.has_markdown)
    }
}

struct Dom<'h> {
    text: &'h str,
    bytes: &'h [u8],
    at: usize,
    open: Vec<Open>,
    /// How many of `ONLY_ONCE` were left out, and have no end tag yet.
    left_out: usize,
    out: String,
    mended_at: Option<usize>,
    is_over: bool,
    /// The last place that a line was asked for, and that line.
    last_line: (usize, usize),
}

/// Parsedown Extra's `text`. It gets the text and the line where that starts, from
/// 0.
type Read<'r> = &'r mut dyn FnMut(&str, usize) -> Result<String, Refused>;

/// `processTag`
pub(super) fn process_tag(html: &str, read: Read) -> Result<Html, Refused> {
    let is_lost =
        |c: char| matches!(c, '\0'..='\u{1f}' | '\u{fffe}' | '\u{ffff}') && c != '\n' && c != '\t';
    let lost = html.find(is_lost);
    let cleaned;
    let html = if lost.is_some() {
        // The document ends at a zero.
        let end = html.find('\0').unwrap_or(html.len());
        let mut kept = String::with_capacity(end);
        for c in html[..end].chars() {
            if !is_lost(c) {
                kept.push(c);
            } else if kept.ends_with('<') {
                // It starts no tag, and is lost as well.
                kept.pop();
            }
        }
        cleaned = kept;
        &*cleaned
    } else {
        html
    };
    let mut dom = Dom {
        text: html,
        bytes: html.as_bytes(),
        at: 0,
        open: Vec::new(),
        left_out: 0,
        out: String::with_capacity(html.len() + 32),
        mended_at: lost,
        is_over: false,
        last_line: (0, 0),
    };
    while !dom.is_over {
        dom.step(read)?;
    }
    let mended = dom.mended_at.map(|at| dom.line_of(at));
    Ok(Html {
        html: dom.out,
        mended,
    })
}

impl<'h> Dom<'h> {
    fn byte(&self, offset: usize) -> Option<u8> {
        self.bytes.get(self.at + offset).copied()
    }

    fn rest(&self) -> &'h [u8] {
        &self.bytes[self.at..]
    }

    fn mend(&mut self, at: usize) {
        let first = self.mended_at.get_or_insert(at);
        *first = at.min(*first);
    }

    /// Counts from the last place on, as it mostly goes forward.
    fn line_of(&mut self, at: usize) -> usize {
        let at = at.min(self.bytes.len());
        let (from, line) = match self.last_line {
            last if last.0 <= at => last,
            _ => (0, 0),
        };
        let line = line + memchr::memchr_iter(b'\n', &self.bytes[from..at]).count();
        self.last_line = (at, line);
        line
    }

    /// The first byte from `at` on for which `is` holds, or the end.
    fn find(&self, at: usize, is: impl Fn(u8) -> bool) -> usize {
        let at = at.min(self.bytes.len());
        let rest = &self.bytes[at..];
        at + rest.iter().position(|&b| is(b)).unwrap_or(rest.len())
    }

    fn skip_blanks(&mut self) {
        self.at = self.find(self.at, |b| !is_blank(b));
    }

    /// `htmlParseContentInternal`, once round.
    fn step(&mut self, read: Read) -> Result<(), Refused> {
        let Some(first) = self.byte(0) else {
            return self.end_all(read);
        };
        let second = self.byte(1).unwrap_or(0);
        if first == b'<' && second == b'/' {
            return self.end_tag(read);
        }
        let is_start = first == b'<' && (second.is_ascii_alphabetic() || b"_:".contains(&second));
        if is_start {
            let (name, _) = self.name_at(self.at + 1);
            if self.auto_close(&name, read)? {
                return Ok(());
            }
        }
        let is_script = |open: &Open| open.name == "script" || open.name == "style";
        if self.open.last().is_some_and(is_script) {
            self.script();
            return Ok(());
        }
        match first {
            b'<' if self.rest().starts_with(b"<!--") => self.comment(),
            b'<' if second == b'?' => self.instruction(),
            b'<' if is_start => return self.start_tag(read),
            b'<' => {
                // A `<` alone, or something like a `<!DOCTYPE>`.
                self.mend(self.at);
                self.at = self.find(self.at, |b| b == b'>');
                self.at = (self.at + 1).min(self.bytes.len());
            }
            b'&' => {
                self.need_element();
                let text = self.reference();
                escape(&text, false, &mut self.out);
            }
            _ => {
                let end = self.find(self.at, |b| b == b'<' || b == b'&');
                if !self.bytes[self.at..end].iter().all(|&b| is_blank(b)) {
                    self.need_element();
                } else if self.open.is_empty() {
                    self.at = end;
                    return Ok(());
                }
                escape(&self.text[self.at..end], false, &mut self.out);
                self.at = end;
            }
        }
        Ok(())
    }

    /// A text outside of any element gets a paragraph.
    fn need_element(&mut self) {
        if self.open.is_empty() {
            self.mend(self.at);
            self.out.push_str("<p>");
            let open = Open {
                name: "p".to_owned(),
                start: self.out.len(),
                has_markdown: false,
                is_kept: false,
                line: self.line_of(self.at),
                late_item: None,
            };
            self.open.push(open);
        }
    }

    /// Prints what isn't read as text, such as a script. `processTag` turned the
    /// characters beyond ASCII into entities before, and here they stay that.
    fn push_unread(&mut self, start: usize, end: usize) {
        for c in self.text[start..end].chars() {
            if c.is_ascii() {
                self.out.push(c);
                continue;
            }
            let code = u32::from(c);
            // Writing to a string can't fail.
            let _ = match ENTITIES.binary_search_by_key(&code, |(code, _)| *code) {
                Ok(at) => write!(self.out, "&{};", ENTITIES[at].1),
                Err(_) => write!(self.out, "&#{code};"),
            };
        }
    }

    /// `htmlParseComment`
    fn comment(&mut self) {
        let start = self.at + 4;
        if let Some(length) = memchr::memmem::find(&self.bytes[start..], b"-->") {
            let end = start + length + 3;
            self.push_unread(self.at, end);
            self.at = end;
        } else {
            self.mend(self.at);
            self.at = self.bytes.len();
        }
    }

    /// `htmlParseScript`
    fn script(&mut self) {
        let mut end = self.at;
        loop {
            end = self.find(end, |b| b == b'<');
            let is_end = match self.bytes.get(end + 1..end + 3) {
                Some(next) => next[0] == b'/' && next[1].is_ascii_alphabetic(),
                None => false,
            };
            if is_end || end == self.bytes.len() {
                break;
            }
            end += 1;
        }
        self.push_unread(self.at, end);
        self.at = end;
    }

    /// `htmlParsePI`
    fn instruction(&mut self) {
        self.mend(self.at);
        self.at += 2;
        let name = self.at..self.xml_name_end();
        if name.is_empty() {
            return;
        }
        self.at = name.end;
        self.skip_blanks();
        let end = self.find(self.at, |b| b == b'>');
        if end < self.bytes.len() {
            self.out.push_str("<?");
            self.out.push_str(&self.text[name.clone()]);
            if end > name.end {
                self.out.push(' ');
                self.push_unread(self.at, end);
            }
            self.out.push('>');
        }
        self.at = (end + 1).min(self.bytes.len());
    }

    /// `htmlParseName`: the end of the name that starts here, if one does.
    fn xml_name_end(&self) -> usize {
        let is_start = |b: u8| b.is_ascii_alphabetic() || b == b'_' || b == b':';
        if !self.byte(0).is_some_and(is_start) {
            return self.at;
        }
        self.find(self.at, |b| {
            !(is_start(b) || b.is_ascii_digit() || b == b'-' || b == b'.')
        })
    }

    /// `htmlParseHTMLName`: the name at `at` in small letters, and its end. It is
    /// empty if there is none.
    fn name_at(&self, at: usize) -> (String, usize) {
        let is_start = |b: u8| b.is_ascii_alphabetic() || matches!(b, b'_' | b':' | b'.');
        if !self.bytes.get(at).is_some_and(|&b| is_start(b)) {
            return (String::new(), at);
        }
        let end = self.find(at, |b| !(is_start(b) || b.is_ascii_digit() || b == b'-'));
        let end = end.min(at + NAME_LENGTH);
        (self.text[at..end].to_ascii_lowercase(), end)
    }

    /// `htmlParseEntityRef` and `htmlParseCharRef`: what the `&` here stands for.
    fn reference(&mut self) -> String {
        let start = self.at;
        self.at += 1;
        if self.byte(0) != Some(b'#') {
            let end = self.xml_name_end();
            let name = &self.text[self.at..end];
            self.at = end;
            if self.byte(0) == Some(b';')
                && let Some(c) = entity(name)
            {
                self.at += 1;
                return c.to_string();
            }
            return format!("&{name}");
        }
        self.at += 1;
        let mut base = 10;
        if matches!(self.byte(0), Some(b'x' | b'X')) {
            self.at += 1;
            base = 16;
        }
        let mut code: u32 = 0;
        while let Some(digit) = self.byte(0).and_then(|b| char::from(b).to_digit(base)) {
            if code < 0x11_0000 {
                code = code * base + digit;
            }
            self.at += 1;
        }
        if self.byte(0) == Some(b';') {
            self.at += 1;
        }
        let c = char::from_u32(code).filter(|c| match c {
            '\t' | '\n' | '\r' => true,
            '\0'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => false,
            _ => true,
        });
        if c.is_none_or(|c| c == '\r') {
            self.mend(start);
        }
        c.map(String::from).unwrap_or_default()
    }

    /// `htmlAutoClose`: ends the elements in which no `name` can start. Whether
    /// there were any.
    fn auto_close(&mut self, name: &str, read: Read) -> Result<bool, Refused> {
        let mut is_any = false;
        while let Some(open) = self.open.last()
            && closed_by(&open.name).contains(&name)
        {
            // After the end of the first element, the rest is lost.
            if self.open.len() == 1 || !OPTIONAL_END.contains(&&*open.name) {
                self.mend(self.at);
            }
            self.end_element(read)?;
            is_any = true;
        }
        Ok(is_any)
    }

    /// `htmlParseStartTag`, and what `htmlParseElementInternal` does after it.
    fn start_tag(&mut self, read: Read) -> Result<(), Refused> {
        let start = self.at;
        let (name, end) = self.name_at(start + 1);
        self.at = end;
        if name == "li"
            && let Some(item) = self.open.last_mut().and_then(|open| open.late_item.take())
        {
            self.finish(*item, read)?;
        }
        let is_kept = self
            .open
            .last()
            .is_some_and(|outer| outer.keeps() || TEXT_LEVEL_ELEMENTS.contains(&&*name));
        let is_only_once = ONLY_ONCE.contains(&&*name);
        let is_left_out = is_only_once || !is_kept && FRAMES.contains(&&*name);
        // A prefix is not printed.
        let shown = match name.split_once(':') {
            Some((prefix, local)) if !prefix.is_empty() && !local.is_empty() => local,
            _ => &name,
        };
        if is_left_out || shown.len() < name.len() || name.len() == NAME_LENGTH {
            self.mend(start);
        }
        let attributes = self.attributes();
        if is_left_out {
            self.left_out += usize::from(is_only_once);
        } else if self.open.len() == DEPTH {
            self.mend(start);
            self.at = self.bytes.len();
            return self.end_all(read);
        } else {
            self.out.push('<');
            self.out.push_str(shown);
            let mut has_markdown = false;
            for (attribute, value) in attributes {
                if attribute == "markdown" && !is_kept && value.as_deref() == Some("1") {
                    has_markdown = true;
                } else {
                    self.push_attribute(&name, &attribute, value.as_deref());
                }
            }
            self.out.push('>');
            let open = Open {
                name: shown.to_owned(),
                start: self.out.len(),
                has_markdown,
                is_kept,
                line: self.line_of(self.at),
                late_item: None,
            };
            self.open.push(open);
        }
        if self.rest().starts_with(b"/>") {
            self.at += 2;
        } else if self.byte(0).is_none() {
            // The tag has no end.
            self.mend(start);
        } else {
            self.at += 1;
            if !VOID.contains(&&*name) {
                return Ok(());
            }
        }
        if is_left_out {
            return Ok(());
        }
        self.end_element(read)
    }

    /// The attributes up to the end of the tag.
    fn attributes(&mut self) -> Vec<(String, Option<String>)> {
        let mut attributes = Vec::new();
        let mut names = HashSet::new();
        let is_end = |rest: &[u8]| rest.is_empty() || rest[0] == b'>' || rest.starts_with(b"/>");
        loop {
            self.skip_blanks();
            if is_end(self.rest()) {
                return attributes;
            }
            let start = self.at;
            let (name, end) = self.name_at(start);
            if name.is_empty() {
                self.mend(start);
                while !is_end(self.rest()) && !is_blank(self.rest()[0]) {
                    self.at += 1;
                }
                continue;
            }
            self.at = end;
            self.skip_blanks();
            let mut value = None;
            if self.byte(0) == Some(b'=') {
                self.at += 1;
                self.skip_blanks();
                value = Some(self.attribute_value());
            }
            if name.len() == NAME_LENGTH || names.contains(&name) {
                self.mend(start);
            }
            // Only the first of the same name counts.
            if names.insert(name.clone()) {
                attributes.push((name, value));
            }
        }
    }

    /// `htmlParseAttValue`
    fn attribute_value(&mut self) -> String {
        let start = self.at;
        let quote = self.byte(0).filter(|b| matches!(b, b'"' | b'\''));
        self.at += usize::from(quote.is_some());
        let is_end = |b| match quote {
            Some(quote) => b == quote,
            None => b == b'>' || is_blank(b),
        };
        let mut value = String::new();
        while let Some(b) = self.byte(0).filter(|&b| !is_end(b)) {
            if b == b'&' {
                value.push_str(&self.reference());
            } else {
                let end = self.find(self.at, |b| b == b'&' || is_end(b));
                value.push_str(&self.text[self.at..end]);
                self.at = end;
            }
        }
        if quote.is_some() {
            if self.byte(0).is_none() {
                self.mend(start);
            } else {
                self.at += 1;
            }
        }
        value
    }

    /// `htmlAttrDumpOutput`
    fn push_attribute(&mut self, element: &str, name: &str, value: Option<&str>) {
        self.out.push(' ');
        self.out.push_str(name);
        let Some(mut value) = value.filter(|_| !BOOLEAN.contains(&name)) else {
            return;
        };
        let mut is_address =
            matches!(name, "href" | "action" | "src") || name == "name" && element == "a";
        if is_address {
            value = value.trim_start_matches([' ', '\t', '\n', '\r']);
            if value.contains("<!--") {
                // Such a mark is for another program, and libxml2 leaves it alone.
                self.mend(self.at);
                is_address = false;
            }
        }
        let value = escape_attribute(value, is_address);
        self.out.push('=');
        if !value.contains('"') {
            let _ = write!(self.out, "\"{value}\"");
        } else if !value.contains('\'') {
            let _ = write!(self.out, "'{value}'");
        } else {
            let _ = write!(self.out, "\"{}\"", value.replace('"', "&quot;"));
        }
    }

    /// `htmlParseEndTag`
    fn end_tag(&mut self, read: Read) -> Result<(), Refused> {
        let start = self.at;
        let (name, end) = self.name_at(start + 2);
        self.at = end;
        if name.is_empty() {
            self.mend(start);
            return Ok(());
        }
        self.skip_blanks();
        if self.byte(0) == Some(b'>') {
            self.at += 1;
        } else {
            self.mend(start);
        }
        if self.left_out > 0 && ONLY_ONCE.contains(&&*name) {
            self.left_out -= 1;
            return Ok(());
        }
        let name = match name.split_once(':') {
            Some((prefix, local)) if !prefix.is_empty() && !local.is_empty() => local,
            _ => &name,
        };
        // Nothing happens if it isn't open, or if a higher one is in between.
        let mut inner = self.open.iter().rev();
        let is_blocked = |open: &&Open| open.name == name || priority(&open.name) > priority(name);
        if inner.find(is_blocked).is_none_or(|open| open.name != name) {
            self.mend(start);
            return Ok(());
        }
        while let Some(open) = self.open.last()
            && open.name != name
        {
            if !OPTIONAL_END.contains(&&*open.name) {
                self.mend(start);
            }
            self.end_element(read)?;
        }
        self.end_element(read)
    }

    /// `htmlAutoCloseOnEnd`
    fn end_all(&mut self, read: Read) -> Result<(), Refused> {
        while let Some(open) = self.open.last() {
            if !OPTIONAL_END.contains(&&*open.name) {
                self.mend(self.at);
            }
            self.end_element(read)?;
        }
        self.is_over = true;
        Ok(())
    }

    /// Ends the innermost element. `processTag` only keeps the first one of the
    /// text, so with that all is over.
    fn end_element(&mut self, read: Read) -> Result<(), Refused> {
        let Some(mut open) = self.open.pop() else {
            return Ok(());
        };
        if let Some(item) = open.late_item.take() {
            self.finish(*item, read)?;
        }
        // Those inside of the first element's own elements are read again.
        if open.name == "li"
            && self.out.len() == open.start
            && self.open.get(1).is_some_and(|outer| !outer.is_kept)
            && let Some(outer) = self.open.last_mut()
        {
            outer.late_item = Some(Box::new(open));
            return Ok(());
        }
        self.finish(open, read)?;
        self.is_over = self.open.is_empty();
        Ok(())
    }

    /// Prints the end of an element.
    fn finish(&mut self, open: Open, read: Read) -> Result<(), Refused> {
        let is_open_item = open.name == "li" && open.is_kept && self.out.len() == open.start;
        let has_end = !is_open_item && !VOID.contains(&&*open.name);
        if open.has_markdown {
            let content = self.out.split_off(open.start);
            // Pico does this for any element, and it forgets the definitions.
            let html = read(&content, open.line)?;
            if has_end {
                let _ = write!(self.out, "\n{html}\n");
            }
        }
        if has_end {
            let _ = write!(self.out, "</{}>", open.name);
        }
        Ok(())
    }
}

/// What libxml2 takes for a blank.
fn is_blank(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}

fn entity(name: &str) -> Option<char> {
    match name {
        "quot" => Some('"'),
        "amp" => Some('&'),
        "apos" => Some('\''),
        "lt" => Some('<'),
        "gt" => Some('>'),
        _ => {
            let (code, _) = ENTITIES.iter().find(|(_, known)| *known == name)?;
            char::from_u32(*code)
        }
    }
}

/// `xmlEncodeAttributeEntities`, and for an address also `xmlURIEscapeStr`.
fn escape_attribute(value: &str, is_address: bool) -> String {
    let mut out = String::with_capacity(value.len());
    let last_brace = value.rfind('}').unwrap_or(0);
    let last_comment_end = value.rfind("-->").unwrap_or(0);
    let mut at = 0;
    while let Some(c) = value[at..].chars().next() {
        let rest = &value[at..];
        // These two are marks for other programs.
        if last_comment_end > at
            && rest.starts_with("<!--")
            && let Some(length) = rest.find("-->")
        {
            out.push_str(&rest[..length]);
            at += length;
            continue;
        }
        let is_mark = last_brace > at && rest.starts_with("&{");
        match c {
            '&' if !is_mark => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ if !is_address || c.is_ascii_alphanumeric() || "-_.!~*'()@/:=?;#%&,+".contains(c) => {
                out.push(c);
            }
            _ => {
                for byte in c.encode_utf8(&mut [0; 4]).bytes() {
                    let _ = write!(out, "%{byte:02X}");
                }
            }
        }
        at += c.len_utf8();
    }
    out
}

impl Parser {
    /// `processTag` for the HTML of a block. `numbers` has the number of each line.
    pub(super) fn process_tag(&mut self, html: &str, numbers: &[usize]) -> Result<String, Refused> {
        let number = |line: usize| {
            let number = numbers.get(line).or(numbers.last());
            number.copied().unwrap_or(1)
        };
        let mut read = |text: &str, line: usize| self.inner_text(text, |at| number(line + at));
        let html = process_tag(html, &mut read)?;
        if let Some(line) = html.mended {
            self.doubt(number(line), MENDED);
        }
        Ok(html.html)
    }
}
