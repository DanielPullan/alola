//! The kinds of blocks. Each has a function that starts one, as Parsedown's
//! `block...` functions, and most have one that adds a line, as `block...Continue`.

use std::borrow::Cow;

use super::extra::{DefinitionList, FootnoteBlock, HtmlBlock, read_abbreviation, take_attributes};
use super::inlines::TagEnds;
use super::lines::{Line, SourceLine, is_trimmed};
use super::{Content, Definition, Element, Parser, Refused};

/// Parsedown's `$Block`, while lines are still added to it.
pub(super) struct Block<'t> {
    /// The blank lines since its last line.
    pub interrupted: usize,
    state: State<'t>,
}

enum State<'t> {
    Paragraph(Paragraph),
    Code(String),
    Comment {
        html: String,
        is_closed: bool,
    },
    FencedCode(FencedCode),
    List(List<'t>),
    Quote(Vec<SourceLine<'t>>),
    Markup(String),
    Table(Table<'t>),
    Footnote(FootnoteBlock<'t>),
    DefinitionList(DefinitionList<'t>),
    /// A whole element, for Parsedown Extra.
    Html(HtmlBlock),
    /// One that takes no more lines.
    Done(Element<'t>),
}

struct Paragraph {
    text: String,
    /// The number of its first line.
    line: usize,
    lines: usize,
}

struct FencedCode {
    marker: u8,
    opener_length: usize,
    /// The first word after the opening marks.
    language: Option<String>,
    text: String,
    is_complete: bool,
}

struct List<'t> {
    kind: ListKind,
    /// The indent of the last marker.
    indent: usize,
    /// The bytes of the first marker with the spaces after it.
    marker_width: usize,
    /// The first number, if it isn't 1.
    start: Option<String>,
    is_loose: bool,
    /// The lines of each item.
    items: Vec<Vec<SourceLine<'t>>>,
}

/// With the last byte of a marker, which is the same for the whole list.
#[derive(Clone, Copy)]
enum ListKind {
    Bullets(u8),
    Numbers(u8),
}

struct Table<'t> {
    /// The style of each column.
    styles: Vec<Option<&'static str>>,
    head: Element<'t>,
    rows: Vec<Element<'t>>,
}

/// A new block.
pub(super) enum Started<'t> {
    /// It comes after the one before it.
    New(Block<'t>),
    /// Parsedown's `identified`: it takes the place of the paragraph before it.
    Instead(Block<'t>),
}

#[derive(Clone, Copy)]
enum BlockType {
    Abbreviation,
    Comment,
    DefinitionList,
    FencedCode,
    Footnote,
    Header,
    List,
    Markup,
    Quote,
    Reference,
    Rule,
    SetextHeader,
    Table,
}

/// The `BlockTypes` that a line may start, by its first byte.
fn block_types(marker: u8, extra: bool) -> &'static [BlockType] {
    use BlockType::*;
    match marker {
        b'*' if extra => &[Rule, List, Abbreviation],
        b':' if extra => &[Table, DefinitionList],
        b'[' if extra => &[Footnote, Reference],
        b'#' => &[Header],
        b'*' => &[Rule, List],
        b'+' | b'0'..=b'9' => &[List],
        b'-' => &[SetextHeader, Table, Rule, List],
        b':' | b'|' => &[Table],
        b'<' => &[Comment, Markup],
        b'=' => &[SetextHeader],
        b'>' => &[Quote],
        b'[' => &[Reference],
        b'_' => &[Rule],
        b'`' | b'~' => &[FencedCode],
        _ => &[],
    }
}

/// Elements that are part of a text, and so don't start a block.
pub(super) const TEXT_LEVEL_ELEMENTS: &[&str] = &[
    "a", "br", "bdo", "abbr", "blink", "nextid", "acronym", "basefont", "b", "em", "big", "cite",
    "small", "spacer", "listing", "i", "rp", "del", "code", "strike", "marquee", "q", "rt", "ins",
    "font", "strong", "s", "tt", "kbd", "mark", "u", "xm", "sub", "nobr", "sup", "ruby", "var",
    "span", "wbr", "time",
];

impl<'t> Block<'t> {
    fn new(state: State<'t>) -> Self {
        Block {
            interrupted: 0,
            state,
        }
    }

    pub fn paragraph(line: &Line) -> Self {
        Block::new(State::Paragraph(Paragraph {
            text: line.text().to_owned(),
            line: line.number,
            lines: 1,
        }))
    }

    /// `paragraphContinue`. Whether this is a paragraph that takes the line.
    pub fn continue_paragraph(&mut self, line: &Line) -> bool {
        match &mut self.state {
            State::Paragraph(paragraph) if self.interrupted == 0 => {
                paragraph.text.push('\n');
                paragraph.text.push_str(line.text());
                paragraph.lines += 1;
                true
            }
            _ => false,
        }
    }

    /// `isBlockContinuable`.
    pub fn is_continuable(&self) -> bool {
        !matches!(self.state, State::Paragraph(_) | State::Done(_))
    }

    /// The paragraph that a line right below it may still change.
    fn open_paragraph(block: &mut Option<Self>) -> Option<&mut Paragraph> {
        match block {
            Some(Block {
                interrupted: 0,
                state: State::Paragraph(paragraph),
            }) => Some(paragraph),
            _ => None,
        }
    }

    /// `extractElement`.
    pub fn into_element(self) -> Element<'t> {
        match self.state {
            State::Paragraph(paragraph) => {
                Element::new("p", Content::Line(paragraph.text, paragraph.line))
            }
            State::Code(text) => pre(Element::new("code", Content::Text(text))),
            State::Comment { html, .. } | State::Markup(html) => Element::raw_html(html),
            State::FencedCode(fenced) => {
                let mut code = Element::new("code", Content::Text(fenced.text));
                if let Some(language) = fenced.language {
                    code.attributes = vec![("class", format!("language-{language}").into())];
                }
                pre(code)
            }
            State::List(list) => {
                let name = match list.kind {
                    ListKind::Bullets(_) => "ul",
                    ListKind::Numbers(_) => "ol",
                };
                let items = list.items.into_iter();
                let items = items.map(|lines| Element::new("li", Content::ListItem(lines)));
                let mut element = Element::new(name, Content::Elements(items.collect()));
                if let Some(start) = list.start {
                    element.attributes = vec![("start", start.into())];
                }
                element
            }
            State::Footnote(_) => Element::empty(),
            State::DefinitionList(list) => list.into_element(),
            State::Html(block) => Element::raw_html(block.into_html()),
            State::Quote(lines) => Element::new("blockquote", Content::Lines(lines)),
            State::Table(table) => {
                let head = Element::new("thead", Content::Elements(vec![table.head]));
                let body = Element::new("tbody", Content::Elements(table.rows));
                Element::new("table", Content::Elements(vec![head, body]))
            }
            State::Done(element) => element,
        }
    }
}

/// Parsedown has the code as the only `element` here, so without line ends.
fn pre(mut code: Element) -> Element {
    code.autobreak = Some(false);
    Element::new("pre", Content::Elements(vec![code]))
}

impl Parser {
    /// The block that `line` starts, if it is no plain text.
    pub(super) fn start_block<'t>(
        &mut self,
        line: &Line<'t>,
        current: &mut Option<Block<'t>>,
    ) -> Option<Started<'t>> {
        // It comes first for any line, as in `unmarkedBlockTypes`.
        if let Some(block) = block_code(line, current) {
            return Some(Started::New(block));
        }
        let block_types = block_types(line.marker(), self.extra);
        block_types.iter().find_map(|block_type| {
            let block = match block_type {
                BlockType::Abbreviation => self.block_abbreviation(line),
                BlockType::Comment => self.block_comment(line),
                BlockType::DefinitionList => {
                    return block_definition_list(line, current).map(Started::Instead);
                }
                BlockType::FencedCode => block_fenced_code(line),
                BlockType::Footnote => {
                    FootnoteBlock::start(line).map(|block| Block::new(State::Footnote(block)))
                }
                BlockType::Header => block_header(line, self.extra),
                BlockType::List => block_list(line, current),
                BlockType::Markup => self.block_markup(line),
                BlockType::Quote => block_quote(line),
                BlockType::Reference => self.block_reference(line),
                BlockType::Rule => block_rule(line),
                BlockType::SetextHeader => {
                    return block_setext_header(line, current, self.extra).map(Started::Instead);
                }
                BlockType::Table => return block_table(line, current).map(Started::Instead),
            };
            block.map(Started::New)
        })
    }

    /// Adds `line` to `block`. False if it is no part of it. The block is then
    /// as before.
    pub(super) fn continue_block<'t>(&mut self, line: &Line<'t>, block: &mut Block<'t>) -> bool {
        let interrupted = &mut block.interrupted;
        match &mut block.state {
            State::Code(text) => continue_code(line, text, interrupted),
            State::Comment { html, is_closed } => {
                if *is_closed {
                    return false;
                }
                // The blank lines are lost.
                html.push('\n');
                html.push_str(&line.body);
                *is_closed = line.text().contains("-->");
                true
            }
            State::FencedCode(fenced) => fenced.add(line, interrupted),
            State::List(list) => self.continue_list(line, list, interrupted),
            State::Quote(lines) => {
                if *interrupted > 0 {
                    return false;
                }
                lines.push(quoted(line).unwrap_or_else(|| line.from(line.indent)));
                true
            }
            State::Markup(html) => {
                if *interrupted > 0 {
                    return false;
                }
                html.push('\n');
                html.push_str(&line.body);
                true
            }
            State::Table(table) => *interrupted == 0 && table.add(line),
            State::Footnote(block) => block.add(line, *interrupted),
            State::DefinitionList(list) => list.add(line, interrupted),
            State::Html(block) => block.add(line, interrupted),
            State::Paragraph(_) | State::Done(_) => false,
        }
    }

    /// Called once, after the last line of a block.
    pub(super) fn complete_block(&mut self, block: &mut Block) -> Result<(), Refused> {
        match &mut block.state {
            // `blockListComplete`
            State::List(list) if list.is_loose => {
                for lines in &mut list.items {
                    if lines.last().is_none_or(|line| !line.text.is_empty()) {
                        lines.push(empty_line(lines));
                    }
                }
            }
            State::Footnote(block) => self.define_footnote(block),
            State::Html(block) => self.complete_html(block)?,
            _ => {}
        }
        Ok(())
    }

    fn block_abbreviation<'t>(&mut self, line: &Line) -> Option<Block<'t>> {
        let (name, meaning) = read_abbreviation(line.text())?;
        self.definitions.abbreviations.insert(name, meaning);
        Some(Block::new(State::Done(Element::empty())))
    }

    fn block_comment<'t>(&self, line: &Line<'t>) -> Option<Block<'t>> {
        if self.escape || !line.text().starts_with("<!--") {
            return None;
        }
        Some(Block::new(State::Comment {
            html: line.body.clone().into_owned(),
            is_closed: line.text().contains("-->"),
        }))
    }

    /// `blockListContinue`.
    fn continue_list<'t>(
        &mut self,
        line: &Line<'t>,
        list: &mut List<'t>,
        interrupted: &mut usize,
    ) -> bool {
        if *interrupted > 0 && list.items.last().is_none_or(Vec::is_empty) {
            return false;
        }
        let required_indent = list.indent + list.marker_width;
        if line.indent < required_indent {
            if let Some(content) = list.kind.next_item(line.text()) {
                list.end_paragraph(interrupted);
                list.indent = line.indent;
                list.items.push(vec![line.from(line.indent + content)]);
                return true;
            }
            if block_list(line, &None).is_some() {
                return false;
            }
        }
        // A definition is no part of the item, and blank lines before it still
        // count.
        if self.block_reference(line).is_some() {
            return true;
        }
        if line.indent >= required_indent {
            list.end_paragraph(interrupted);
            list.push(line.from(required_indent));
            return true;
        }
        if *interrupted == 0 {
            list.push(line.from(line.indent));
            return true;
        }
        false
    }

    fn block_markup<'t>(&self, line: &Line<'t>) -> Option<Block<'t>> {
        if self.escape {
            return None;
        }
        if self.extra {
            return HtmlBlock::start(line).map(|block| Block::new(State::Html(block)));
        }
        // Parsedown's pattern: ^<[\/]?+(\w*)(?:[ ]*+attribute)*+[ ]*+(\/)?>
        let text = line.text();
        let bytes = text.as_bytes();
        let name_start = if bytes.get(1) == Some(&b'/') { 2 } else { 1 };
        let is_name = |b: &&u8| b.is_ascii_alphanumeric() || **b == b'_';
        let word_end = name_start + bytes[name_start..].iter().take_while(is_name).count();
        let mut ends = TagEnds::default();
        let mut name_end = word_end;
        if ends.find(bytes, word_end).is_none() {
            // The name can be shorter, and then an attribute starts inside of the
            // word: `<my-tag>` has the name `m`. It starts with no digit. If that
            // isn't right, no shorter name is.
            let word = &bytes[name_start..word_end];
            name_end = name_start + word.iter().rposition(|b| !b.is_ascii_digit())?;
            ends.find(bytes, name_end)?;
        }
        let name = text[name_start..name_end].to_ascii_lowercase();
        if TEXT_LEVEL_ELEMENTS.contains(&name.as_str()) {
            return None;
        }
        Some(Block::new(State::Markup(text.to_owned())))
    }

    fn block_reference<'t>(&mut self, line: &Line) -> Option<Block<'t>> {
        let (name, definition, is_near_limit) = read_reference(line.text())?;
        if is_near_limit {
            self.doubt(line.number, NEAR_LIMIT);
        }
        self.definitions.references.insert(name, definition);
        Some(Block::new(State::Done(Element::empty())))
    }
}

