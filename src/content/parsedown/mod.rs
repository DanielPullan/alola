//! Parsedown 1.8.0-beta-7 and Parsedown Extra 0.8.0-beta-1, which Pico 2.1.4 makes
//! its HTML with, in Rust.
//!
//! It is a port of <https://github.com/erusev/parsedown>, function by function,
//! by Emanuil Rusev and under the MIT licence, which is in
//! `licences/parsedown.txt`. A comment has the name of the PHP
//! function where the one here differs. The aim is the same HTML byte for byte,
//! also where Parsedown is odd. `corpus/markdown/README.md` says how that is
//! checked.
//!
//! Left out is what Pico never turns on: the safe mode and the strict mode.
//!
//! PHP works on bytes, and a few of its cuts can fall inside a character. Such
//! a piece of text is then no UTF-8, and PHP prints nothing for it.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

use super::markdown::MarkdownOptions;
use extra::{Abbreviations, Attributes, Footnotes, merge_lists};
use inlines::{Inline, NonNestables};
use lines::SourceLine;

mod blocks;
mod dom;
mod entities;
mod extra;
mod inlines;
mod lines;
mod word_chars;

/// How deep quotes, list items and other blocks may be in each other.
const DEPTH_LIMIT: usize = 100;

/// The most bytes that a text may take from definitions such as `[a]: /b`. One
/// long definition can be used very often, and is written out each time.
const DEFINED_LIMIT: usize = 8 * 1024 * 1024;

/// The most bytes that may be read again. Each `*`, link or `markdown="1"` inside of
/// another one reads all that is in it once more, and many abbreviations can start
/// alike.
const READ_LIMIT: usize = 32 * 1024 * 1024;

/// Why a text has no HTML.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    /// Counted from 1.
    pub line: usize,
    pub reason: String,
}

impl From<Doubt> for Refused {
    fn from(Doubt { line, reason }: Doubt) -> Self {
        let reason = reason.to_owned();
        Refused { line, reason }
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.reason)
    }
}

/// Why the HTML of a text may differ from Pico's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Doubt {
    /// The first such line, counted from 1.
    pub line: usize,
    pub reason: &'static str,
}

/// Pico's parser. It is one for a whole request, and some things stay from one
/// text to the next: the definitions of the last text count in a single line, and
/// the numbers of footnotes go on.
#[derive(Debug)]
pub(super) struct Parser {
    /// Whether this is Parsedown Extra.
    extra: bool,
    /// `setBreaksEnabled`
    breaks: bool,
    /// `setMarkupEscaped`
    escape: bool,
    /// `setUrlsLinked`
    auto_urls: bool,
    /// `DefinitionData`. It fills up while the page is made: a definition in a
    /// quote counts for what comes after the quote starts.
    definitions: Definitions,
    /// The numbers which footnotes have so far.
    footnote_count: usize,
    /// The bytes that this text took from definitions.
    defined: usize,
    /// The bytes of it that were read again.
    read_again: usize,
    /// How many blocks are around the one that is read.
    depth: usize,
    /// The first line where the HTML may not be Pico's.
    doubt: Option<Doubt>,
    /// The HTML so far.
    out: String,
}

/// What `[name]: url "title"` says.
#[derive(Debug)]
struct Definition {
    url: String,
    title: Option<String>,
}

#[derive(Debug, Default)]
struct Definitions {
    references: References,
    abbreviations: Abbreviations,
    footnotes: Footnotes,
}

#[derive(Debug, Default)]
struct References {
    by_name: HashMap<String, Arc<Definition>>,
    /// The lengths of the names. Most texts in brackets are no name, and this
    /// tells without reading them.
    lengths: HashSet<usize>,
}

impl References {
    fn insert(&mut self, name: &str, definition: Definition) {
        self.lengths.insert(name.len());
        self.by_name
            .insert(name.to_ascii_lowercase(), Arc::new(definition));
    }

    fn get(&self, name: &str) -> Option<Arc<Definition>> {
        if !self.lengths.contains(&name.len()) {
            return None;
        }
        self.by_name.get(&name.to_ascii_lowercase()).cloned()
    }
}

/// Parsedown's `$Element`. One without a name and content prints nothing, not
/// even a line end.
struct Element<'t> {
    name: Option<&'static str>,
    attributes: Attributes,
    content: Content<'t>,
    /// Whether line ends go around it. Without a value they do if it has a
    /// name.
    autobreak: Option<bool>,
}

