//! Finds Markdown that Pico shows in another way, so that the owner hears of
//! it. This only names what is certain. `corpus/markdown/result.txt` has the
//! recorded differences, and the README lists those which aren't found here.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;
use std::panic::{AssertUnwindSafe, catch_unwind};

use comrak::nodes::{Ast, NodeValue};
use comrak::{Arena, Node, parse_document};

use super::markdown::{MISSING_CELLS, MarkdownOptions, missing_cells};

/// How many pages are named for each form.
const NAMED: usize = 5;

/// What Parsedown never takes for the start of an HTML block.
const INLINE_TAGS: [&str; 40] = [
    "a", "abbr", "acronym", "b", "basefont", "bdo", "big", "blink", "br", "cite", "code", "del",
    "em", "font", "i", "ins", "kbd", "listing", "mark", "marquee", "nextid", "nobr", "q", "rp",
    "rt", "ruby", "s", "small", "spacer", "span", "strike", "strong", "sub", "sup", "time", "tt",
    "u", "var", "wbr", "xm",
];

/// They have no end.
const VOID_TAGS: [&str; 13] = [
    "area", "base", "br", "col", "command", "embed", "hr", "img", "input", "link", "meta", "param",
    "source",
];

/// What is inside these is no markup of the page.
const CODE_TAGS: [&str; 5] = ["script", "style", "textarea", "pre", "code"];

/// Something that Pico shows in another way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Form {
    MarkdownAttribute,
    BlankLineInHtml,
    TextAfterHtml,
    EscapedHtml,
    Abbreviation,
    HeadingWithoutSpace,
    HeadingEndsInHash,
    LinkAttributes,
    OneTilde,
    BackslashBreak,
    TableAfterText,
    BareAddress,
}

impl Form {
    /// What it is, and what happens to it.
    fn about(self) -> (&'static str, &'static str) {
        match self {
            Form::MarkdownAttribute => (
                "`markdown=\"1\"` on an HTML element",
                "is not supported yet, so the text inside may stay as it is",
            ),
            Form::BlankLineInHtml => (
                "a blank line inside an HTML element",
                "lets Markdown start here, but in Pico all is HTML up to the end of the element",
            ),
            Form::TextAfterHtml => (
                "text straight after an HTML element",
                "stays as it is up to the next blank line, but in Pico it is Markdown",
            ),
            Form::EscapedHtml => (
                "a block of HTML shown as text",
                "gets no paragraph and no Markdown inside, as it does in Pico",
            ),
            Form::Abbreviation => (
                "an abbreviation such as `*[X]: ...`",
                "is not supported yet, so this line is shown as text",
            ),
            Form::HeadingWithoutSpace => (
                "a heading without a space after the `#`",
                "is shown as text, but in Pico it is a heading",
            ),
            Form::HeadingEndsInHash => (
                "a heading whose last word ends with `#`",
                "keeps the `#`, but Pico leaves it out",
            ),
            Form::LinkAttributes => (
                "`{.class}` or `{#id}` after a link or image",
                "is not supported yet, so it is shown as text",
            ),
            Form::OneTilde => (
                "text such as `~one~`",
                "is struck through, but Pico only does that for `~~two~~`",
            ),
            Form::BackslashBreak => (
                "a `\\` at the end of a line",
                "gives a line break, but Pico shows the `\\`",
            ),
            Form::TableAfterText => (
                "a table straight after a line of text",
                "is a table, but in Pico it is text unless there is a blank line before it",
            ),
            Form::BareAddress => (
                "a bare address without `http://` or `https://`",
                "becomes a link, but in Pico it is text",
            ),
        }
    }
}

/// The first line of `md` with each form, counted from 1.
pub(crate) fn find_gaps(md: &str, options: &MarkdownOptions) -> BTreeMap<Form, usize> {
    let md = md.strip_prefix('\u{feff}').unwrap_or(md);
    // The second is an error of the page already.
    if is_plain(md) || missing_cells(md) > MISSING_CELLS {
        return BTreeMap::new();
    }
    // No page may stop the site, and one that does this can't be shown either.
    catch_unwind(AssertUnwindSafe(|| Finder::new(md, options).find())).unwrap_or_default()
}

