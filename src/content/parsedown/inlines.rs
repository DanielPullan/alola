//! Markup inside a text, as Parsedown's `inline...` functions read it.
//!
//! Parsedown tries a pattern at each mark, and many patterns look as far as the
//! end of the text. So `Scan` remembers what was found, or not, for the next
//! marks of the same text. The patterns are written out by hand, and a comment
//! has each one as Parsedown gives it.

use std::cell::OnceCell;
use std::collections::HashMap;
use std::sync::Arc;

use super::extra::{Attributes, FootnoteMark, read_attributes};
use super::word_chars::is_word_char;
use super::{Definition, Parser};

/// PHP's `preg_match` gives up on emphasis with more parts than this, and there
/// is none then. A part is a character, or a pair of marks with text in it. For
/// `*` it is a byte. The memory for its compiled patterns, 192 KiB, is full.
const EMPHASIS_PARTS: usize = 8190;

/// It also gives up on emphasis after so many tries, 1,000,000 by its own count.
/// That differs a little from the count here, which was too many from 832,000 on,
/// and up to 872,000 not. So between these two nobody knows. The count grows by
/// more than half with each `\*` after the emphasis, and is mostly far off.
const TRIES: std::ops::Range<u32> = 600_000..1_200_000;

const NEAR_LIMIT: &str = "there are so many marks such as `\\*` after a bold or italic text \
     which ends with a `\\` that Pico may not find its end, and the page may differ from Pico's";

/// The same for the parts of a comment: a byte, with a `-` before it or not.
const COMMENT_PARTS: usize = 24_574;

/// Part of a text.
pub(super) enum Inline<'t> {
    /// `inlineText`. It may start inside a character.
    Text(&'t [u8]),
    RawHtml(&'t str),
    Code(&'t str),
    /// The name of an element, and the text with more markup in it.
    Nested(&'static str, &'t str),
    /// `Url`, `UrlTag` and `EmailTag`. The scheme is not shown.
    Address {
        scheme: &'static str,
        address: &'t str,
    },
    Link(Box<Link<'t>>),
    Image(Box<Link<'t>>),
    FootnoteMark(FootnoteMark<'t>),
}

pub(super) struct Link<'t> {
    pub text: &'t str,
    pub target: Target<'t>,
    /// Those which Parsedown Extra reads after it.
    pub attributes: Attributes,
}

pub(super) enum Target<'t> {
    Here {
        url: &'t str,
        title: Option<&'t str>,
    },
    Defined(Arc<Definition>),
}

/// The kinds of markup that don't count, as they are in one of themselves.
#[derive(Clone, Copy, Default)]
pub(super) struct NonNestables {
    /// `Url` and `Link`, which are only ever left out together.
    links: bool,
}

impl NonNestables {
    pub fn in_link() -> Self {
        NonNestables { links: true }
    }
}

/// The `inlineMarkerList`.
fn is_marker(b: u8) -> bool {
    matches!(
        b,
        b'!' | b'*' | b'_' | b'&' | b'[' | b':' | b'<' | b'`' | b'~' | b'\\'
    )
}

/// PCRE's `\w` without the flag `u`.
pub(super) fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// PCRE's `\s` without the flag `u`.
fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t'..=b'\r')
}

/// PCRE's `\s` with the flag `u`.
fn is_wide_space(c: char) -> bool {
    matches!(
        c,
        ' ' | '\t'..='\r' | '\u{85}' | '\u{a0}' | '\u{1680}' | '\u{180e}' | '\u{2000}'..='\u{200a}'
            | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}'
    )
}

/// The first byte from `at` on for which `is` holds, or the end.
fn find(bytes: &[u8], at: usize, is: impl Fn(u8) -> bool) -> usize {
    let rest = &bytes[at..];
    at + rest.iter().position(|&b| is(b)).unwrap_or(rest.len())
}

/// `[ ]*+` from `at` on.
fn skip_blanks(bytes: &[u8], at: usize) -> usize {
    find(bytes, at, |b| b != b' ')
}

/// The next place of some kind. Asking again from the gap before it is free.
struct Next {
    from: usize,
    found: usize,
}

impl Default for Next {
    /// Knows nothing.
    fn default() -> Self {
        Next { from: 1, found: 0 }
    }
}

impl Next {
    fn find(&mut self, at: usize, search: impl FnOnce(usize) -> usize) -> usize {
        if !(self.from..=self.found).contains(&at) {
            self.found = search(at);
            self.from = at;
        }
        self.found
    }
}

/// An inline element, and the bytes it takes the place of.
struct Found<'t> {
    start: usize,
    end: usize,
    inline: Inline<'t>,
}

