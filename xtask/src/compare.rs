//! Finds and sorts the differences between two pages.

use std::collections::BTreeMap;
use std::fmt;
use std::ops::Range;
use std::time::{Duration, Instant};

use similar::{Algorithm, DiffOp, DiffTag, capture_diff_slices_deadline};

use crate::normalise::{Token, tokens};

/// How long the search for the smallest set of differences may take. After
/// that they are larger than they have to be, but none is left out.
const TIME: Duration = Duration::from_secs(10);

/// Attributes that hold an address.
const URL_ATTRS: &[&str] = &[
    "action",
    "cite",
    "data",
    "formaction",
    "href",
    "poster",
    "src",
    "srcset",
    "xlink:href",
];

/// How much of a difference messages show, in characters.
const SHOWN: usize = 120;

/// Which part of Alola a difference points to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// Alola can't make the page.
    AlolaError,
    /// Pico can't make the page.
    PicoError,
    /// The pages have different status codes.
    Status,
    /// Inside the page's own text.
    Markdown,
    /// The same characters, but escaped more or less often.
    Escaping,
    /// Only addresses.
    Urls,
    /// Something that only one of the pages has.
    MissingPart,
    /// Only white space next to a tag, outside of the page's own text. It can be seen in some places, such as
    /// between links, and not in others.
    Spacing,
    Other,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::AlolaError => "alola_error",
            Kind::PicoError => "pico_error",
            Kind::Status => "status",
            Kind::Markdown => "markdown",
            Kind::Escaping => "escaping",
            Kind::Urls => "urls",
            Kind::MissingPart => "missing_part",
            Kind::Spacing => "spacing",
            Kind::Other => "other",
        }
    }
}

/// One difference. A side which has nothing here is empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    pub kind: Kind,
    /// The elements around it, such as `html > body > div#main`.
    pub place: String,
    pub pico: Vec<String>,
    pub alola: Vec<String>,
}

impl fmt::Display for Difference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.place.is_empty() {
            write!(f, "in {}: ", self.place)?;
        }
        write!(
            f,
            "Pico {}, Alola {}",
            short(&self.pico),
            short(&self.alola)
        )
    }
}

fn short(side: &[String]) -> String {
    if side.is_empty() {
        return "has nothing".into();
    }
    let text = side.join(" ");
    match text.char_indices().nth(SHOWN) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text,
    }
}

/// How each side says that the front matter of a page can't be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Words {
    pub pico: String,
    pub alola: String,
}

/// All differences between two pages, in the order of Pico's. `content` is the
/// page's own text, as Alola made it. `words` say the same.
///
/// `others` are what Pico gave for the page at other times. What isn't the same
/// in all of its answers is random, and may be anything in Alola's page. It may
/// not have fewer parts than the shortest of Pico's answers has there.
pub fn compare(
    pico: &str,
    others: &[&str],
    alola: &str,
    content: Option<&str>,
    words: Option<&Words>,
) -> Vec<Difference> {
    let read = if is_xml(pico) || is_xml(alola) {
        lines
    } else {
        tokens
    };
    let read_pico = |page: &str| {
        let mut page = read(page);
        if let Some(words) = words {
            // Only the messages themselves. If one side has none, that differs.
            hide(&mut page, &words.pico);
        }
        page
    };
    let mut alola = read(alola);
    let content = content.and_then(|html| find_content(&alola, html));
    if let Some(words) = words {
        hide(&mut alola, &words.alola);
    }
    let mut fixed = Fixed::new(read_pico(pico));
    for other in others {
        fixed.meet(&read_pico(other));
    }
    if !others.is_empty() && fixed.is_in(&alola) {
        return Vec::new();
    }
    let pico = fixed.pieces;
    // Each with its place among the pieces.
    let mut found = Vec::new();
    let least = |at: usize| fixed.gaps[at].unwrap_or(0);
    // What Alola has in the random parts, as long as that isn't enough.
    let mut lost: BTreeMap<usize, Range<usize>> = (0..=pico.len())
        .filter(|at| least(*at) > 0)
        .map(|at| (at, 0..0))
        .collect();
    for step in steps(&pico, &alola) {
        let (old, new) = (step.old_range(), step.new_range());
        if step.tag() == DiffTag::Equal {
            continue;
        }
        if old.is_empty() && fixed.gaps[old.start].is_some() {
            if new.len() >= least(old.start) {
                lost.remove(&old.start);
            } else {
                lost.insert(old.start, new);
            }
            continue;
        }
        // These are a part of this difference.
        lost.retain(|at, _| *at < old.start || old.end < *at);
        let is_content = content
            .as_ref()
            .is_some_and(|content| is_inside(content, &pico, &alola, &old, &new));
        let difference = Difference {
            kind: kind(&pico[old.clone()], &alola[new.clone()], is_content),
            place: place(&pico[..old.start]),
            pico: pico[old.clone()].iter().map(Token::to_string).collect(),
            alola: alola[new].iter().map(Token::to_string).collect(),
        };
        found.push((old.start, difference));
    }
    // Where Alola's page has less than Pico ever has.
    found.extend(lost.into_iter().map(|(at, new)| {
        let random = match (new.is_empty(), least(at)) {
            (false, least) => format!("(something random, at least {least} parts)"),
            _ => "(something random)".into(),
        };
        let difference = Difference {
            kind: Kind::MissingPart,
            place: place(&pico[..at]),
            pico: vec![random],
            alola: alola[new].iter().map(Token::to_string).collect(),
        };
        (at, difference)
    }));
    found.sort_by_key(|(at, _)| *at);
    found
        .into_iter()
        .map(|(_, difference)| difference)
        .collect()
}