/// Whether the text has none of the characters that a form needs. This is much
/// faster than reading the Markdown.
fn is_plain(md: &str) -> bool {
    let bytes = md.as_bytes();
    let is_blank = |at: usize| matches!(bytes.get(at), None | Some(b' ' | b'\t' | b'\n' | b'\r'));
    !bytes.iter().enumerate().any(|(at, byte)| match byte {
        b'<' | b'~' | b'@' | b'|' => true,
        // The last `#` of some at the start of a text, or at the end of a line.
        // Not one in an address, as many pages have these.
        b'#' if bytes.get(at + 1) != Some(&b'#') => {
            let before = md[..at].trim_end_matches('#').as_bytes().last();
            let starts = matches!(
                before,
                None | Some(b' ' | b'\t' | b'\n' | b'\r' | b'>' | b':')
            );
            starts != is_blank(at + 1)
        }
        b'{' => matches!(bytes.get(at + 1), Some(b'.' | b'#')),
        b'*' => bytes.get(at + 1) == Some(&b'['),
        b'\\' => is_blank(at + 1),
        b'.' => at >= 3 && bytes[at - 3..at].eq_ignore_ascii_case(b"www"),
        b':' => at >= 3 && bytes[at - 3..at].eq_ignore_ascii_case(b"ftp"),
        _ => false,
    })
}

/// The lines for the log. `pages` gives the file of each page and what was found
/// in it, with the lines of the file.
pub(crate) fn gap_warnings(
    pages: impl Iterator<Item = (String, BTreeMap<Form, usize>)>,
) -> Vec<String> {
    let mut places: BTreeMap<Form, (Vec<String>, usize)> = BTreeMap::new();
    for (file, gaps) in pages {
        for (form, line) in gaps {
            let (named, more) = places.entry(form).or_default();
            if named.len() < NAMED {
                named.push(format!("{file}:{line}"));
            } else {
                *more += 1;
            }
        }
    }
    let mut warnings = Vec::new();
    for (form, (named, more)) in places {
        let (what, effect) = form.about();
        warnings.extend(
            named
                .iter()
                .map(|place| format!("{place}: {what} {effect}")),
        );
        if more > 0 {
            let pages = if more == 1 { "page has" } else { "pages have" };
            warnings.push(format!("{more} more {pages} the same: {what}"));
        }
    }
    warnings
}

struct Finder<'a> {
    md: &'a str,
    options: &'a MarkdownOptions,
    /// Where each line starts.
    starts: Vec<usize>,
    found: BTreeMap<Form, usize>,
}