impl Parser {
    pub(super) fn line_elements<'t>(
        &mut self,
        text: &'t str,
        line: usize,
        non_nestables: NonNestables,
    ) -> Vec<Inline<'t>> {
        let bytes = text.as_bytes();
        let mut scan = Scan::new(text);
        let mut elements = Vec::new();
        let mut start = 0;
        loop {
            let marker = find(bytes, start, is_marker);
            if marker == bytes.len() {
                break;
            }
            // Without markup, the text goes up to the mark.
            let (text_end, end, inline) =
                match self.inline_at(&mut scan, start, marker, non_nestables) {
                    Some(found) => (found.start, found.end, Some(found.inline)),
                    None => (marker + 1, marker + 1, None),
                };
            if text_end > start {
                elements.push(Inline::Text(&bytes[start..text_end]));
            }
            elements.extend(inline);
            start = end;
        }
        if start < bytes.len() {
            elements.push(Inline::Text(&bytes[start..]));
        }
        if let Some(reason) = scan.doubt {
            self.doubt(line, reason);
        }
        elements
    }

    /// What the mark at `at` belongs to. `start` is where the text starts that
    /// comes after the last markup: Parsedown's `context`.
    fn inline_at<'t>(
        &mut self,
        scan: &mut Scan<'t>,
        start: usize,
        at: usize,
        non_nestables: NonNestables,
    ) -> Option<Found<'t>> {
        if self.extra
            && scan.bytes[at] == b'['
            && let Some(end) = scan.footnote_end(at)
            && let Some(mark) = self.footnote_mark(&scan.text[at + 2..end])
        {
            return Some(Found {
                start: at,
                end: end + 1,
                inline: Inline::FootnoteMark(mark),
            });
        }
        let (end, inline) = match scan.bytes[at] {
            b'!' => self.inline_image(scan, at),
            b'&' => scan.special_character(at),
            b'*' | b'_' => scan.emphasis(at),
            b':' if self.auto_urls && !non_nestables.links => return scan.url(start, at),
            b'<' => scan
                .url_tag(at)
                .or_else(|| scan.email_tag(at))
                .or_else(|| scan.markup(at).filter(|_| !self.escape)),
            b'[' if !non_nestables.links => {
                let (end, link) = self.inline_link(scan, at)?;
                Some((end, Inline::Link(Box::new(link))))
            }
            b'`' => scan.code(at),
            b'~' => scan.strikethrough(at),
            b'\\' => scan.escape_sequence(at),
            _ => None,
        }?;
        Some(Found {
            start: at,
            end,
            inline,
        })
    }

    fn inline_image<'t>(&self, scan: &mut Scan<'t>, at: usize) -> Option<(usize, Inline<'t>)> {
        if scan.bytes.get(at + 1) != Some(&b'[') {
            return None;
        }
        let (end, link) = self.inline_link(scan, at + 1)?;
        Some((end, Inline::Image(Box::new(link))))
    }

    /// `inlineLink`, with the attributes that Parsedown Extra adds:
    /// `^[ ]*{((?:[#.][-\w]+[ ]*)+)}`
    fn inline_link<'t>(&self, scan: &mut Scan<'t>, at: usize) -> Option<(usize, Link<'t>)> {
        let (mut end, mut link) = self.plain_link(scan, at)?;
        if self.extra {
            let start = skip_blanks(scan.bytes, end.min(scan.bytes.len()));
            if scan.bytes.get(start) == Some(&b'{')
                && let Some((attributes, length)) = read_attributes(&scan.text[start + 1..])
            {
                link.attributes = attributes;
                end = start + 1 + length;
            }
        }
        Some((end, link))
    }

    /// Any text in brackets after `at` can be the link's text, if the bracket at
    /// `at` is never closed. But Parsedown goes on as if it were at `at`, so
    /// what follows it is then read from a wrong place.
    fn plain_link<'t>(&self, scan: &mut Scan<'t>, at: usize) -> Option<(usize, Link<'t>)> {
        // \[((?:[^][]++|(?R))*+)\]
        let (open, close) = scan.brackets(at)?;
        let text = &scan.text[open + 1..close];
        let after = at + close + 1 - open;
        let link = |target| Link {
            text,
            target,
            attributes: Attributes::new(),
        };
        if let Some((end, target)) = scan.target(after) {
            return Some((end, link(target)));
        }
        // ^\s*\[(.*?)\]
        let mut end = after;
        let mut name = (open + 1, close);
        let second = scan.skip_space(after);
        if scan.bytes.get(second) == Some(&b'[')
            && let Some(close) = scan.label_end(second + 1)
        {
            end = close + 1;
            if close > second + 1 {
                name = (second + 1, close);
            }
        }
        let definition = match &scan.last_name {
            Some((last, definition)) if *last == name => definition.clone(),
            _ => {
                let definition = self.definitions.references.get(&scan.text[name.0..name.1]);
                scan.last_name = Some((name, definition.clone()));
                definition
            }
        };
        Some((end, link(Target::Defined(definition?))))
    }
}