fn block_code<'t>(line: &Line, current: &mut Option<Block>) -> Option<Block<'t>> {
    if line.indent < 4 || Block::open_paragraph(current).is_some() {
        return None;
    }
    Some(Block::new(State::Code(line.body[4..].to_owned())))
}

fn continue_code(line: &Line, text: &mut String, interrupted: &mut usize) -> bool {
    if line.indent < 4 {
        return false;
    }
    push_line_ends(text, interrupted);
    text.push('\n');
    text.push_str(&line.body[4..]);
    true
}

/// A line end for each blank line.
fn push_line_ends(text: &mut String, interrupted: &mut usize) {
    text.extend(std::iter::repeat_n('\n', *interrupted));
    *interrupted = 0;
}

fn block_fenced_code<'t>(line: &Line) -> Option<Block<'t>> {
    let marker = line.marker();
    let info = line.text().trim_start_matches(char::from(marker));
    let opener_length = line.text().len() - info.len();
    let info = info.trim_matches([' ', '\t']);
    if opener_length < 3 || info.contains('`') {
        return None;
    }
    let language = info.split([' ', '\t', '\n', '\u{c}', '\r']).next();
    Some(Block::new(State::FencedCode(FencedCode {
        marker,
        opener_length,
        language: language.filter(|_| !info.is_empty()).map(str::to_owned),
        text: String::new(),
        is_complete: false,
    })))
}