impl<'a> Finder<'a> {
    fn new(md: &'a str, options: &'a MarkdownOptions) -> Finder<'a> {
        let bytes = md.as_bytes();
        let ends = memchr::memchr2_iter(b'\n', b'\r', bytes);
        // `\r\n` is one end.
        let ends = ends.filter(|&at| bytes[at] == b'\n' || bytes.get(at + 1) != Some(&b'\n'));
        Finder {
            md,
            options,
            starts: std::iter::once(0).chain(ends.map(|at| at + 1)).collect(),
            found: BTreeMap::new(),
        }
    }

    /// The text from this place to the end of the line. Both count from 1, and
    /// columns are bytes. Empty if there is no such place. The time it takes
    /// doesn't depend on how long the line is.
    fn rest_of_line(&self, line: usize, column: usize) -> &'a str {
        let Some(start) = self.starts.get(line.wrapping_sub(1)) else {
            return "";
        };
        let end = self.starts.get(line).copied().unwrap_or(self.md.len());
        let rest = self.md.get(start + column - 1..end).unwrap_or("");
        rest.trim_end_matches(['\n', '\r'])
    }

    fn source(&self, ast: &Ast) -> &'a str {
        let start = ast.sourcepos.start;
        self.rest_of_line(start.line, start.column.max(1))
    }

    fn add(&mut self, form: Form, line: usize) {
        let first = self.found.entry(form).or_insert(line);
        *first = line.min(*first);
    }

    fn find(mut self) -> BTreeMap<Form, usize> {
        let arena = Arena::new();
        let root = parse_document(&arena, self.md, &self.options.for_comrak());
        let raw = if self.options.extra && !self.options.escape {
            self.html_elements(root)
        } else {
            Vec::new()
        };
        for block in root.children() {
            let line = block.data().sourcepos.start.line;
            let before = raw.partition_point(|lines| *lines.start() <= line);
            if before > 0 && raw[before - 1].contains(&line) {
                self.attribute_in(block);
                continue;
            }
            for node in block.descendants() {
                self.look_at(node);
            }
        }
        self.found
    }

    fn look_at(&mut self, node: Node<'_>) {
        let ast = node.data();
        let (start, end) = (ast.sourcepos.start, ast.sourcepos.end);
        let extra = self.options.extra;
        match &ast.value {
            NodeValue::HtmlBlock(_) if self.options.escape => {
                self.add(Form::EscapedHtml, start.line);
            }
            NodeValue::HtmlBlock(_) => self.attribute_in(node),
            NodeValue::Paragraph => self.start_of_line(node.first_child()),
            NodeValue::SoftBreak => self.start_of_line(node.next_sibling()),
            NodeValue::LineBreak => {
                self.start_of_line(node.next_sibling());
                // What Pico does with `breaks` isn't recorded.
                if !self.options.breaks && self.source(&ast).starts_with('\\') {
                    self.add(Form::BackslashBreak, start.line);
                }
            }
            NodeValue::Heading(heading) if !heading.setext && !heading.closed => {
                let text = self.source(&ast).trim_start_matches('#');
                if text.ends_with('#') {
                    self.add(Form::HeadingEndsInHash, start.line);
                }
            }
            NodeValue::Strikethrough(_) => {
                let source = self.source(&ast);
                if source.starts_with('~') && !source.starts_with("~~") {
                    self.add(Form::OneTilde, start.line);
                }
            }
            NodeValue::Table(_) => {
                let is_text = |before: Node| {
                    let before = before.data();
                    matches!(before.value, NodeValue::Paragraph)
                        && before.sourcepos.end.line + 1 == start.line
                };
                if node.previous_sibling().is_some_and(is_text) {
                    self.add(Form::TableAfterText, start.line);
                }
            }
            NodeValue::Link(_) | NodeValue::Image(_) => {
                let source = self.source(&ast);
                let has = |start: &str| {
                    let own = source.as_bytes().get(..start.len());
                    own.is_some_and(|own| own.eq_ignore_ascii_case(start.as_bytes()))
                };
                if has("[") || has("![") {
                    let after = self.rest_of_line(end.line, end.column + 1);
                    if extra && has_attributes(after) && !is_for_heading(node, after) {
                        self.add(Form::LinkAttributes, end.line);
                    }
                } else if !source.is_empty() && !has("<") && !has("http://") && !has("https://") {
                    self.add(Form::BareAddress, start.line);
                }
            }
            _ => {}
        }
    }

    /// Pico looks for these at the start of each line of a paragraph.
    fn start_of_line(&mut self, first: Option<Node<'_>>) {
        let Some(first) = first else { return };
        let ast = first.data();
        if matches!(ast.value, NodeValue::Code(_) | NodeValue::HtmlInline(_)) {
            return;
        }
        let start = ast.sourcepos.start;
        // comrak leaves the `\` of `\#` out of the place.
        let is_escaped = start.column > 1
            && self
                .rest_of_line(start.line, start.column - 1)
                .starts_with('\\');
        if is_escaped {
            return;
        }
        let (source, line) = (self.source(&ast), start.line);
        let text = source.trim_start_matches('#');
        if (1..=6).contains(&(source.len() - text.len())) && !text.starts_with([' ', '\t']) {
            // Without any text it is an empty heading here too.
            if !text.is_empty() {
                self.add(Form::HeadingWithoutSpace, line);
            }
        }
        let abbreviation = source.strip_prefix("*[").and_then(|s| s.split_once("]:"));
        if self.options.extra
            && let Some((name, text)) = abbreviation
            && !name.is_empty()
            && !text.trim().is_empty()
        {
            self.add(Form::Abbreviation, line);
        }
    }

    /// Looks for `markdown="1"` in a block of HTML.
    fn attribute_in(&mut self, node: Node<'_>) {
        let ast = node.data();
        let NodeValue::HtmlBlock(html) = &ast.value else {
            return;
        };
        if !self.options.extra {
            return;
        }
        if let Some(at) = markdown_attribute(&html.literal) {
            let lines = html.literal[..at].matches('\n').count();
            self.add(Form::MarkdownAttribute, ast.sourcepos.start.line + lines);
        }
    }

    /// Finds HTML elements that end elsewhere in Pico. The result is the lines
    /// of those which go on after a blank line, as Pico reads no Markdown there.
    ///
    /// For comrak a block of HTML goes on to the next blank line, and for Pico
    /// to the end of the element.
    fn html_elements(&mut self, root: Node<'_>) -> Vec<RangeInclusive<usize>> {
        let mut raw: Vec<RangeInclusive<usize>> = Vec::new();
        for block in root.children() {
            let ast = block.data();
            let (mut line, last) = (ast.sourcepos.start.line, ast.sourcepos.end.line);
            let is_html = matches!(ast.value, NodeValue::HtmlBlock(_));
            if !is_html || raw.last().is_some_and(|raw| raw.contains(&line)) {
                continue;
            }
            while line <= last {
                let end = match self.element_end(line, last) {
                    ElementEnd::On(end) => end,
                    ElementEnd::Unclear => break,
                    ElementEnd::Lost => return raw,
                };
                if end > last {
                    let first = block
                        .following_siblings()
                        .map(|next| (next, next.data().sourcepos.start.line))
                        .take_while(|(_, line)| *line <= end)
                        .find(|(next, line)| {
                            *line > last && !matches!(next.data().value, NodeValue::HtmlBlock(_))
                        });
                    if let Some((_, first)) = first {
                        self.add(Form::BlankLineInHtml, first);
                    }
                    raw.push(line..=end);
                    break;
                }
                line = end + 1;
                if line <= last && !self.rest_of_line(line, 1).trim_start().starts_with('<') {
                    self.add(Form::TextAfterHtml, line);
                    break;
                }
            }
        }
        raw
    }

    /// Where the element that starts on this line ends for Parsedown Extra. It
    /// only sees tags at the start and the end of lines. If these don't give
    /// the true end, nothing is certain. `last` is the last line of the block.
    fn element_end(&self, line: usize, last: usize) -> ElementEnd {
        let text = self.rest_of_line(line, 1).trim();
        let Some(tag) = Tag::read(text) else {
            return ElementEnd::Unclear;
        };
        if tag.is_one_of(&INLINE_TAGS) || tag.has_markdown {
            return ElementEnd::Unclear;
        }
        if tag.closes_itself || tag.is_one_of(&VOID_TAGS) {
            return if tag.length == text.len() {
                ElementEnd::On(line)
            } else {
                ElementEnd::Unclear
            };
        }
        // What Parsedown counts, and the truth.
        let (mut depth, mut open) = (0_usize, 0_usize);
        for line in line..=self.starts.len() {
            let text = self.rest_of_line(line, 1).trim();
            for (at, _) in text.match_indices('<') {
                let after = &text[at + 1..];
                if is_name(after, tag.name) {
                    open += 1;
                } else if after
                    .strip_prefix('/')
                    .is_some_and(|a| is_name(a, tag.name))
                {
                    open = open.saturating_sub(1);
                }
            }
            if Tag::read(text).is_some_and(|other| other.is_one_of(&[tag.name])) {
                depth += 1;
            }
            if ends_with_end_of(text, tag.name) {
                depth = depth.saturating_sub(1);
            }
            match (depth == 0, open == 0) {
                (true, true) => return ElementEnd::On(line),
                (false, false) => {}
                _ if line <= last => return ElementEnd::Unclear,
                _ => return ElementEnd::Lost,
            }
        }
        ElementEnd::Lost
    }
}

