//! Brings HTML into one form, so that two pages which look the same compare as
//! the same. If it isn't sure, the pages stay different. `corpus/README.md`
//! lists the rules.

use std::fmt;

use ego_tree::iter::Edge;
use scraper::node::Element;
use scraper::{Html, Node};

/// Elements whose text is taken as it is. The browser shows the white space of
/// the first ones, and reads the others as something else than HTML.
const VERBATIM: &[&str] = &[
    "pre",
    "textarea",
    "listing",
    "xmp",
    "plaintext",
    "script",
    "style",
    "noscript",
    "iframe",
    "noembed",
    "noframes",
];

/// Where white space between the children is never shown.
const NO_SPACE: &[&str] = &[
    "html", "head", "table", "thead", "tbody", "tfoot", "tr", "colgroup",
];

/// Elements that have no end, so none is written.
const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track",
    "wbr",
];

/// A piece of a page.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Token {
    Doctype(String),
    /// The attributes are in alphabetical order.
    Open {
        name: String,
        attrs: Vec<(String, String)>,
        /// Such as `<br>`. No `Close` follows it.
        is_void: bool,
    },
    Close(String),
    /// Runs of white space are one space.
    Text(String),
    /// Text whose white space counts.
    Verbatim(String),
}

impl fmt::Display for Token {
    /// One line, whatever the text holds.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Token::Doctype(name) => write!(f, "<!DOCTYPE {name:?}>"),
            Token::Open { name, attrs, .. } => {
                write!(f, "<{name}")?;
                for (name, value) in attrs {
                    write!(f, " {name}={value:?}")?;
                }
                write!(f, ">")
            }
            Token::Close(name) => write!(f, "</{name}>"),
            Token::Text(text) => write!(f, "{text:?}"),
            Token::Verbatim(text) => write!(f, "raw {text:?}"),
        }
    }
}

/// The page in its one form, with one piece on each line.
pub fn normalise_html(html: &str) -> String {
    let lines: Vec<String> = tokens(html).iter().map(Token::to_string).collect();
    lines.join("\n")
}

/// The pieces of a page. Broken HTML is mended as browsers do it.
pub fn tokens(html: &str) -> Vec<Token> {
    let document = Html::parse_document(html);
    let mut out = Out::default();
    for edge in document.tree.root().traverse() {
        match edge {
            Edge::Open(node) => match node.value() {
                Node::Doctype(doctype) => out.tokens.push(Token::Doctype(
                    [doctype.name(), doctype.public_id(), doctype.system_id()]
                        .join(" ")
                        .trim_end()
                        .to_owned(),
                )),
                // A comment can be in the middle of a text, which goes on.
                Node::Text(text) => out.text.push_str(text),
                Node::Element(element) => out.open(element),
                _ => {}
            },
            Edge::Close(node) => {
                if let Node::Element(element) = node.value() {
                    out.close(element.name());
                }
            }
        }
    }
    out.tokens
}

#[derive(Default)]
struct Out {
    tokens: Vec<Token>,
    /// The text since the last tag.
    text: String,
    /// The elements around this place, and whether their text is verbatim.
    open: Vec<(String, bool)>,
}

impl Out {
    fn open(&mut self, element: &Element) {
        self.end_text(false);
        let name = element.name();
        let mut attrs: Vec<(String, String)> = element
            .attrs
            .iter()
            .map(|(name, value)| {
                let local = &name.local;
                let name = match &name.prefix {
                    Some(prefix) => format!("{prefix}:{local}"),
                    None => local.to_string(),
                };
                (name, value.to_string())
            })
            .collect();
        attrs.sort();
        if name == "meta" {
            hide_version(&mut attrs);
        }
        let shows_space = attrs
            .iter()
            .any(|(name, value)| name == "style" && value.to_lowercase().contains("white-space"));
        let is_verbatim = shows_space
            || VERBATIM.contains(&name)
            || self.open.last().is_some_and(|(_, verbatim)| *verbatim);
        self.open.push((name.to_owned(), is_verbatim));
        self.tokens.push(Token::Open {
            is_void: VOID.contains(&name),
            name: name.to_owned(),
            attrs,
        });
    }

    fn close(&mut self, name: &str) {
        self.end_text(true);
        self.open.pop();
        if !VOID.contains(&name) {
            self.tokens.push(Token::Close(name.to_owned()));
        }
    }

    fn end_text(&mut self, at_end: bool) {
        let text = std::mem::take(&mut self.text);
        let (parent, is_verbatim) = match self.open.last() {
            Some((name, is_verbatim)) => (name.as_str(), *is_verbatim),
            None => ("", false),
        };
        if text.is_empty() {
            return;
        }
        if is_verbatim {
            self.tokens.push(Token::Verbatim(text));
            return;
        }
        let mut text = collapse(&text);
        if parent == "body" {
            // The start and end of the page.
            if matches!(self.tokens.last(), Some(Token::Open { name, .. }) if name == "body") {
                text = text.trim_start_matches(' ').to_owned();
            }
            if at_end {
                text.truncate(text.trim_end_matches(' ').len());
            }
        }
        if text.is_empty() || text == " " && NO_SPACE.contains(&parent) {
            return;
        }
        self.tokens.push(Token::Text(text));
    }
}

/// What HTML takes as white space. A non-breaking space isn't.
fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{c}')
}

fn collapse(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if !is_space(c) {
            out.push(c);
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out
}

/// The tag which names the program that made the page. Pico and Alola are the
/// same here. Any other text stays.
fn hide_version(attrs: &mut [(String, String)]) {
    let is_generator = attrs
        .iter()
        .any(|(name, value)| name == "name" && value.eq_ignore_ascii_case("generator"));
    if !is_generator {
        return;
    }
    for (name, value) in attrs {
        if name == "content" && is_maker(value) {
            *value = "Pico or Alola".into();
        }
    }
}

/// Whether this is `Pico` or `Alola`, alone or with a version number.
fn is_maker(text: &str) -> bool {
    let (name, version) = match text.split_once([' ', '/']) {
        Some((name, version)) => (name, Some(version)),
        None => (text, None),
    };
    let is_number = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    ["pico", "alola"].contains(&&*name.to_ascii_lowercase())
        && version.is_none_or(|version| {
            let version = version.strip_prefix('v').unwrap_or(version);
            version.split('.').all(is_number)
        })
}