/// The end of a tag.
#[derive(Clone, Copy)]
pub(super) struct TagEnd {
    /// After the `>`.
    pub end: usize,
    /// Whether a `/` comes before that which isn't part of an attribute.
    pub closes_itself: bool,
}

/// The end of a tag, for each place where an attribute can start. It is `None` if
/// the tag isn't right.
#[derive(Default)]
pub(super) struct TagEnds(HashMap<usize, Option<TagEnd>>);

impl TagEnds {
    /// `(?:[ ]*+attribute)*+[ ]*+\/?>` from `at` on, with an attribute as
    /// `[a-zA-Z_:][\w:.-]*+(?:\s*+=\s*+(?:[^"'=<>`\s]+|"[^"]*+"|'[^']*+'))?+`.
    pub fn find(&mut self, bytes: &[u8], mut at: usize) -> Option<TagEnd> {
        let mut seen = Vec::new();
        let end = loop {
            if let Some(&end) = self.0.get(&at) {
                break end;
            }
            seen.push(at);
            let start = skip_blanks(bytes, at);
            match bytes.get(start) {
                Some(b'a'..=b'z' | b'A'..=b'Z' | b'_' | b':') => {
                    let is_name = |b| is_word(b) || matches!(b, b':' | b'.' | b'-');
                    let name_end = find(bytes, start, |b| !is_name(b));
                    at = attribute_value(bytes, name_end).unwrap_or(name_end);
                }
                Some(b'/') if bytes.get(start + 1) == Some(&b'>') => {
                    break Some(TagEnd {
                        end: start + 2,
                        closes_itself: true,
                    });
                }
                Some(b'>') => {
                    break Some(TagEnd {
                        end: start + 1,
                        closes_itself: false,
                    });
                }
                _ => break None,
            }
        };
        self.0.extend(seen.into_iter().map(|at| (at, end)));
        end
    }
}

/// The end of an attribute's value, from the end of its name.
fn attribute_value(bytes: &[u8], name_end: usize) -> Option<usize> {
    let skip_space = |at| find(bytes, at, |b| !is_space(b));
    let equals = skip_space(name_end);
    if bytes.get(equals) != Some(&b'=') {
        return None;
    }
    let start = skip_space(equals + 1);
    match *bytes.get(start)? {
        quote @ (b'"' | b'\'') => {
            memchr::memchr(quote, &bytes[start + 1..]).map(|length| start + length + 2)
        }
        _ => {
            let is_end = |b| is_space(b) || b"\"'=<>`".contains(&b);
            Some(find(bytes, start, is_end)).filter(|&end| end > start)
        }
    }
}

/// `*` or `_`, once or twice.
#[derive(Clone, Copy)]
struct Mark {
    byte: u8,
    is_strong: bool,
}

/// What a search for the end of emphasis gave. `parts` is the largest number of
/// parts it had to take, which counts also if they led nowhere.
#[derive(Clone, Copy)]
struct Outcome {
    /// Where the closing mark is.
    close: Option<usize>,
    parts: usize,
    /// How many parts PHP tries for it, as it forgets what it tried before.
    tries: u32,
}

/// The outcome for each byte of a text. A page is far shorter than `u32` can
/// say, and zeroes cost nothing until they are used.
#[derive(Default)]
struct Outcomes(Vec<[u32; 3]>);

impl Outcomes {
    fn get(&self, at: usize) -> Option<Outcome> {
        let [parts, close, tries] = *self.0.get(at)?;
        Some(Outcome {
            close: Some(close as usize).filter(|&close| close > 0),
            parts: (parts as usize).checked_sub(1)?,
            tries,
        })
    }

    fn set(&mut self, at: usize, outcome: Outcome, length: usize) {
        if self.0.is_empty() {
            self.0 = vec![[0; 3]; length + 1];
        }
        let close = outcome.close.unwrap_or(0) as u32;
        self.0[at] = [outcome.parts as u32 + 1, close, outcome.tries];
    }
}

