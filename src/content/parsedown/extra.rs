//! Parsedown Extra 0.8.0-beta-1: what it adds to Parsedown.
//!
//! It is a port of <https://github.com/erusev/parsedown-extra>, made like that of
//! Parsedown in the other files, and has the same author and licence. `dom.rs`
//! has its `processTag`.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};

use super::blocks::TEXT_LEVEL_ELEMENTS;
use super::inlines::{TagEnds, is_word};
use super::lines::{Line, SourceLine, is_trimmed};
use super::{Content, Element, Parser, READ_LIMIT, Refused};

/// PHP's `preg_match` gives up on a list with more attributes, and it stays text.
const ATTRIBUTES: usize = 4914;

/// What it takes to look for one word among the abbreviations, and to print one, in
/// bytes that could be read in that time.
const WORD_COST: usize = 2;
const PLACE_COST: usize = 24;

/// Elements without an end tag. Only in small letters.
const VOID_ELEMENTS: &[&str] = &[
    "area", "base", "br", "col", "command", "embed", "hr", "img", "input", "link", "meta", "param",
    "source",
];

pub(super) type Attributes = Vec<(&'static str, Cow<'static, str>)>;

/// `((?:[#.][-\w]+[ ]*)+)}`, right after the `{`: the attributes, and the end.
pub(super) fn read_attributes(text: &str) -> Option<(Attributes, usize)> {
    let bytes = text.as_bytes();
    let mut end = 0;
    let mut count = 0;
    while let Some(b'#' | b'.') = bytes.get(end) {
        let name = &bytes[end + 1..];
        let length = name.iter().take_while(|&&b| is_word(b) || b == b'-');
        let length = length.count();
        if length == 0 {
            return None;
        }
        end += 1 + length;
        end += bytes[end..].iter().take_while(|&&b| b == b' ').count();
        count += 1;
    }
    if count == 0 || count > ATTRIBUTES || bytes.get(end) != Some(&b'}') {
        return None;
    }
    // `parseAttributeData`. Only blanks separate them, so `.a.b` is one class.
    let mut id = None;
    let mut classes = Vec::new();
    for attribute in text[..end].split(' ').filter(|part| !part.is_empty()) {
        match attribute.strip_prefix('#') {
            Some(name) => id = Some(name),
            None => classes.push(&attribute[1..]),
        }
    }
    let mut attributes = Attributes::new();
    if let Some(id) = id {
        attributes.push(("id", id.to_owned().into()));
    }
    if !classes.is_empty() {
        attributes.push(("class", classes.join(" ").into()));
    }
    Some((attributes, end + 1))
}

/// Takes the attributes off the end of a heading. `before` is what goes with them.
pub(super) fn take_attributes(text: &mut String, before: &[char]) -> Attributes {
    let trimmed = text.trim_end_matches(' ');
    let Some(start) = trimmed.rfind('{') else {
        return Attributes::new();
    };
    match read_attributes(&trimmed[start + 1..]) {
        Some((attributes, length)) if start + 1 + length == trimmed.len() => {
            let length = text[..start].trim_end_matches(before).len();
            text.truncate(length);
            attributes
        }
        _ => Attributes::new(),
    }
}

/// `^\*\[(.+?)\]:[ ]*(.+?)[ ]*$`
pub(super) fn read_abbreviation(text: &str) -> Option<(&str, &str)> {
    let (name, meaning) = split_label(text.strip_prefix("*[")?)?;
    let trimmed = meaning.trim_matches(' ');
    match trimmed {
        // One blank is left if there is nothing else.
        "" if meaning.is_empty() => None,
        "" => Some((name, " ")),
        meaning => Some((name, meaning)),
    }
}

/// `^\[\^(.+?)\]:[ ]?(.*)$`
fn read_footnote(text: &str) -> Option<(&str, &str)> {
    let (label, text) = split_label(text.strip_prefix("[^")?)?;
    Some((label, text.strip_prefix(' ').unwrap_or(text)))
}

/// `^(.+?)\]:(.*)$`
fn split_label(text: &str) -> Option<(&str, &str)> {
    let end = 1 + memchr::memmem::find(text.as_bytes().get(1..)?, b"]:")?;
    Some((&text[..end], &text[end + 2..]))
}

/// `DefinitionData['Abbreviation']`
#[derive(Debug, Default)]
pub(super) struct Abbreviations {
    /// Each with its meaning, in the order in which they are looked for.
    all: Vec<(String, String)>,
    by_name: HashMap<String, usize>,
    /// By the first run of the name. See `find`.
    by_start: HashMap<Vec<u8>, Vec<usize>>,
}