impl FencedCode {
    /// `blockFencedCodeContinue`.
    fn add(&mut self, line: &Line, interrupted: &mut usize) -> bool {
        if self.is_complete {
            return false;
        }
        push_line_ends(&mut self.text, interrupted);
        let rest = line.text().trim_start_matches(char::from(self.marker));
        if line.text().len() - rest.len() >= self.opener_length
            && rest.trim_end_matches(' ').is_empty()
        {
            // The line end before the first line. Without the closing marks it
            // stays.
            if !self.text.is_empty() {
                self.text.remove(0);
            }
            self.is_complete = true;
        } else {
            self.text.push('\n');
            self.text.push_str(&line.body);
        }
        true
    }
}

fn block_header<'t>(line: &Line, extra: bool) -> Option<Block<'t>> {
    let text = line.text();
    let level = text.len() - text.trim_start_matches('#').len();
    let name = *["h1", "h2", "h3", "h4", "h5", "h6"].get(level.checked_sub(1)?)?;
    let mut text = text.trim_matches('#').trim_matches(' ').to_owned();
    let mut attributes = Vec::new();
    if extra {
        attributes = take_attributes(&mut text, &[' ', '#']);
    }
    let mut element = Element::new(name, Content::Line(text, line.number));
    element.attributes = attributes;
    Some(Block::new(State::Done(element)))
}