enum ElementEnd {
    On(usize),
    /// Nothing can be said about the rest of this block.
    Unclear,
    /// Nor about the blocks after it. To look on from each of them would also
    /// take far too long for some texts.
    Lost,
}

/// A start tag.
struct Tag<'a> {
    name: &'a str,
    length: usize,
    closes_itself: bool,
    /// Whether it has `markdown="1"`.
    has_markdown: bool,
}

impl<'a> Tag<'a> {
    /// Reads the tag at the start of `text`, if there is a whole one.
    fn read(text: &'a str) -> Option<Tag<'a>> {
        let after = text.strip_prefix('<')?;
        let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
        let length = after.find(|c| !is_name(c)).unwrap_or(after.len());
        let (name, mut rest) = after.split_at(length);
        if !name.starts_with(|c: char| c.is_ascii_alphabetic()) {
            return None;
        }
        let mut has_markdown = false;
        loop {
            rest = rest.trim_ascii_start();
            let closes_itself = rest.starts_with("/>");
            if closes_itself || rest.starts_with('>') {
                return Some(Tag {
                    name,
                    length: text.len() - rest.len() + if closes_itself { 2 } else { 1 },
                    closes_itself,
                    has_markdown,
                });
            }
            let is_part = |c: char| c.is_ascii_alphanumeric() || "_:.-".contains(c);
            let length = rest.find(|c| !is_part(c)).unwrap_or(rest.len());
            if length == 0 {
                return None;
            }
            let attribute;
            (attribute, rest) = rest.split_at(length);
            let Some(value) = rest.trim_ascii_start().strip_prefix('=') else {
                continue;
            };
            let value = value.trim_ascii_start();
            let quote = value.chars().next().filter(|c| ['"', '\''].contains(c));
            let given;
            (given, rest) = match quote {
                Some(quote) => value[1..].split_once(quote)?,
                None => {
                    let ends = |c: char| c.is_ascii_whitespace() || "\"'=<>`".contains(c);
                    value.split_at(value.find(ends).unwrap_or(value.len()))
                }
            };
            has_markdown |= attribute.eq_ignore_ascii_case("markdown") && given == "1";
        }
    }

    fn is_one_of(&self, names: &[&str]) -> bool {
        names
            .iter()
            .any(|name| self.name.eq_ignore_ascii_case(name))
    }
}

/// Whether `text` starts with this name of a tag, and not with a longer one.
fn is_name(text: &str, name: &str) -> bool {
    let start = text.as_bytes().get(..name.len());
    let next = text.as_bytes().get(name.len());
    start.is_some_and(|start| start.eq_ignore_ascii_case(name.as_bytes()))
        && !next.is_some_and(|c| c.is_ascii_alphanumeric() || b"_-".contains(c))
}

fn ends_with_end_of(text: &str, name: &str) -> bool {
    let text = text.strip_suffix('>').unwrap_or("");
    let at = text.rfind("</");
    at.is_some_and(|at| text[at + 2..].eq_ignore_ascii_case(name))
}

/// Where the first element with `markdown="1"` starts in a block of HTML.
fn markdown_attribute(html: &str) -> Option<usize> {
    let first_line = html.trim_start().lines().next().unwrap_or("");
    let is_end = first_line.starts_with("</");
    // Without a whole tag on its first line, this is no HTML block to Pico.
    if !is_end && Tag::read(first_line).is_none_or(|tag| tag.is_one_of(&INLINE_TAGS)) {
        return None;
    }
    let mut at = 0;
    while let Some(next) = html[at..].find('<') {
        at += next;
        if html[at..].starts_with("<!--") {
            at += html[at..].find("-->")?;
            continue;
        }
        let Some(tag) = Tag::read(&html[at..]) else {
            at += 1;
            continue;
        };
        if tag.has_markdown && !tag.is_one_of(&INLINE_TAGS) && !tag.is_one_of(&CODE_TAGS) {
            return Some(at);
        }
        at += tag.length;
        if tag.is_one_of(&CODE_TAGS) {
            let mut ends = html[at..].match_indices("</");
            at += ends
                .find(|(end, _)| is_name(&html[at + end + 2..], tag.name))?
                .0;
        }
    }
    None
}

/// Whether `{.class #id}` comes first, as Parsedown Extra reads it after a link.
/// It doesn't look beyond the list, as a line can have many links.
fn has_attributes(text: &str) -> bool {
    let is_name = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    let is_part = |c: char| is_name(c) || ['#', '.', ' '].contains(&c);
    let Some(text) = text.trim_start_matches(' ').strip_prefix('{') else {
        return false;
    };
    let (list, rest) = text.split_at(text.find(|c| !is_part(c)).unwrap_or(text.len()));
    // `.a.b` is two classes here.
    let mut names = list.trim_end_matches(' ').split(['#', '.']);
    rest.starts_with('}')
        && names.next() == Some("")
        && list.starts_with(['#', '.'])
        && names.all(|name| {
            let name = name.trim_end_matches(' ');
            !name.is_empty() && name.chars().all(is_name)
        })
}

/// Whether these attributes end a heading. Then they are the heading's.
fn is_for_heading(link: Node<'_>, attributes: &str) -> bool {
    let is_heading = |parent: Node| matches!(parent.data().value, NodeValue::Heading(_));
    link.parent().is_some_and(is_heading) && ends_heading(attributes)
}

/// Whether nothing but the closing `#` comes after these attributes.
fn ends_heading(attributes: &str) -> bool {
    let rest = attributes.split_once('}').map_or("", |(_, rest)| rest);
    // Only from the start, as each link of the line comes here.
    rest.trim_start_matches([' ', '#']).is_empty()
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// The cases which Pico has answered. A warning where both are the same
    /// would be wrong.
    #[test]
    fn only_recorded_differences_give_a_warning() {
        let cases = include_str!("../../corpus/markdown/cases.json");
        let cases: Value = serde_json::from_str(cases).unwrap();
        let result = include_str!("../../corpus/markdown/result.txt");
        let mut found = Vec::new();
        for (name, case) in cases.as_object().unwrap() {
            let mut options = MarkdownOptions::default();
            for (option, value) in case["opts"].as_object().into_iter().flatten() {
                let value = value.as_bool().unwrap();
                match &**option {
                    "extra" => options.extra = value,
                    "breaks" => options.breaks = value,
                    "escape" => options.escape = value,
                    "auto_urls" => options.auto_urls = value,
                    "single_line" => options.single_line = value,
                    other => panic!("{other}"),
                }
            }
            if options.single_line {
                continue;
            }
            for form in find_gaps(case["md"].as_str().unwrap(), &options).into_keys() {
                let differs = result.contains(&format!("\n## {name}\n"));
                assert!(differs, "{name}: {form:?}");
                found.push((&**name, form));
            }
        }
        found.sort();
        assert_eq!(
            found,
            [
                ("SAMPLE theme.md", Form::Abbreviation),
                ("SAMPLE theme.md", Form::LinkAttributes),
                ("abbr", Form::Abbreviation),
                ("autolink mail", Form::BareAddress),
                ("autolink www", Form::BareAddress),
                ("escape html", Form::EscapedHtml),
                ("hard break backslash", Form::BackslashBreak),
                ("heading ends in hash", Form::HeadingEndsInHash),
                ("heading no space", Form::HeadingWithoutSpace),
                ("html block md inside", Form::BlankLineInHtml),
                ("html block no blank", Form::TextAfterHtml),
                ("html then text", Form::TextAfterHtml),
                ("image attrs", Form::LinkAttributes),
                ("link attrs", Form::LinkAttributes),
                ("markdown=1", Form::MarkdownAttribute),
                ("one tilde", Form::OneTilde),
                ("table after text", Form::TableAfterText),
            ]
        );
    }

    /// Each link looks at what comes after it, in a line with many of them.
    /// Only that is timed here, as reading the Markdown takes much longer.
    #[test]
    fn four_times_the_links_take_about_four_times_as_long() {
        const LINK: &str = "[a](b)";
        let texts: [fn(usize) -> String; 2] = [
            |count| "[a](b){.c".repeat(count),
            |count| "[a](b){.c}".repeat(count) + &"#".repeat(count),
        ];
        for text in texts {
            let time = |count: usize| {
                let line = text(count);
                let took = |_| {
                    let start = std::time::Instant::now();
                    for (at, _) in line.match_indices(LINK) {
                        let after = &line[at + LINK.len()..];
                        std::hint::black_box(has_attributes(after) && ends_heading(after));
                    }
                    start.elapsed()
                };
                // The shortest, as other programs can hold it up.
                (0..9).map(took).min().unwrap()
            };
            let (short, long) = (time(10_000), time(40_000));
            println!("{short:?} {long:?} {}", text(1));
            assert!(long < short * 8, "{}: {short:?}, {long:?}", text(1));
        }
    }
}