/// A place where an abbreviation was found.
struct Place {
    start: usize,
    end: usize,
    /// Its place in `all`.
    which: usize,
}

impl Abbreviations {
    pub fn insert(&mut self, name: &str, meaning: &str) {
        if let Some(&at) = self.by_name.get(name) {
            self.all[at].1 = meaning.to_owned();
            return;
        }
        let at = self.all.len();
        self.all.push((name.to_owned(), meaning.to_owned()));
        self.by_name.insert(name.to_owned(), at);
        let start = &name.as_bytes()[..run_end(name.as_bytes(), 0)];
        self.by_start.entry(start.to_owned()).or_default().push(at);
    }

    /// Where `/\bname\b/` matches for each name, one after the other. What was found
    /// cuts the text into pieces, and the next name is looked for in each of them.
    ///
    /// A `\b` is where a run of letters, or of other bytes, ends and the next one
    /// starts. So a name can only be at the start of a run, and starts with all of
    /// it. That finds them without going through the text for each name. `cost` is
    /// what that takes, and the search ends as soon as it is more than `most`.
    fn find(&self, text: &[u8], most: usize, cost: &mut usize) -> Vec<Place> {
        let mut places = Vec::new();
        let mut start = 0;
        while start < text.len() {
            let end = run_end(text, start);
            *cost += WORD_COST;
            let names = self.by_start.get(&text[start..end]);
            for &which in names.into_iter().flatten() {
                let name = self.all[which].0.as_bytes();
                *cost += WORD_COST + name.len() / 16;
                if *cost > most {
                    return Vec::new();
                }
                if text[start..].starts_with(name) {
                    let end = start + name.len();
                    if end == text.len() || is_word(text[end - 1]) != is_word(text[end]) {
                        *cost += PLACE_COST;
                        places.push(Place { start, end, which });
                    }
                }
            }
            start = end;
        }
        places.sort_by_key(|place| (place.which, place.start));
        // At the end of a piece, only a letter makes a `\b`.
        let mut cuts = BTreeSet::from([0, text.len()]);
        places.retain(|&Place { start, end, .. }| {
            let is_whole = cuts.range(start + 1..end).next().is_none()
                && (is_word(text[start]) || !cuts.contains(&start))
                && (is_word(text[end - 1]) || !cuts.contains(&end));
            if is_whole {
                cuts.extend([start, end]);
            }
            is_whole
        });
        // One inside of another comes after it.
        places.sort_by_key(|place| (place.start, std::cmp::Reverse(place.end)));
        places
    }
}

/// The end of the run of letters, or of other bytes, that starts at `start`.
fn run_end(text: &[u8], start: usize) -> usize {
    let is_letters = is_word(text[start]);
    let rest = &text[start..];
    let length = rest.iter().position(|&b| is_word(b) != is_letters);
    start + length.unwrap_or(rest.len())
}

/// `DefinitionData['Footnote']`
#[derive(Debug, Default)]
pub(super) struct Footnotes {
    by_label: HashMap<String, Footnote>,
    /// The lengths of the labels, to tell without reading that one isn't there.
    lengths: HashSet<usize>,
}

#[derive(Debug)]
struct Footnote {
    lines: Vec<SourceLine<'static>>,
    /// How many marks led to it.
    count: usize,
    /// From the first of them.
    number: Option<usize>,
}

/// A footnote while lines are still added to it.
pub(super) struct FootnoteBlock<'t> {
    label: String,
    lines: Vec<SourceLine<'t>>,
}

impl<'t> FootnoteBlock<'t> {
    /// `blockFootnote`
    pub fn start(line: &Line<'t>) -> Option<Self> {
        let (label, text) = read_footnote(line.text())?;
        Some(FootnoteBlock {
            label: label.to_owned(),
            lines: vec![line.from(line.body.len() - text.len())],
        })
    }

    /// `blockFootnoteContinue`. After the first blank line it takes all others for
    /// ones after a blank line too, as Parsedown Extra forgets to reset that.
    pub fn add(&mut self, line: &Line<'t>, interrupted: usize) -> bool {
        if read_footnote(line.text()).is_some() || interrupted > 0 && line.indent < 4 {
            return false;
        }
        if interrupted > 0 {
            self.lines.push(line.from(line.body.len()));
        }
        self.lines.push(line.from(line.indent));
        true
    }
}