fn steps(old: &[Token], new: &[Token]) -> Vec<DiffOp> {
    let deadline = Some(Instant::now() + TIME);
    capture_diff_slices_deadline(Algorithm::Myers, old, new, deadline)
}

/// What is the same in all answers for a page.
struct Fixed {
    pieces: Vec<Token>,
    /// The random part before each piece and after the last, if there can be one:
    /// how many pieces it has at least.
    gaps: Vec<Option<usize>>,
}

impl Fixed {
    fn new(pieces: Vec<Token>) -> Fixed {
        let gaps = vec![None; pieces.len() + 1];
        Fixed { pieces, gaps }
    }

    /// Leaves only what is in `answer` too.
    fn meet(&mut self, answer: &[Token]) {
        let mut pieces = Vec::new();
        let mut gaps = Vec::new();
        // What is before the piece that comes next, if there is a gap: how much
        // the answers so far have there at least, and how much this one has.
        let mut gap: Option<(usize, usize)> = None;
        let widen = |gap: &mut Option<(usize, usize)>, before: usize, now: usize| {
            let (old, new) = gap.unwrap_or_default();
            *gap = Some((old + before, new + now));
        };
        let least = |gap: Option<(usize, usize)>| gap.map(|(old, new)| old.min(new));
        for step in steps(&self.pieces, answer) {
            let is_same = step.tag() == DiffTag::Equal;
            if !is_same {
                widen(&mut gap, 0, step.new_range().len());
            }
            for at in step.old_range() {
                if let Some(count) = self.gaps[at] {
                    widen(&mut gap, count, 0);
                }
                if is_same {
                    gaps.push(least(gap.take()));
                    pieces.push(self.pieces[at].clone());
                } else {
                    widen(&mut gap, 1, 0);
                }
            }
        }
        if let Some(count) = self.gaps[self.pieces.len()] {
            widen(&mut gap, count, 0);
        }
        gaps.push(least(gap));
        *self = Fixed { pieces, gaps };
    }

    /// Whether `page` has all the pieces, and others only in the gaps.
    fn is_in(&self, page: &[Token]) -> bool {
        let gaps = (0..self.gaps.len()).filter(|at| self.gaps[*at].is_some());
        let gaps: Vec<usize> = gaps.collect();
        let (Some(first), Some(last)) = (gaps.first(), gaps.last()) else {
            return self.pieces == page;
        };
        let (start, end) = (&self.pieces[..*first], &self.pieces[*last..]);
        if start.len() + end.len() > page.len() || !page.starts_with(start) || !page.ends_with(end)
        {
            return false;
        }
        let mut rest = &page[start.len()..page.len() - end.len()];
        let needed = |gap: usize| self.gaps[gap].unwrap_or(0);
        let has_parts = gaps.windows(2).all(|gap| {
            let part = &self.pieces[gap[0]..gap[1]];
            // The first place for each part leaves the most for the others.
            let places = rest.windows(part.len()).enumerate();
            let mut places = places.skip(needed(gap[0]));
            let place = places.find(|(_, other)| *other == part);
            rest = place.map_or(rest, |(at, _)| &rest[at + part.len()..]);
            place.is_some()
        });
        has_parts && rest.len() >= needed(*last)
    }
}