/// `current` is what comes before the list.
fn block_list<'t>(line: &Line<'t>, current: &Option<Block>) -> Option<Block<'t>> {
    let text = line.text();
    let bytes = text.as_bytes();
    let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
    let (kind, marker_length) = match (digits, bytes.get(digits)?) {
        (0, &marker @ (b'*' | b'+' | b'-')) => (ListKind::Bullets(marker), 1),
        (1..=9, &marker @ (b'.' | b')')) => (ListKind::Numbers(marker), digits + 1),
        _ => return None,
    };
    let rest = &text[marker_length..];
    let spaces = rest.len() - rest.trim_start_matches(' ').len();
    // More spaces belong to code in the item.
    let marker_width = match spaces {
        0 if !rest.is_empty() => return None,
        1..=4 => marker_length + spaces,
        _ => marker_length + 1,
    };
    let mut start = None;
    if digits > 0 {
        let number = match text[..digits].trim_start_matches('0') {
            "" => "0",
            number => number,
        };
        if number != "1" {
            // Such a list can't interrupt a paragraph.
            if let Some(block) = current
                && block.interrupted == 0
                && matches!(block.state, State::Paragraph(_))
            {
                return None;
            }
            start = Some(number.to_owned());
        }
    }
    let content = line.from(line.indent + marker_width);
    // PHP takes "0" for empty as well.
    let is_empty = matches!(&*content.text, "" | "0");
    Some(Block::new(State::List(List {
        kind,
        indent: line.indent,
        marker_width,
        start,
        is_loose: false,
        items: vec![if is_empty { Vec::new() } else { vec![content] }],
    })))
}