/// A place in that search.
struct Step {
    at: usize,
    /// The ways to go on that were tried.
    tried: u8,
    /// Of the way that is tried now.
    cost: usize,
    parts: usize,
    tries: u32,
}

/// A text, and what is known about it so far.
struct Scan<'t> {
    text: &'t str,
    bytes: &'t [u8],
    /// Pairs of brackets, by the place of the first one.
    brackets: OnceCell<Vec<(usize, usize)>>,
    /// The first pair that wasn't passed.
    bracket: usize,
    /// Where each run of backticks starts, by its length.
    backticks: OnceCell<HashMap<usize, Vec<usize>>>,
    opener_end: Next,
    blanks: Next,
    space: Next,
    label_end: Next,
    footnote_end: Next,
    /// A blank or `)`.
    inner_end: Next,
    /// From a `(` in a link's address to the end of the address.
    address_ends: HashMap<usize, usize>,
    /// From there to the title and the end of the link.
    link_ends: HashMap<usize, LinkEnd<'t>>,
    /// The last text that was looked up as the name of a definition.
    last_name: Option<LookedUp>,
    tag_ends: TagEnds,
    tag_address: Next,
    strike_end: Next,
    /// For each kind of emphasis, what a search from each byte gave.
    emphasis: [Outcomes; 4],
    /// Why Pico's HTML may differ.
    doubt: Option<&'static str>,
    last_http: OnceCell<Option<usize>>,
    url: Next,
    url_end: UrlEnd,
}

type LinkEnd<'t> = Option<(usize, Option<&'t str>)>;
type LookedUp = ((usize, usize), Option<Arc<Definition>>);

/// What is known about the ends of addresses.
#[derive(Default)]
struct UrlEnd {
    /// A space or `<`, where an address can't go on.
    limit: Next,
    /// The last limit that was looked at, and how far back from it.
    searched: Option<(usize, usize)>,
    /// The end of the last word before that limit, and the end of the slashes
    /// after it.
    end: Option<(usize, usize)>,
}

impl<'t> Scan<'t> {
    fn new(text: &'t str) -> Self {
        Scan {
            text,
            bytes: text.as_bytes(),
            brackets: OnceCell::new(),
            bracket: 0,
            backticks: OnceCell::new(),
            opener_end: Next::default(),
            blanks: Next::default(),
            space: Next::default(),
            label_end: Next::default(),
            footnote_end: Next::default(),
            inner_end: Next::default(),
            address_ends: HashMap::new(),
            link_ends: HashMap::new(),
            last_name: None,
            tag_ends: TagEnds::default(),
            tag_address: Next::default(),
            strike_end: Next::default(),
            emphasis: Default::default(),
            doubt: None,
            last_http: OnceCell::new(),
            url: Next::default(),
            url_end: UrlEnd::default(),
        }
    }

    /// `\s*+` from `at` on.
    fn skip_space(&mut self, at: usize) -> usize {
        let bytes = self.bytes;
        self.space.find(at, |at| find(bytes, at, |b| !is_space(b)))
    }

    /// ``^(`++)[ ]*+(.+?)[ ]*+(?<!`)\1(?!`)``, with the flag `s`.
    fn code(&mut self, at: usize) -> Option<(usize, Inline<'t>)> {
        let bytes = self.bytes;
        let backticks = self.backticks.get_or_init(|| {
            let mut runs: HashMap<usize, Vec<usize>> = HashMap::new();
            let mut end = 0;
            while let Some(found) = memchr::memchr(b'`', &bytes[end..]) {
                let start = end + found;
                end = find(bytes, start, |b| b != b'`');
                runs.entry(end - start).or_default().push(start);
            }
            runs
        });
        // `at` may be inside of a run, if there is no end for the whole of it.
        let opener_end = self
            .opener_end
            .find(at, |at| find(bytes, at, |b| b != b'`'));
        let length = opener_end - at;
        let start = self.blanks.find(opener_end, |at| skip_blanks(bytes, at));
        let ends = backticks.get(&length)?;
        // The code has at least one byte, and may start with other backticks.
        let close = *ends.get(ends.partition_point(|&close| close <= start))?;
        let code = self.text[start..close].trim_end_matches(' ');
        Some((close + length, Inline::Code(code)))
    }

    /// `^<(\w++:\/{2}[^ >]++)>`
    fn url_tag(&mut self, at: usize) -> Option<(usize, Inline<'t>)> {
        let bytes = self.bytes;
        let scheme_end = find(bytes, at + 1, |b| !is_word(b));
        if scheme_end == at + 1 || !bytes[scheme_end..].starts_with(b"://") {
            return None;
        }
        let start = scheme_end + 3;
        let end = self
            .tag_address
            .find(start, |at| find(bytes, at, |b| matches!(b, b' ' | b'>')));
        let address = Inline::Address {
            scheme: "",
            address: &self.text[at + 1..end],
        };
        (end > start && bytes.get(end) == Some(&b'>')).then_some((end + 1, address))
    }