/// Puts the same words in the place of a message, which may not be empty.
fn hide(page: &mut [Token], message: &str) {
    const SAME: &str = "(what is wrong with the front matter)";
    for token in page {
        match token {
            Token::Text(text) | Token::Verbatim(text) => *text = text.replace(message, SAME),
            Token::Open { attrs, .. } => {
                for (_, value) in attrs {
                    *value = value.replace(message, SAME);
                }
            }
            Token::Close(_) | Token::Doctype(_) => {}
        }
    }
}

/// Whether it is a feed or the like. An HTML parser takes parts of these for
/// comments. HTML can have CDATA too, in its scripts.
fn is_xml(page: &str) -> bool {
    let cdata = page.find("<![CDATA[");
    let head = page[..cdata.unwrap_or(page.len())].to_ascii_lowercase();
    !head.contains("<html") && (cdata.is_some() || head.trim_start().starts_with("<?xml"))
}

fn lines(page: &str) -> Vec<Token> {
    let line = |line: &str| Token::Verbatim(line.to_owned());
    page.split('\n').map(line).collect()
}

/// Whether a difference belongs to the page's own text, which is at `content` in
/// Alola's page. If it could also be a part of the theme next to it, it doesn't.
fn is_inside(
    content: &Range<usize>,
    pico: &[Token],
    alola: &[Token],
    old: &Range<usize>,
    new: &Range<usize>,
) -> bool {
    if new.start < content.start || content.end < new.end {
        return false;
    }
    // The same elements, so no part is missing.
    let is_alike = |(a, b): (&Token, &Token)| match (a, b) {
        (Token::Open { name: a, .. }, Token::Open { name: b, .. }) => a == b,
        _ => std::mem::discriminant(a) == std::mem::discriminant(b),
    };
    if old.len() == new.len()
        && pico[old.clone()]
            .iter()
            .zip(&alola[new.clone()])
            .all(is_alike)
    {
        return true;
    }
    // Where only one side has something, it can often be moved: `<p>a</p>`
    // before a `<p>` is also `a</p><p>` after it.
    let (before, after) = match (old.is_empty(), new.is_empty()) {
        (false, true) => room(pico, old),
        (true, false) => room(alola, new),
        _ => (0, 0),
    };
    content.start + before < new.start && new.end + after < content.end
}

/// How far a part can be moved to the front and to the back, and the page stays
/// the same.
fn room(page: &[Token], part: &Range<usize>) -> (usize, usize) {
    let front = page[..part.start].iter().rev();
    let before = front.zip(page[..part.end].iter().rev());
    let after = page[part.start..].iter().zip(&page[part.end..]);
    (
        before.take_while(|(a, b)| a == b).count(),
        after.take_while(|(a, b)| a == b).count(),
    )
}

/// Whether a page has all the words of `content` in one piece, whatever tags and
/// blanks are between them. `None` if `content`, which is HTML, has no words.
pub fn shows(page: &str, content: &str) -> Option<bool> {
    let words = |html: &str| -> String {
        let tokens = tokens(html).into_iter();
        let texts = tokens.filter_map(|token| match token {
            Token::Text(text) | Token::Verbatim(text) => Some(text),
            _ => None,
        });
        let texts: String = texts.collect();
        texts.split_whitespace().collect()
    };
    let content = words(content);
    (!content.is_empty()).then(|| words(page).contains(&content))
}