impl ListKind {
    /// Where the content of the item starts, if `text` is one of this list.
    fn next_item(self, text: &str) -> Option<usize> {
        let bytes = text.as_bytes();
        let (marker, digits) = match self {
            ListKind::Bullets(marker) => (marker, 0),
            ListKind::Numbers(marker) => {
                let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
                (marker, Some(digits).filter(|&count| count > 0)?)
            }
        };
        if bytes.get(digits) != Some(&marker) {
            return None;
        }
        let rest = &text[digits + 1..];
        let content = rest.trim_start_matches(' ');
        (rest.is_empty() || content.len() < rest.len()).then(|| text.len() - content.len())
    }
}

impl<'t> List<'t> {
    fn push(&mut self, line: SourceLine<'t>) {
        if let Some(lines) = self.items.last_mut() {
            lines.push(line);
        }
    }

    /// Hands blank lines on to the last item. They make the list a loose one.
    fn end_paragraph(&mut self, interrupted: &mut usize) {
        if *interrupted > 0 {
            if let Some(lines) = self.items.last_mut() {
                lines.push(empty_line(lines));
            }
            self.is_loose = true;
            *interrupted = 0;
        }
    }
}

/// An empty line after `lines`.
fn empty_line<'t>(lines: &[SourceLine]) -> SourceLine<'t> {
    SourceLine {
        number: lines.last().map_or(1, |line| line.number),
        text: Cow::Borrowed(""),
    }
}

fn block_quote<'t>(line: &Line<'t>) -> Option<Block<'t>> {
    Some(Block::new(State::Quote(vec![quoted(line)?])))
}

/// What comes after the `>` and a space.
fn quoted<'t>(line: &Line<'t>) -> Option<SourceLine<'t>> {
    let rest = line.text().strip_prefix('>')?;
    let start = line.indent + if rest.starts_with(' ') { 2 } else { 1 };
    Some(line.from(start))
}

fn block_rule<'t>(line: &Line) -> Option<Block<'t>> {
    let (marker, bytes) = (line.marker(), line.text().as_bytes());
    let is_rule = bytes.iter().all(|&b| b == marker || b == b' ')
        && bytes.iter().filter(|&&b| b == marker).count() >= 3;
    is_rule.then(|| Block::new(State::Done(Element::new("hr", Content::Nothing))))
}