/// A definition list while lines are still added to it.
pub(super) struct DefinitionList<'t> {
    /// Each line of the paragraph before it, and its number.
    terms: Vec<(String, usize)>,
    definitions: Vec<Definition<'t>>,
}

struct Definition<'t> {
    lines: Vec<SourceLine<'t>>,
    /// Whether there are blocks in it, and not only text.
    has_blocks: bool,
}

impl<'t> DefinitionList<'t> {
    /// `blockDefinitionList`. The paragraph starts on the line `first`.
    pub fn start(paragraph: &str, first: usize, line: &Line<'t>, interrupted: usize) -> Self {
        let terms = paragraph.split('\n').map(str::to_owned);
        let mut list = DefinitionList {
            terms: terms.zip(first..).collect(),
            definitions: Vec::new(),
        };
        list.define(line, interrupted);
        list
    }

    /// `addDdElement`
    fn define(&mut self, line: &Line<'t>, interrupted: usize) {
        let text = line.text()[1..].trim_start_matches(is_trimmed);
        let mut text = line.from(line.body.len() - text.len());
        text.text = match text.text {
            Cow::Borrowed(text) => text.trim_end_matches(is_trimmed).into(),
            Cow::Owned(text) => text.trim_end_matches(is_trimmed).to_owned().into(),
        };
        self.definitions.push(Definition {
            lines: vec![text],
            has_blocks: interrupted > 0,
        });
    }

    /// `blockDefinitionListContinue`
    pub fn add(&mut self, line: &Line<'t>, interrupted: &mut usize) -> bool {
        if line.marker() == b':' {
            self.define(line, *interrupted);
            *interrupted = 0;
            return true;
        }
        if *interrupted > 0 && line.indent == 0 {
            return false;
        }
        if let Some(last) = self.definitions.last_mut() {
            if *interrupted > 0 {
                last.has_blocks = true;
                let blank = || line.from(line.body.len());
                last.lines.extend([blank(), blank()]);
                *interrupted = 0;
            }
            last.lines.push(line.from(line.indent.min(4)));
        }
        true
    }

    pub fn into_element(self) -> Element<'t> {
        let terms = self.terms.into_iter();
        let terms = terms.map(|(term, line)| Element::new("dt", Content::Line(term, line)));
        let definitions = self.definitions.into_iter().map(|definition| {
            let lines = definition.lines;
            let content = if definition.has_blocks {
                Content::Document(lines)
            } else {
                let number = lines.first().map_or(1, |line| line.number);
                let lines: Vec<&str> = lines.iter().map(|line| &*line.text).collect();
                Content::Line(lines.join("\n"), number)
            };
            Element::new("dd", content)
        });
        Element::new("dl", Content::Elements(terms.chain(definitions).collect()))
    }
}

/// An HTML element while lines are still added to it.
pub(super) struct HtmlBlock {
    /// As it is written.
    name: String,
    /// How many of the same name are open inside of it.
    depth: usize,
    is_closed: bool,
    is_void: bool,
    html: String,
    /// The number of each line.
    numbers: Vec<usize>,
}

impl HtmlBlock {
    /// `blockMarkup`: `^<(\w[\w-]*)(?:[ ]*attribute)*[ ]*(\/)?>`
    pub fn start(line: &Line) -> Option<Self> {
        let text = line.text();
        let bytes = text.as_bytes();
        let is_name = |b: &&u8| is_word(**b) || **b == b'-';
        let mut name_end = 1 + bytes[1..].iter().take_while(is_name).count();
        if !bytes.get(1).is_some_and(|&b| is_word(b)) {
            return None;
        }
        let mut ends = TagEnds::default();
        let tag = ends.find(bytes, name_end).or_else(|| {
            // The name can be shorter, if an attribute can start inside of it. If that
            // isn't right, no shorter name is.
            let is_start = |b: &u8| b.is_ascii_alphabetic() || *b == b'_';
            name_end = 2 + bytes[2..name_end].iter().rposition(is_start)?;
            ends.find(bytes, name_end)
        })?;
        let name = &text[1..name_end];
        let lower_name = name.to_ascii_lowercase();
        if TEXT_LEVEL_ELEMENTS.contains(&&*lower_name) {
            return None;
        }
        let is_void = tag.closes_itself || VOID_ELEMENTS.contains(&name);
        let rest = &text[tag.end..];
        let is_alone = rest.trim_matches(is_trimmed).is_empty();
        if is_void && !is_alone {
            return None;
        }
        Some(HtmlBlock {
            is_closed: is_void || !is_alone && ends_element(rest, name),
            is_void,
            name: name.to_owned(),
            depth: 0,
            html: text.to_owned(),
            numbers: vec![line.number],
        })
    }