    /// `^<((mailto:)?$commonMarkEmail)>`, where the address is
    /// ``[a-zA-Z0-9.!#$%&\'*+\/=?^_`{|}~-]++@label(?:\.label)*`` and a label
    /// `[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?`
    fn email_tag(&self, at: usize) -> Option<(usize, Inline<'t>)> {
        let bytes = self.bytes;
        let mut start = at + 1;
        let has_scheme = bytes
            .get(start..start + 7)
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case(b"mailto:"));
        if has_scheme {
            start += 7;
        }
        let is_local = |b: u8| b.is_ascii_alphanumeric() || b".!#$%&'*+/=?^_`{|}~-".contains(&b);
        let at_sign = find(bytes, start, |b| !is_local(b));
        if at_sign == start || bytes.get(at_sign) != Some(&b'@') {
            return None;
        }
        let is_host = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.');
        let end = find(bytes, at_sign + 1, |b| !is_host(b));
        let is_label = |label: &str| {
            (1..=63).contains(&label.len()) && !label.starts_with('-') && !label.ends_with('-')
        };
        if bytes.get(end) != Some(&b'>') || !self.text[at_sign + 1..end].split('.').all(is_label) {
            return None;
        }
        let address = Inline::Address {
            scheme: if has_scheme { "" } else { "mailto:" },
            address: &self.text[at + 1..end],
        };
        Some((end + 1, address))
    }

    /// `inlineMarkup`: a tag or a comment.
    fn markup(&mut self, at: usize) -> Option<(usize, Inline<'t>)> {
        let bytes = self.bytes;
        let is_name = |b| is_word(b) || b == b'-';
        let end = match *bytes.get(at + 1)? {
            // ^<\/\w[\w-]*+[ ]*+>
            b'/' if bytes.get(at + 2).is_some_and(|&b| is_word(b)) => {
                let end = skip_blanks(bytes, find(bytes, at + 2, |b| !is_name(b)));
                (bytes.get(end) == Some(&b'>')).then_some(end + 1)
            }
            b'!' => comment_end(bytes, at),
            // ^<\w[\w-]*+(?:[ ]*+attribute)*+[ ]*+\/?>
            b if is_word(b) => {
                let name_end = find(bytes, at + 1, |b| !is_name(b));
                self.tag_ends.find(bytes, name_end).map(|tag| tag.end)
            }
            _ => None,
        }?;
        Some((end, Inline::RawHtml(&self.text[at..end])))
    }

    /// `^&(#?+[0-9a-zA-Z]++);`
    fn special_character(&self, at: usize) -> Option<(usize, Inline<'t>)> {
        let mut start = at + 1;
        if self.bytes.get(start) == Some(&b'#') {
            start += 1;
        }
        let end = find(self.bytes, start, |b| !b.is_ascii_alphanumeric());
        (end > start && self.bytes.get(end) == Some(&b';'))
            .then(|| (end + 1, Inline::RawHtml(&self.text[at..=end])))
    }

    /// `^~~(?=\S)(.+?)(?<=\S)~~`
    fn strikethrough(&mut self, at: usize) -> Option<(usize, Inline<'t>)> {
        let bytes = self.bytes;
        let start = at + 2;
        if bytes.get(at + 1) != Some(&b'~') || bytes.get(start).is_none_or(|&b| is_space(b)) {
            return None;
        }
        // It ends on the same line.
        let end = self.strike_end.find(start + 1, |mut at| {
            while let Some(found) = memchr::memchr2(b'~', b'\n', &bytes[at..]) {
                at += found;
                let is_end = bytes[at..].starts_with(b"~~") && !is_space(bytes[at - 1]);
                if is_end || bytes[at] == b'\n' {
                    return at;
                }
                at += 1;
            }
            bytes.len()
        });
        (bytes.get(end) == Some(&b'~'))
            .then(|| (end + 2, Inline::Nested("del", &self.text[start..end])))
    }

    /// `inlineEscapeSequence`
    fn escape_sequence(&self, at: usize) -> Option<(usize, Inline<'t>)> {
        let escaped = self.bytes.get(at + 1)?;
        b"\\`*_{}[]()>#+-.!|~"
            .contains(escaped)
            .then(|| (at + 2, Inline::RawHtml(&self.text[at + 1..at + 2])))
    }

    /// The first pair of brackets from `at` on.
    fn brackets(&mut self, at: usize) -> Option<(usize, usize)> {
        let pairs = self.brackets.get_or_init(|| {
            let mut pairs = Vec::new();
            let mut open = Vec::new();
            for at in memchr::memchr2_iter(b'[', b']', self.bytes) {
                if self.bytes[at] == b'[' {
                    open.push(pairs.len());
                    pairs.push((at, 0));
                } else if let Some(pair) = open.pop() {
                    let (_, close): &mut (usize, usize) = &mut pairs[pair];
                    *close = at;
                }
            }
            pairs.retain(|&(_, close)| close > 0);
            pairs
        });
        while pairs.get(self.bracket)?.0 < at {
            self.bracket += 1;
        }
        pairs.get(self.bracket).copied()
    }

    /// The first `]` from `at` on, if it is on the same line.
    fn label_end(&mut self, at: usize) -> Option<usize> {
        let bytes = self.bytes;
        let end = self
            .label_end
            .find(at, |at| find(bytes, at, |b| matches!(b, b']' | b'\n')));
        (bytes.get(end) == Some(&b']')).then_some(end)
    }

    /// `^\[\^(.+?)\]`: where the `]` is.
    fn footnote_end(&mut self, at: usize) -> Option<usize> {
        let bytes = self.bytes;
        if bytes.get(at + 1) != Some(&b'^') || matches!(bytes.get(at + 2), None | Some(b'\n')) {
            return None;
        }
        // The label has at least one byte, which may be such a bracket itself.
        let end = self
            .footnote_end
            .find(at + 3, |at| find(bytes, at, |b| matches!(b, b']' | b'\n')));
        (bytes.get(end) == Some(&b']')).then_some(end)
    }

    /// The address and title of a link:
    /// `^[(]\s*+((?:[^ ()]++|[(][^ )]+[)])++)(?:[ ]+("[^"]*+"|\'[^\']*+\'))?\s*+[)]`
    fn target(&mut self, at: usize) -> Option<(usize, Target<'t>)> {
        if self.bytes.get(at) != Some(&b'(') {
            return None;
        }
        let start = self.skip_space(at + 1);
        let address_end = self.address_end(start);
        if address_end == start {
            return None;
        }
        let end = match self.link_ends.get(&address_end) {
            Some(end) => *end,
            None => {
                let end = self.link_end(address_end);
                self.link_ends.insert(address_end, end);
                end
            }
        };
        let (end, title) = end?;
        let url = &self.text[start..address_end];
        Some((end, Target::Here { url, title }))
    }

    /// An address may have brackets in it, but not in each other.
    fn address_end(&mut self, start: usize) -> usize {
        let bytes = self.bytes;
        let mut seen = Vec::new();
        let mut at = start;
        let end = loop {
            at = find(bytes, at, |b| matches!(b, b' ' | b'(' | b')'));
            if bytes.get(at) != Some(&b'(') {
                break at;
            }
            if let Some(&end) = self.address_ends.get(&at) {
                break end;
            }
            seen.push(at);
            let close = self
                .inner_end
                .find(at + 1, |at| find(bytes, at, |b| matches!(b, b' ' | b')')));
            if close == at + 1 || bytes.get(close) != Some(&b')') {
                break at;
            }
            at = close + 1;
        };
        self.address_ends
            .extend(seen.into_iter().map(|at| (at, end)));
        end
    }

    /// The title after an address, and the end of the link.
    fn link_end(&self, address_end: usize) -> LinkEnd<'t> {
        let bytes = self.bytes;
        let mut end = address_end;
        let mut title = None;
        let quote = skip_blanks(bytes, address_end);
        if quote > address_end
            && let Some(mark @ (b'"' | b'\'')) = bytes.get(quote)
        {
            let length = memchr::memchr(*mark, &bytes[quote + 1..])?;
            title = Some(&self.text[quote + 1..quote + 1 + length]);
            end = quote + length + 2;
        }
        end = find(bytes, end, |b| !is_space(b));
        (bytes.get(end) == Some(&b')')).then_some((end + 1, title))
    }

    /// `inlineEmphasis`
    fn emphasis(&mut self, at: usize) -> Option<(usize, Inline<'t>)> {
        let byte = self.bytes[at];
        let is_double = self.bytes.get(at + 1)? == &byte;
        let mut read = |is_strong: bool| {
            let width = if is_strong { 2 } else { 1 };
            let start = at + width;
            let close = self.emphasis_end(Mark { byte, is_strong }, start)?;
            let name = if is_strong { "strong" } else { "em" };
            Some((
                close + width,
                Inline::Nested(name, &self.text[start..close]),
            ))
        };
        is_double
            .then(|| read(true))
            .flatten()
            .or_else(|| read(false))
    }

    /// Where the text that starts at `start` has its closing mark, by one of
    ///
    /// ```text
    /// ^[*]{2}((?:\\\*|[^*]|[*][^*]*+[*])+?)[*]{2}(?![*])
    /// ^__((?:\\_|[^_]|_[^_]*+_)+?)__(?!_)
    /// ^[*]((?:\\\*|[^*]|[*][*][^*]+?[*][*])+?)[*](?![*])
    /// ^_((?:\\_|[^_]|__[^_]*__)+?)_(?!_)\b
    /// ```
    ///
    /// They take the first way that leads to an end. This tries them in the
    /// same order, but goes on from each place only once: what comes of it
    /// doesn't depend on where the text started.
    fn emphasis_end(&mut self, mark: Mark, start: usize) -> Option<usize> {
        let bytes = self.bytes;
        let text = self.text;
        let kind = usize::from(mark.is_strong) * 2 + usize::from(mark.byte == b'_');
        let known = &mut self.emphasis[kind];
        let step = |at| Step {
            at,
            tried: 0,
            cost: 0,
            parts: 0,
            tries: 0,
        };
        let mut steps = vec![step(start)];
        let mut result: Option<Outcome> = None;
        loop {
            let is_first = steps.len() == 1;
            let last = steps.last_mut()?;
            if let Some(outcome) = result.take() {
                // Back from the way that was tried.
                last.parts = last.parts.max(outcome.parts + last.cost);
                last.tries = last.tries.saturating_add(outcome.tries).saturating_add(1);
                if outcome.close.is_some() {
                    result = Some(Outcome {
                        close: outcome.close,
                        parts: last.parts,
                        tries: last.tries,
                    });
                }
            }
            if result.is_none() {
                match mark.next_part(bytes, last.at, last.tried) {
                    Some((tried, next, cost)) => {
                        last.tried = tried;
                        last.cost = cost;
                        if let Some(outcome) = known.get(next) {
                            result = Some(outcome);
                        } else if mark.closes(text, next) {
                            result = Some(Outcome {
                                close: Some(next),
                                parts: 0,
                                tries: 0,
                            });
                        } else {
                            steps.push(step(next));
                        }
                        continue;
                    }
                    None => {
                        result = Some(Outcome {
                            close: None,
                            parts: last.parts,
                            tries: last.tries,
                        });
                    }
                }
            }
            let outcome = result?;
            if is_first {
                let close = outcome
                    .close
                    .filter(|_| outcome.parts <= EMPHASIS_PARTS && outcome.tries < TRIES.end)?;
                if outcome.tries >= TRIES.start {
                    self.doubt = Some(NEAR_LIMIT);
                }
                return Some(close);
            }
            known.set(last.at, outcome, bytes.len());
            steps.pop();
        }
    }

    /// `\bhttps?+:[\/]{2}[^\s<]+\b\/*+`, with the flags `u` and `i`: the first
    /// address after `start`, for the `:` at `marker`.
    fn url(&mut self, start: usize, marker: usize) -> Option<Found<'t>> {
        // PHP can't match a text that starts inside a character.
        if self.bytes.get(marker + 2) != Some(&b'/') || !self.text.is_char_boundary(start) {
            return None;
        }
        // Parsedown looks for a small `http` first, but takes any other then.
        let bytes = self.bytes;
        let last_http = self
            .last_http
            .get_or_init(|| memchr::memmem::rfind(bytes, b"http"));
        if last_http.is_none_or(|last| last < start) {
            return None;
        }
        let (at, end) = match self.url_at(start) {
            Some(end) => (start, end),
            None => {
                let at = self.next_url(start + 1);
                (at, self.url_at(at)?)
            }
        };
        (at <= marker).then(|| Found {
            start: at,
            end,
            inline: Inline::Address {
                scheme: "",
                address: &self.text[at..end],
            },
        })
    }

    /// The end of the address that starts at `at`, if there is one.
    fn url_at(&mut self, at: usize) -> Option<usize> {
        let text = self.text;
        let rest = &text[at..];
        if !rest.get(..4)?.eq_ignore_ascii_case("http") {
            return None;
        }
        // Without regard to case, the long s is an s as well.
        let rest = rest[4..]
            .strip_prefix(['s', 'S', 'ſ'])
            .unwrap_or(&rest[4..]);
        let start = text.len() - rest.strip_prefix("://")?.len();
        let known = &mut self.url_end;
        let limit = known.limit.find(start, |at| {
            let end = text[at..].find(|c| c == '<' || is_wide_space(c));
            end.map_or(text.len(), |length| at + length)
        });
        let is_known = known.searched.is_some_and(|(searched, from)| {
            searched == limit && (from <= start || known.end.is_some())
        });
        if !is_known {
            // The last `\b` is after the last word.
            let address = &text[start..limit];
            let word_end = start + address.trim_end_matches(|c| !is_word_char(c)).len();
            known.searched = Some((limit, start));
            known.end = (word_end > start).then(|| {
                let end = find(text.as_bytes(), word_end, |b| b != b'/');
                (word_end, end)
            });
        }
        let (word_end, end) = known.end?;
        (word_end > start).then_some(end)
    }

    /// Where the first address from `at` on starts, or the end.
    fn next_url(&mut self, at: usize) -> usize {
        let mut next = std::mem::take(&mut self.url);
        let found = next.find(at, |at| {
            let text = self.text;
            memchr::memchr2_iter(b'h', b'H', &self.bytes[at..])
                .map(|found| at + found)
                .find(|&at| {
                    let before = text[..at].chars().next_back();
                    before.is_none_or(|c| !is_word_char(c)) && self.url_at(at).is_some()
                })
                .unwrap_or(text.len())
        });
        self.url = next;
        found
    }
}