fn block_setext_header<'t>(
    line: &Line,
    current: &mut Option<Block>,
    extra: bool,
) -> Option<Block<'t>> {
    let paragraph = Block::open_paragraph(current)?;
    let marker = char::from(line.marker());
    let rest = line.text().trim_end_matches(' ').trim_end_matches(marker);
    if line.indent >= 4 || !rest.is_empty() {
        return None;
    }
    let name = if marker == '=' { "h1" } else { "h2" };
    let mut text = std::mem::take(&mut paragraph.text);
    let mut attributes = Vec::new();
    if extra {
        attributes = take_attributes(&mut text, &[' ']);
    }
    let mut element = Element::new(name, Content::Line(text, paragraph.line));
    element.attributes = attributes;
    Some(Block::new(State::Done(element)))
}

/// The paragraph has the terms. Blank lines may come after it.
fn block_definition_list<'t>(line: &Line<'t>, current: &Option<Block>) -> Option<Block<'t>> {
    let block = current.as_ref()?;
    let State::Paragraph(paragraph) = &block.state else {
        return None;
    };
    let list = DefinitionList::start(&paragraph.text, paragraph.line, line, block.interrupted);
    Some(Block::new(State::DefinitionList(list)))
}

/// How many steps PHP may take for a definition. The count here was right to about
/// ten for all that were tried, so a warning in this range is on the safe side.
const REFERENCE_STEPS: std::ops::Range<usize> = 999_000..1_001_000;

const NEAR_LIMIT: &str = "this definition of a link is so long that Pico may show it as text, and \
     the page may differ from Pico's";

/// The parts of `^\[(.+?)\]:[ ]*+<?(\S+?)>?(?:[ ]+["'(](.+)["')])?[ ]*+$`.
///
/// PHP gives up after `REFERENCE_STEPS`, and there is no definition then. The last
/// part of the answer is whether that is so close that nobody can tell.
fn read_reference(text: &str) -> Option<(&str, Definition, bool)> {
    let bytes = text.as_bytes();
    if bytes[0] != b'[' {
        return None;
    }
    let is_space = |b: u8| matches!(b, b' ' | b'\t'..=b'\r');
    let last = text.trim_end_matches(' ').len();
    // Where the address after the last `]:` ended, and the title after it if
    // that was right. Many `]:` can have the same one.
    let mut address_end = 0;
    let mut title = None;
    let mut steps = 0;
    let mut title_steps = 0;
    // The marks at which a title can end, all of them and those up to `address_end`.
    let mut marks = (None, 0);
    // The name may have such marks in it, but not at its start.
    let after_first = bytes.get(2..)?;
    for name_end in memchr::memmem::find_iter(after_first, "]:").map(|at| at + 2) {
        let mut start = name_end + 2;
        if start >= address_end {
            start += bytes[start..].iter().take_while(|&&b| b == b' ').count();
            let length = bytes[start..].iter().take_while(|&&b| !is_space(b)).count();
            if length == 0 {
                continue;
            }
            let from = std::mem::replace(&mut address_end, start + length);
            title = read_title(text, address_end, last);
            title_steps = 0;
            let quoted = text[address_end..].trim_start_matches(' ');
            if quoted.len() < text.len() - address_end && quoted.starts_with(['"', '\'', '(']) {
                // It goes to the end of the line, and then back to the last mark that
                // is right.
                title_steps = text.len() - last;
                if title.is_none() {
                    let count = |bytes: &[u8]| {
                        let is_mark = |b: &&u8| matches!(b, b'"' | b'\'' | b')');
                        bytes.iter().filter(is_mark).count()
                    };
                    marks.1 += count(&bytes[from..address_end]);
                    let all = *marks.0.get_or_insert_with(|| count(bytes));
                    title_steps = quoted.len() + 2 * (all - marks.1);
                }
            }
        }
        steps += 3 + 4 * (address_end - start) + title_steps;
        if name_end + steps > REFERENCE_STEPS.end {
            return None;
        }
        let Some(title) = title else { continue };
        let mut url = &text[start..address_end];
        if url.len() > 1 {
            url = url.strip_prefix('<').unwrap_or(url);
        }
        if url.len() > 1 {
            url = url.strip_suffix('>').unwrap_or(url);
        }
        let definition = Definition {
            url: url.to_owned(),
            title: title.map(str::to_owned),
        };
        let is_near_limit = name_end + steps > REFERENCE_STEPS.start;
        return Some((&text[1..name_end], definition, is_near_limit));
    }
    None
}