    /// `blockMarkupContinue`
    pub fn add(&mut self, line: &Line, interrupted: &mut usize) -> bool {
        if self.is_closed {
            return false;
        }
        let text = line.text();
        let name_end = 1 + self.name.len();
        let starts = text.as_bytes()[0] == b'<'
            && text
                .get(1..name_end)
                .is_some_and(|name| name.eq_ignore_ascii_case(&self.name));
        if starts
            && let Some(tag) = TagEnds::default().find(text.as_bytes(), name_end)
            && !tag.closes_itself
        {
            self.depth += 1;
        }
        if ends_element(text, &self.name) {
            match self.depth.checked_sub(1) {
                Some(depth) => self.depth = depth,
                None => self.is_closed = true,
            }
        }
        // One blank line is left of any number.
        if *interrupted > 0 {
            self.html.push('\n');
            self.numbers.push(line.number);
            *interrupted = 0;
        }
        self.html.push('\n');
        self.html.push_str(&line.body);
        self.numbers.push(line.number);
        true
    }

    pub fn into_html(self) -> String {
        self.html
    }
}

/// `<\/name>[ ]*$`, without regard to case.
fn ends_element(text: &str, name: &str) -> bool {
    let end = || {
        let text = text.trim_end_matches(' ').strip_suffix('>')?.as_bytes();
        let start = text.len().checked_sub(name.len() + 2)?;
        Some(&text[start..])
    };
    end()
        .is_some_and(|end| end.starts_with(b"</") && end[2..].eq_ignore_ascii_case(name.as_bytes()))
}

/// A mark such as `[^1]` in a text.
pub(super) struct FootnoteMark<'t> {
    label: &'t str,
    count: usize,
    number: usize,
}

impl Parser {
    /// `blockFootnoteComplete`
    pub(super) fn define_footnote(&mut self, block: &mut FootnoteBlock) {
        let lines = std::mem::take(&mut block.lines).into_iter();
        let footnote = Footnote {
            lines: lines.map(SourceLine::into_owned).collect(),
            count: 0,
            number: None,
        };
        let label = std::mem::take(&mut block.label);
        let footnotes = &mut self.definitions.footnotes;
        footnotes.lengths.insert(label.len());
        footnotes.by_label.insert(label, footnote);
    }

    /// `blockMarkupComplete`
    pub(super) fn complete_html(&mut self, block: &mut HtmlBlock) -> Result<(), Refused> {
        if !block.is_void {
            block.html = self.process_tag(&block.html, &block.numbers)?;
        }
        Ok(())
    }