/// What is in an element. The last four are Parsedown's handlers: they are
/// read when the element is printed, and not before.
enum Content<'t> {
    Nothing,
    Text(String),
    RawHtml(String),
    Elements(Vec<Element<'t>>),
    /// `lineElements`: inline markup, and the line where it starts.
    Line(String, usize),
    /// `linesElements`: blocks.
    Lines(Vec<SourceLine<'t>>),
    /// `textElements`: blocks, for which all definitions so far are forgotten.
    Document(Vec<SourceLine<'t>>),
    /// `li`: blocks, where a single paragraph gets no `<p>`.
    ListItem(Vec<SourceLine<'t>>),
}

impl<'t> Element<'t> {
    fn new(name: &'static str, content: Content<'t>) -> Self {
        Element {
            name: Some(name),
            attributes: Vec::new(),
            content,
            autobreak: None,
        }
    }

    fn nameless(content: Content<'t>) -> Self {
        Element {
            name: None,
            attributes: Vec::new(),
            content,
            autobreak: None,
        }
    }

    /// A block of HTML.
    fn raw_html(html: String) -> Self {
        Element {
            autobreak: Some(true),
            ..Element::nameless(Content::RawHtml(html))
        }
    }

    fn empty() -> Self {
        Element::nameless(Content::Nothing)
    }

    /// PHP's `empty($Element)`.
    fn is_empty(&self) -> bool {
        self.name.is_none() && matches!(self.content, Content::Nothing)
    }
}

impl Parser {
    pub fn new(options: &MarkdownOptions) -> Self {
        Parser {
            extra: options.extra,
            breaks: options.breaks,
            escape: options.escape,
            auto_urls: options.auto_urls,
            definitions: Definitions::default(),
            footnote_count: 0,
            defined: 0,
            read_again: 0,
            depth: 0,
            doubt: None,
            out: String::new(),
        }
    }

    /// Pico's HTML for `md`, or why there is none. With `single_line` only inline
    /// markup counts.
    pub fn html(&mut self, md: &str, single_line: bool) -> Result<String, Refused> {
        self.defined = 0;
        self.read_again = 0;
        self.depth = 0;
        self.doubt = None;
        self.out.clear();
        if single_line {
            self.inline_markup(md, 1)?;
            return Ok(std::mem::take(&mut self.out));
        }
        self.inner_text(md, |line| line + 1)
    }

    /// How many bytes of the last text were read again.
    pub fn read_again(&self) -> usize {
        self.read_again
    }

    /// Where the HTML of the last text may not be Pico's.
    pub fn take_doubt(&mut self) -> Option<Doubt> {
        self.doubt.take()
    }

    fn doubt(&mut self, line: usize, reason: &'static str) {
        if self.doubt.is_none_or(|doubt| line < doubt.line) {
            self.doubt = Some(Doubt { line, reason });
        }
    }

    /// `text`, which also reads Markdown inside of HTML. `number` gives the number
    /// of each line, for its place in the text.
    fn inner_text(&mut self, md: &str, number: impl Fn(usize) -> usize) -> Result<String, Refused> {
        self.deeper(number(0))?;
        let outer = std::mem::take(&mut self.out);
        let md = if md.contains('\r') {
            Cow::Owned(md.replace("\r\n", "\n").replace('\r', "\n"))
        } else {
            Cow::Borrowed(md)
        };
        let lines = md.split('\n').enumerate();
        let elements = self.document(lines.map(|(at, line)| SourceLine {
            number: number(at),
            text: Cow::Borrowed(line),
        }))?;
        self.elements(elements)?;
        let mut html = std::mem::replace(&mut self.out, outer);
        html.truncate(html.trim_end_matches('\n').len());
        html.drain(..html.len() - html.trim_start_matches('\n').len());
        if self.extra {
            html = merge_lists(html);
            if let Some(footnotes) = self.footnotes()? {
                html.push('\n');
                let outer = std::mem::replace(&mut self.out, html);
                self.element(footnotes)?;
                html = std::mem::replace(&mut self.out, outer);
            }
        }
        self.depth -= 1;
        Ok(html)
    }

    /// `textElements`. The line ends of other systems are changed before.
    fn document<'t>(
        &mut self,
        lines: impl IntoIterator<Item = SourceLine<'t>>,
    ) -> Result<Vec<Element<'t>>, Refused> {
        self.definitions = Definitions::default();
        self.lines_elements(lines)
    }

    /// One level deeper, for a block on this line.
    fn deeper(&mut self, line: usize) -> Result<(), Refused> {
        // The whole text counts for the first level.
        if self.depth > DEPTH_LIMIT {
            return refuse(
                line,
                format!(
                    "quotes, lists and other blocks are more than {DEPTH_LIMIT} levels \
                 deep in each other"
                ),
            );
        }
        self.depth += 1;
        Ok(())
    }

    /// Counts what is read once more.
    fn count_read(&mut self, bytes: usize, line: usize) -> Result<(), Refused> {
        self.read_again += bytes;
        if self.read_again > READ_LIMIT {
            return refuse(
                line,
                "the markup up to here takes too much work: use fewer marks such as `*` or \
                 `markdown=\"1\"` inside of each other, or fewer abbreviations",
            );
        }
        Ok(())
    }

    /// Counts what is taken from a definition.
    fn count_defined(&mut self, bytes: usize, line: usize) -> Result<(), Refused> {
        self.defined += bytes;
        if self.defined > DEFINED_LIMIT {
            return refuse(
                line,
                format!(
                    "the text up to here takes more than {} MiB from definitions such as \
                 `[name]: address`; make those shorter",
                    DEFINED_LIMIT / 1024 / 1024
                ),
            );
        }
        Ok(())
    }

    fn elements(&mut self, elements: Vec<Element>) -> Result<(), Refused> {
        let mut autobreak = true;
        for element in elements {
            if element.is_empty() {
                continue;
            }
            let next = element.autobreak.unwrap_or(element.name.is_some());
            // An element that wants no line end wants none on either side.
            if autobreak && next {
                self.out.push('\n');
            }
            self.element(element)?;
            autobreak = next;
        }
        if autobreak {
            self.out.push('\n');
        }
        Ok(())
    }

    fn element(&mut self, element: Element) -> Result<(), Refused> {
        if let Some(name) = element.name {
            self.open_tag(name);
            for (attribute, value) in &element.attributes {
                self.attribute(attribute, value);
            }
            if matches!(element.content, Content::Nothing) {
                self.out.push_str(" />");
                return Ok(());
            }
            self.out.push('>');
        }
        match element.content {
            Content::Nothing => {}
            Content::Text(text) => escape(&text, false, &mut self.out),
            Content::RawHtml(html) => self.out.push_str(&html),
            Content::Elements(elements) => self.elements(elements)?,
            Content::Line(text, line) => self.inline_markup(&text, line)?,
            Content::Lines(lines) => self.blocks(lines, Self::lines_elements)?,
            Content::Document(lines) => self.blocks(lines, Self::document)?,
            Content::ListItem(lines) => self.blocks(lines, Self::li)?,
        }
        if let Some(name) = element.name {
            self.close_tag(name);
        }
        Ok(())
    }

    /// Reads lines with `read`, and prints them.
    fn blocks<'t>(
        &mut self,
        lines: Vec<SourceLine<'t>>,
        read: impl FnOnce(&mut Self, Vec<SourceLine<'t>>) -> Result<Vec<Element<'t>>, Refused>,
    ) -> Result<(), Refused> {
        self.deeper(lines.first().map_or(1, |line| line.number))?;
        let elements = read(self, lines)?;
        self.elements(elements)?;
        self.depth -= 1;
        Ok(())
    }

    fn li<'t>(&mut self, lines: Vec<SourceLine<'t>>) -> Result<Vec<Element<'t>>, Refused> {
        let is_loose = lines.iter().any(|line| line.text.is_empty());
        let mut elements = self.lines_elements(lines)?;
        if let Some(first) = elements.first_mut()
            && !is_loose
            && first.name == Some("p")
        {
            first.name = None;
        }
        Ok(elements)
    }

    /// `elements(lineElements($text))`. There are never line ends around inline
    /// elements, as plain text, which wants none, is between any two.
    ///
    /// A line of hundreds of `*` is markup as deep as that, so this doesn't call
    /// itself.
    fn inline_markup(&mut self, text: &str, line: usize) -> Result<(), Refused> {
        let mut non_nestables = NonNestables::default();
        // All of a text is read before what is inside of its elements.
        let mut inlines = self.line_elements(text, line, non_nestables).into_iter();
        // What is left of the texts around this one, and the elements it is in.
        let mut outer = Vec::new();
        loop {
            let Some(inline) = inlines.next() else {
                let Some((rest, inside, name)) = outer.pop() else {
                    return Ok(());
                };
                inlines = rest;
                non_nestables = inside;
                self.close_tag(name);
                continue;
            };
            let (name, text, inside) = match inline {
                Inline::Text(text) => {
                    self.inline_text(text, line)?;
                    continue;
                }
                Inline::RawHtml(html) => {
                    self.out.push_str(html);
                    continue;
                }
                Inline::Code(code) => {
                    self.out.push_str("<code>");
                    escape(&without_line_ends(code), false, &mut self.out);
                    self.out.push_str("</code>");
                    continue;
                }
                Inline::Address { scheme, address } => {
                    self.open_tag("a");
                    self.attribute("href", &format!("{scheme}{address}"));
                    self.out.push('>');
                    escape(address, false, &mut self.out);
                    self.close_tag("a");
                    continue;
                }
                Inline::Image(link) => {
                    let (url, title) = self.link_target(&link, line)?;
                    self.open_tag("img");
                    self.attribute("src", url);
                    self.attribute("alt", link.text);
                    self.link_attributes(&link, title);
                    self.out.push_str(" />");
                    continue;
                }
                Inline::FootnoteMark(mark) => {
                    self.print_mark(&mark);
                    continue;
                }
                Inline::Nested(name, text) => {
                    self.open_tag(name);
                    self.out.push('>');
                    (name, text, non_nestables)
                }
                Inline::Link(link) => {
                    let (url, title) = self.link_target(&link, line)?;
                    self.open_tag("a");
                    self.attribute("href", url);
                    self.link_attributes(&link, title);
                    self.out.push('>');
                    ("a", link.text, NonNestables::in_link())
                }
            };
            self.count_read(text.len(), line)?;
            let inner = self.line_elements(text, line, inside).into_iter();
            outer.push((std::mem::replace(&mut inlines, inner), non_nestables, name));
            non_nestables = inside;
        }
    }

    fn link_attributes(&mut self, link: &inlines::Link, title: Option<&str>) {
        if let Some(title) = title {
            self.attribute("title", title);
        }
        for (name, value) in &link.attributes {
            self.attribute(name, value);
        }
    }

    /// The address and title of a link.
    fn link_target<'l>(
        &mut self,
        link: &'l inlines::Link,
        line: usize,
    ) -> Result<(&'l str, Option<&'l str>), Refused> {
        match &link.target {
            inlines::Target::Here { url, title } => Ok((url, *title)),
            inlines::Target::Defined(definition) => {
                let title = definition.title.as_deref();
                let length = definition.url.len() + title.map_or(0, str::len);
                self.count_defined(length, line)?;
                Ok((&definition.url, title))
            }
        }
    }

    /// `inlineText`, printed: two spaces before a line end make a break.
    ///
    /// Parsedown also looks for a `\` there. It never finds one, as a `\` that
    /// is no part of other markup ends its piece of text.
    fn inline_text(&mut self, text: &[u8], line_number: usize) -> Result<(), Refused> {
        let wanted = if self.breaks { 0 } else { 2 };
        let mut start = 0;
        for end in memchr::memchr_iter(b'\n', text) {
            let line = &text[start..end];
            let spaces = line.iter().rev().take_while(|&&b| b == b' ').count();
            if spaces >= wanted {
                self.text_with_abbreviations(&line[..line.len() - spaces], line_number)?;
                self.out.push_str("<br />\n");
                start = end + 1;
            }
        }
        self.text_with_abbreviations(&text[start..], line_number)
    }

    fn plain_text(&mut self, text: &[u8]) {
        // PHP's `htmlspecialchars` has no answer for text that is cut inside a
        // character.
        if let Ok(text) = str::from_utf8(text) {
            escape(text, false, &mut self.out);
        }
    }

    fn open_tag(&mut self, name: &str) {
        self.out.push('<');
        self.out.push_str(name);
    }

    fn close_tag(&mut self, name: &str) {
        self.out.push_str("</");
        self.out.push_str(name);
        self.out.push('>');
    }

    fn attribute(&mut self, name: &str, value: &str) {
        self.out.push(' ');
        self.out.push_str(name);
        self.out.push_str("=\"");
        escape(value, true, &mut self.out);
        self.out.push('"');
    }
}

fn refuse(line: usize, reason: impl Into<String>) -> Result<(), Refused> {
    let reason = reason.into();
    Err(Refused { line, reason })
}

/// `escape`, with PHP's `htmlspecialchars`.
fn escape(text: &str, quotes: bool, out: &mut String) {
    let mut start = 0;
    for (at, byte) in text.bytes().enumerate() {
        let entity = match byte {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' if quotes => "&quot;",
            b'\'' if quotes => "&#039;",
            _ => continue,
        };
        out.push_str(&text[start..at]);
        out.push_str(entity);
        start = at + 1;
    }
    out.push_str(&text[start..]);
}

/// In code, a line end and the spaces before it are one space.
fn without_line_ends(code: &str) -> Cow<'_, str> {
    if !code.contains('\n') {
        return Cow::Borrowed(code);
    }
    let mut lines = code.split('\n').peekable();
    let mut text = String::with_capacity(code.len());
    while let Some(line) = lines.next() {
        if lines.peek().is_some() {
            text.push_str(line.trim_end_matches(' '));
            text.push(' ');
        } else {
            text.push_str(line);
        }
    }
    Cow::Owned(text)
}
