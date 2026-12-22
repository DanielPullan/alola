//! Parsedown 1.8.0-beta-7, which Pico 2.1.4 makes its HTML with, in Rust.
//!
//! It is a port of <https://github.com/erusev/parsedown>, function by function,
//! by Emanuil Rusev and under the MIT licence, which is in
//! `corpus/markdown/LICENSE-parsedown.txt`. A comment has the name of the PHP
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
use std::rc::Rc;

use super::markdown::MarkdownOptions;
use inlines::{Inline, NonNestables};
use lines::SourceLine;

mod blocks;
mod inlines;
mod lines;
mod word_chars;

/// How deep quotes, list items and inline markup may be in each other.
const DEPTH_LIMIT: usize = 100;

/// The most bytes that links may take from definitions such as `[a]: /b`. One
/// long definition can be used very often, and is written out each time.
const DEFINED_LIMIT: usize = 8 * 1024 * 1024;

/// Pico's HTML for `md`, or why there is none.
pub(super) fn to_html(md: &str, options: &MarkdownOptions) -> Result<String, String> {
    if options.extra {
        return Err("Markdown Extra can't be read yet".into());
    }
    let parser = Parser::new(options);
    if options.single_line {
        parser.line(md)
    } else {
        parser.text(md)
    }
}

struct Parser {
    /// `setBreaksEnabled`.
    breaks: bool,
    /// `setMarkupEscaped`.
    escape: bool,
    /// `setUrlsLinked`.
    auto_urls: bool,
    /// `DefinitionData['Reference']`. It fills up while the page is made: a
    /// definition in a quote counts for what comes after the quote starts.
    definitions: Definitions,
    /// The bytes that came from definitions so far.
    defined: usize,
    /// The HTML so far.
    out: String,
}

/// What `[name]: url "title"` says.
struct Definition {
    url: String,
    title: Option<String>,
}

#[derive(Default)]
struct Definitions {
    by_name: HashMap<String, Rc<Definition>>,
    /// The lengths of the names. Most texts in brackets are no name, and this
    /// tells without reading them.
    lengths: HashSet<usize>,
}

impl Definitions {
    fn insert(&mut self, name: &str, definition: Definition) {
        self.lengths.insert(name.len());
        self.by_name
            .insert(name.to_ascii_lowercase(), Rc::new(definition));
    }

    fn get(&self, name: &str) -> Option<Rc<Definition>> {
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
    attributes: Vec<(&'static str, Cow<'static, str>)>,
    content: Content<'t>,
    /// Whether line ends go around it. Without a value they do if it has a
    /// name.
    autobreak: Option<bool>,
}

/// What is in an element. The last three are Parsedown's handlers: they are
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

    fn raw_html(html: String) -> Self {
        Element {
            name: None,
            attributes: Vec::new(),
            content: Content::RawHtml(html),
            autobreak: Some(true),
        }
    }

    fn empty() -> Self {
        Element {
            name: None,
            attributes: Vec::new(),
            content: Content::Nothing,
            autobreak: None,
        }
    }

    /// PHP's `empty($Element)`.
    fn is_empty(&self) -> bool {
        self.name.is_none() && matches!(self.content, Content::Nothing)
    }
}

impl Parser {
    fn new(options: &MarkdownOptions) -> Self {
        Parser {
            breaks: options.breaks,
            escape: options.escape,
            auto_urls: options.auto_urls,
            definitions: Definitions::default(),
            defined: 0,
            out: String::new(),
        }
    }

    fn text(mut self, md: &str) -> Result<String, String> {
        let md = if md.contains('\r') {
            Cow::Owned(md.replace("\r\n", "\n").replace('\r', "\n"))
        } else {
            Cow::Borrowed(md)
        };
        let elements = self.text_elements(&md);
        self.elements(elements, 0)?;
        Ok(self.out.trim_matches('\n').to_owned())
    }