    /// `inlineFootnoteMarker`, once its label is known.
    pub(super) fn footnote_mark<'t>(&mut self, label: &'t str) -> Option<FootnoteMark<'t>> {
        let footnotes = &mut self.definitions.footnotes;
        if !footnotes.lengths.contains(&label.len()) {
            return None;
        }
        let footnote = footnotes.by_label.get_mut(label)?;
        footnote.count += 1;
        let number = *footnote.number.get_or_insert_with(|| {
            self.footnote_count += 1;
            self.footnote_count
        });
        Some(FootnoteMark {
            label,
            count: footnote.count,
            number,
        })
    }

    pub(super) fn print_mark(&mut self, mark: &FootnoteMark) {
        let FootnoteMark {
            label,
            count,
            number,
        } = mark;
        self.open_tag("sup");
        self.attribute("id", &format!("fnref{count}:{label}"));
        self.out.push('>');
        self.open_tag("a");
        self.attribute("href", &format!("#fn:{label}"));
        self.attribute("class", "footnote-ref");
        self.out.push('>');
        self.out.push_str(&number.to_string());
        self.close_tag("a");
        self.close_tag("sup");
    }

    /// `buildFootnoteElement`. `None` if the text defines no footnotes. One that no
    /// mark led to is left out, but the list is there.
    pub(super) fn footnotes(&mut self) -> Result<Option<Element<'static>>, Refused> {
        let footnotes = &mut self.definitions.footnotes.by_label;
        if footnotes.is_empty() {
            return Ok(None);
        }
        let mut items = Vec::new();
        // Pico only forgets the definitions when it reads the text of one.
        if footnotes.values().any(|footnote| footnote.number.is_some()) {
            let mut used: Vec<(String, Footnote)> = std::mem::take(footnotes).into_iter().collect();
            used.retain(|(_, footnote)| footnote.number.is_some());
            used.sort_by_key(|(_, footnote)| footnote.number);
            for (label, footnote) in used {
                let mut elements = self.document(footnote.lines)?;
                let mut links = back_links(&label, footnote.count);
                match elements.last_mut() {
                    Some(last) if last.name == Some("p") => {
                        last.name = None;
                        let space = Content::RawHtml("&#160;".into());
                        let text = std::mem::replace(last, Element::new("p", Content::Nothing));
                        links.splice(0..0, [text, Element::nameless(space)]);
                        last.content = Content::Elements(links);
                    }
                    _ => elements.push(Element::new("p", Content::Elements(links))),
                }
                let mut item = Element::new("li", Content::Elements(elements));
                item.attributes = vec![("id", format!("fn:{label}").into())];
                items.push(item);
            }
        }
        let list = Element::new("ol", Content::Elements(items));
        let rule = Element::new("hr", Content::Nothing);
        let mut element = Element::new("div", Content::Elements(vec![rule, list]));
        element.attributes = vec![("class", "footnotes".into())];
        Ok(Some(element))
    }

    /// `inlineText` with its abbreviations, for a piece without a break.
    pub(super) fn text_with_abbreviations(
        &mut self,
        text: &[u8],
        line: usize,
    ) -> Result<(), Refused> {
        if self.definitions.abbreviations.all.is_empty() || text.is_empty() {
            self.plain_text(text);
            return Ok(());
        }
        let mut cost = 0;
        let left = READ_LIMIT.saturating_sub(self.read_again);
        let places = self.definitions.abbreviations.find(text, left, &mut cost);
        self.count_read(cost, line)?;
        let mut open: Vec<usize> = Vec::new();
        let mut at = 0;
        for place in places {
            at = self.close_abbreviations(&mut open, text, at, place.start);
            self.plain_text(&text[at..place.start]);
            at = place.start;
            let meaning = std::mem::take(&mut self.definitions.abbreviations.all[place.which].1);
            self.count_defined(meaning.len(), line)?;
            self.open_tag("abbr");
            self.attribute("title", &meaning);
            self.out.push('>');
            self.definitions.abbreviations.all[place.which].1 = meaning;
            open.push(place.end);
        }
        at = self.close_abbreviations(&mut open, text, at, text.len());
        self.plain_text(&text[at..]);
        Ok(())
    }

    /// Ends those that end up to `until`. `open` has their ends, the inner ones last.
    fn close_abbreviations(
        &mut self,
        open: &mut Vec<usize>,
        text: &[u8],
        mut at: usize,
        until: usize,
    ) -> usize {
        while let Some(&end) = open.last()
            && end <= until
        {
            self.plain_text(&text[at..end]);
            self.close_tag("abbr");
            at = end;
            open.pop();
        }
        at
    }
}

/// The links from a footnote back to its marks.
fn back_links(label: &str, count: usize) -> Vec<Element<'static>> {
    let mut links = Vec::with_capacity(2 * count);
    for number in 1..=count {
        if number > 1 {
            links.push(Element::nameless(Content::Text(" ".into())));
        }
        let mut link = Element::new("a", Content::RawHtml("&#8617;".into()));
        link.attributes = vec![
            ("href", format!("#fnref{number}:{label}").into()),
            ("rev", "footnote".into()),
            ("class", "footnote-backref".into()),
        ];
        link.autobreak = Some(false);
        links.push(link);
    }
    links
}

/// `/<\/dl>\s+<dl>\s+/`: lists right after each other are one.
pub(super) fn merge_lists(html: String) -> String {
    let mut merged = String::new();
    let mut start = 0;
    let mut from = 0;
    while let Some(found) = memchr::memmem::find(&html.as_bytes()[from..], b"</dl>") {
        let end = from + found;
        from = end + 5;
        let is_space = |c: char| matches!(c, ' ' | '\t'..='\r');
        let skip = |at: usize| {
            let rest = html[at..].trim_start_matches(is_space);
            Some(html.len() - rest.len()).filter(|&end| end > at)
        };
        if let Some(next) = skip(from)
            && html[next..].starts_with("<dl>")
            && let Some(next) = skip(next + 4)
        {
            merged.push_str(&html[start..end]);
            start = next;
            from = next;
        }
    }
    if start == 0 {
        return html;
    }
    merged.push_str(&html[start..]);
    merged
}