/// `^<!---?[^>-](?:-?+[^-])*-->`, from the `<` at `at`.
fn comment_end(bytes: &[u8], at: usize) -> Option<usize> {
    let mut start = at + 4;
    if !bytes[at..].starts_with(b"<!--") {
        return None;
    }
    if bytes.get(start) == Some(&b'-') {
        start += 1;
    }
    if matches!(bytes.get(start)?, b'>' | b'-') {
        return None;
    }
    let text = &bytes[start + 1..];
    let length = memchr::memmem::find(text, b"--")?;
    let parts = text[..length].iter().filter(|&&b| b != b'-').count();
    (text.get(length + 2) == Some(&b'>') && parts <= COMMENT_PARTS).then(|| start + length + 4)
}

impl Mark {
    /// The next way to go on from `at`, after those that were `tried`: its
    /// number, where it leads to and how many parts it takes.
    fn next_part(self, bytes: &[u8], at: usize, tried: u8) -> Option<(u8, usize, usize)> {
        let Mark { byte, is_strong } = self;
        let is_escaped_mark = |at: usize| bytes.get(at + 1) == Some(&byte);
        match *bytes.get(at)? {
            // An escaped mark, or the `\` alone.
            b'\\' if is_escaped_mark(at) => match tried {
                0 => Some((1, at + 2, 1)),
                1 => Some((2, at + 1, 1)),
                _ => None,
            },
            _ if tried > 0 => None,
            // Marks of the other kind, with text in between.
            b if b == byte => {
                let next = |at: usize| Some(at + memchr::memchr(byte, bytes.get(at..)?)?);
                let end = if is_strong {
                    next(at + 1)? + 1
                } else {
                    let end = next(at + 2).filter(|_| bytes[at + 1] == byte)?;
                    // `**` needs something in it, but `__` doesn't.
                    let is_empty = end == at + 2 && byte == b'*';
                    if is_empty || !is_escaped_mark(end) {
                        return None;
                    }
                    end + 2
                };
                Some((1, end, 1))
            }
            // All text up to the next place where there is a choice.
            _ => {
                let mut end = at;
                while let Some(&b) = bytes.get(end)
                    && b != byte
                    && !(b == b'\\' && is_escaped_mark(end))
                {
                    end += 1;
                }
                let text = &bytes[at..end];
                let parts = if byte == b'_' {
                    // Characters, which is all bytes but the later ones of each.
                    text.iter().filter(|&&b| b & 0xc0 != 0x80).count()
                } else {
                    text.len()
                };
                Some((1, end, parts))
            }
        }
    }

    /// Whether the closing mark can be at `at`.
    fn closes(self, text: &str, at: usize) -> bool {
        let Mark { byte, is_strong } = self;
        let width = if is_strong { 2 } else { 1 };
        let rest = &text.as_bytes()[at..];
        if rest.len() < width || !rest[..width].iter().all(|&b| b == byte) {
            return false;
        }
        match text[at + width..].chars().next() {
            Some(c) if c == char::from(byte) => false,
            Some(c) if byte == b'_' && !is_strong => !is_word_char(c),
            _ => true,
        }
    }
}