    /// Without the line ends of other systems, which `text` has changed.
    fn text_elements<'t>(&mut self, md: &'t str) -> Vec<Element<'t>> {
        let text = md.trim_start_matches('\n');
        let first = 1 + md.len() - text.len();
        let lines = text.trim_end_matches('\n').split('\n').enumerate();
        self.lines_elements(lines.map(|(at, line)| SourceLine {
            number: first + at,
            text: Cow::Borrowed(line),
        }))
    }

    fn line(mut self, md: &str) -> Result<String, String> {
        self.inline_markup(md, NonNestables::default(), 0, 1)?;
        Ok(self.out)
    }

    fn elements(&mut self, elements: Vec<Element>, depth: usize) -> Result<(), String> {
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
            self.element(element, depth)?;
            autobreak = next;
        }
        if autobreak {
            self.out.push('\n');
        }
        Ok(())
    }

    fn element(&mut self, element: Element, depth: usize) -> Result<(), String> {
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
            Content::Elements(elements) => self.elements(elements, depth)?,
            Content::Line(text, line) => {
                self.inline_markup(&text, NonNestables::default(), depth, line)?;
            }
            Content::Lines(lines) => {
                let depth = deeper(depth, lines.first().map_or(1, |line| line.number))?;
                let elements = self.lines_elements(lines);
                self.elements(elements, depth)?;
            }
            Content::ListItem(lines) => {
                let depth = deeper(depth, lines.first().map_or(1, |line| line.number))?;
                let elements = self.li(lines);
                self.elements(elements, depth)?;
            }
        }
        if let Some(name) = element.name {
            self.close_tag(name);
        }
        Ok(())
    }

    fn li<'t>(&mut self, lines: Vec<SourceLine<'t>>) -> Vec<Element<'t>> {
        let is_loose = lines.iter().any(|line| line.text.is_empty());
        let mut elements = self.lines_elements(lines);
        if let Some(first) = elements.first_mut()
            && !is_loose
            && first.name == Some("p")
        {
            first.name = None;
        }
        elements
    }

    /// `elements(lineElements($text))`. There are never line ends around inline
    /// elements, as plain text, which wants none, is between any two.
    fn inline_markup(
        &mut self,
        text: &str,
        non_nestables: NonNestables,
        depth: usize,
        line: usize,
    ) -> Result<(), String> {
        // All of the text is read before what is inside of its elements.
        for inline in self.line_elements(text, non_nestables) {
            match inline {
                Inline::Text(text) => self.inline_text(text),
                Inline::RawHtml(html) => self.out.push_str(html),
                Inline::Code(code) => {
                    self.out.push_str("<code>");
                    escape(&without_line_ends(code), false, &mut self.out);
                    self.out.push_str("</code>");
                }
                Inline::Nested(name, text) => {
                    self.open_tag(name);
                    self.out.push('>');
                    self.inline_markup(text, non_nestables, deeper(depth, line)?, line)?;
                    self.close_tag(name);
                }
                Inline::Address { scheme, address } => {
                    self.open_tag("a");
                    self.attribute("href", &format!("{scheme}{address}"));
                    self.out.push('>');
                    escape(address, false, &mut self.out);
                    self.close_tag("a");
                }
                Inline::Link(link) => {
                    let (url, title) = self.link_target(&link, line)?;
                    self.open_tag("a");
                    self.attribute("href", url);
                    if let Some(title) = title {
                        self.attribute("title", title);
                    }
                    self.out.push('>');
                    let inside = NonNestables::in_link();
                    self.inline_markup(link.text, inside, deeper(depth, line)?, line)?;
                    self.close_tag("a");
                }
                Inline::Image(link) => {
                    let (url, title) = self.link_target(&link, line)?;
                    self.open_tag("img");
                    self.attribute("src", url);
                    self.attribute("alt", link.text);
                    if let Some(title) = title {
                        self.attribute("title", title);
                    }
                    self.out.push_str(" />");
                }
            }
        }
        Ok(())
    }

    /// The address and title of a link.
    fn link_target<'l>(
        &mut self,
        link: &'l inlines::Link,
        line: usize,
    ) -> Result<(&'l str, Option<&'l str>), String> {
        match &link.target {
            inlines::Target::Here { url, title } => Ok((url, *title)),
            inlines::Target::Defined(definition) => {
                let title = definition.title.as_deref();
                self.defined += definition.url.len() + title.map_or(0, str::len);
                if self.defined > DEFINED_LIMIT {
                    return Err(format!(
                        "line {line}: the links up to here take more than {} MiB from \
                         definitions such as `[name]: address`; make those shorter",
                        DEFINED_LIMIT / 1024 / 1024
                    ));
                }
                Ok((&definition.url, title))
            }
        }
    }

    /// `inlineText`, printed: two spaces before a line end make a break.
    ///
    /// Parsedown also looks for a `\` there. It never finds one, as a `\` that
    /// is no part of other markup ends its piece of text.
    fn inline_text(&mut self, text: &[u8]) {
        let wanted = if self.breaks { 0 } else { 2 };
        let mut start = 0;
        for end in memchr::memchr_iter(b'\n', text) {
            let line = &text[start..end];
            let spaces = line.iter().rev().take_while(|&&b| b == b' ').count();
            if spaces >= wanted {
                self.plain_text(&line[..line.len() - spaces]);
                self.out.push_str("<br />\n");
                start = end + 1;
            }
        }
        self.plain_text(&text[start..]);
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

/// One level below `depth`.
fn deeper(depth: usize, line: usize) -> Result<usize, String> {
    if depth >= DEPTH_LIMIT {
        return Err(format!(
            "line {line}: quotes, lists and other markup are more than {DEPTH_LIMIT} levels deep \
             in each other"
        ));
    }
    Ok(depth + 1)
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