/// The title from the byte `at` on, if there is nothing else. `last` is where
/// the spaces at the end start.
fn read_title(text: &str, at: usize, last: usize) -> Option<Option<&str>> {
    if at >= last {
        return Some(None);
    }
    let quoted = text[at..last].trim_start_matches(' ');
    if quoted.len() == last - at {
        return None;
    }
    let title = quoted.strip_prefix(['"', '\'', '('])?;
    let title = title.strip_suffix(['"', '\'', ')'])?;
    (!title.is_empty()).then_some(Some(title))
}

fn block_table<'t>(line: &Line, current: &mut Option<Block>) -> Option<Block<'t>> {
    let paragraph = Block::open_paragraph(current)?;
    let text = line.text();
    if paragraph.lines > 1
        || !text.bytes().all(|b| b" -:|".contains(&b))
        || !(text.contains(['|', ':']) || paragraph.text.contains('|'))
    {
        return None;
    }
    let mut styles = Vec::new();
    for cell in text.trim_matches(is_trimmed).trim_matches('|').split('|') {
        let cell = cell.trim_matches(is_trimmed);
        styles.push(match (cell.starts_with(':'), cell.ends_with(':')) {
            _ if cell.is_empty() => return None,
            (true, true) => Some("text-align: center;"),
            (true, false) => Some("text-align: left;"),
            (false, true) => Some("text-align: right;"),
            (false, false) => None,
        });
    }
    let header = paragraph.text.trim_matches(is_trimmed).trim_matches('|');
    if header.split('|').count() != styles.len() {
        return None;
    }
    let head = row("th", header.split('|'), &styles, paragraph.line);
    Some(Block::new(State::Table(Table {
        styles,
        head,
        rows: Vec::new(),
    })))
}

/// A `<tr>`. Cells beyond the last column are left out.
fn row<'c, 't>(
    name: &'static str,
    cells: impl Iterator<Item = &'c str>,
    styles: &[Option<&'static str>],
    line: usize,
) -> Element<'t> {
    let cells = cells.zip(styles).map(|(cell, style)| {
        let text = cell.trim_matches(is_trimmed).to_owned();
        let mut cell = Element::new(name, Content::Line(text, line));
        if let Some(style) = style {
            cell.attributes = vec![("style", Cow::Borrowed(*style))];
        }
        cell
    });
    Element::new("tr", Content::Elements(cells.collect()))
}

impl Table<'_> {
    /// `blockTableContinue`.
    fn add(&mut self, line: &Line) -> bool {
        let text = line.text();
        if self.styles.len() != 1 && !text.contains('|') {
            return false;
        }
        let cells = Cells(text.trim_matches(is_trimmed).trim_matches('|'));
        self.rows.push(row("td", cells, &self.styles, line.number));
        true
    }
}

/// The matches of ``(?:(\\[|])|[^|`]|`[^`]++`|`)++``: cells that aren't empty.
/// A `|` in code, or after a `\`, doesn't end one.
struct Cells<'c>(&'c str);

impl<'c> Iterator for Cells<'c> {
    type Item = &'c str;

    fn next(&mut self) -> Option<&'c str> {
        let text = self.0.trim_start_matches('|');
        let bytes = text.as_bytes();
        let mut end = 0;
        loop {
            let Some(found) = memchr::memchr3(b'|', b'`', b'\\', &bytes[end..]) else {
                end = bytes.len();
                break;
            };
            end += found;
            end += match bytes[end] {
                b'|' => break,
                b'\\' if bytes.get(end + 1) == Some(&b'|') => 2,
                b'`' => match memchr::memchr(b'`', &bytes[end + 1..]) {
                    Some(length) if length > 0 => length + 2,
                    _ => 1,
                },
                _ => 1,
            };
        }
        self.0 = &text[end..];
        (end > 0).then(|| &text[..end])
    }
}