/// Whether there is nothing at all in the page's `body`.
pub fn is_empty(html: &str) -> bool {
    let is_part = |token: &Token| match token {
        Token::Open { name, .. } | Token::Close(name) => name == "body" || name == "html",
        _ => false,
    };
    let tokens = tokens(html);
    let is_body = |token: &Token| matches!(token, Token::Open { name, .. } if name == "body");
    match tokens.iter().position(is_body) {
        Some(at) => tokens[at..].iter().all(is_part),
        None => tokens.is_empty(),
    }
}

/// Where the page's own text is among the pieces of the page. `None` if the
/// theme changed it, or it holds nothing but text.
fn find_content(page: &[Token], html: &str) -> Option<Range<usize>> {
    let all = tokens(&format!("<!DOCTYPE html><body>{html}"));
    let is_body = |token: &Token| matches!(token, Token::Open { name, .. } if name == "body");
    let start = all.iter().position(is_body)? + 1;
    // Without `</body></html>`.
    let content = all.get(start..all.len().checked_sub(2)?)?;
    if !matches!(content.first(), Some(Token::Open { .. })) {
        return None;
    }
    let at = page
        .windows(content.len())
        .position(|part| part == content)?;
    Some(at..at + content.len())
}

/// The elements that are open after these pieces.
fn place(before: &[Token]) -> String {
    let mut open: Vec<String> = Vec::new();
    for token in before {
        match token {
            Token::Open { is_void: true, .. } => {}
            Token::Open { name, attrs, .. } => {
                let value = |wanted: &str| {
                    let found = attrs.iter().find(|(name, _)| name == wanted);
                    found.map_or("", |(_, value)| value.as_str())
                };
                let mut label = name.clone();
                if !value("id").is_empty() {
                    label += &format!("#{}", value("id"));
                } else {
                    for class in value("class").split_whitespace() {
                        label += &format!(".{class}");
                    }
                }
                open.push(label);
            }
            Token::Close(_) => {
                open.pop();
            }
            _ => {}
        }
    }
    open.join(" > ")
}

fn kind(pico: &[Token], alola: &[Token], is_content: bool) -> Kind {
    if is_content {
        Kind::Markdown
    } else if without_edge_space(pico) == without_edge_space(alola) {
        Kind::Spacing
    } else if unescaped(pico) == unescaped(alola) {
        Kind::Escaping
    } else if without_urls(pico) == without_urls(alola) {
        Kind::Urls
    } else if pico.is_empty() || alola.is_empty() {
        Kind::MissingPart
    } else {
        Kind::Other
    }
}

fn without_edge_space(tokens: &[Token]) -> Vec<Token> {
    let trimmed = tokens.iter().map(|token| match token {
        Token::Text(text) => Token::Text(text.trim_matches(' ').to_owned()),
        other => other.clone(),
    });
    trimmed
        .filter(|token| *token != Token::Text(String::new()))
        .collect()
}

/// The pieces as a text in which nothing is escaped any more, so that `<b>`
/// and `&lt;b&gt;` are the same.
fn unescaped(tokens: &[Token]) -> String {
    let mut out = String::new();
    for token in tokens {
        match token {
            Token::Open { name, attrs, .. } => {
                out += &format!("<{name}");
                for (name, value) in attrs {
                    out += &format!(" {name}=\"{value}\"");
                }
                out += ">";
            }
            Token::Close(name) => out += &format!("</{name}>"),
            Token::Text(text) | Token::Verbatim(text) => out += text,
            Token::Doctype(name) => out += &format!("<!DOCTYPE {name}>"),
        }
    }
    // Some text is escaped twice, and the browser has undone it once.
    for _ in 0..2 {
        for (entity, character) in [
            ("&lt;", "<"),
            ("&gt;", ">"),
            ("&quot;", "\""),
            ("&#039;", "'"),
            ("&#39;", "'"),
            ("&amp;", "&"),
        ] {
            out = out.replace(entity, character);
        }
    }
    out
}

fn without_urls(tokens: &[Token]) -> Vec<Token> {
    let mut tokens = tokens.to_vec();
    for token in &mut tokens {
        if let Token::Open { attrs, .. } = token {
            for (name, value) in attrs {
                let is_url = URL_ATTRS.contains(&name.as_str())
                    || name == "content" && value.contains("://");
                if is_url {
                    *value = "address".into();
                }
            }
        }
    }
    tokens
}
