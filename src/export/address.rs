//! Finds the addresses which Alola made in a text, in whatever way a template
//! has encoded them.

use percent_encoding::utf8_percent_encode;

use crate::content::URL_ENCODED;

/// What can be the host in the addresses of an export. They are fixed, so that
/// two exports of one site are the same. No letter comes twice in one, so each
/// piece of it is in one place only.
pub(super) const HOSTS: [&str; 4] = [
    "qkm3gh9wpv7tb5x4c86r",
    "fg5rpw2z8ch7bk964njm",
    "vh8tng3rqd2km9xj7w6c",
    "hz96q5fmw2pb3x8t7c4j",
];

/// The base URL that pages are made with.
pub(super) fn base(host: &str) -> String {
    format!("https://{host}/")
}

/// So many characters of the host in a row are a piece of it.
const PIECE: usize = 6;

/// Whether a text of the site has something that would be taken for a piece of
/// this host. `text` may be in any case.
pub(super) fn is_in(text: &str, host: &str) -> bool {
    !pieces(&text.to_ascii_lowercase(), host).is_empty()
}

/// Takes away what is left of the made-up address in a finished page, as a
/// template can cut it or change its case. `whole` stands for all of it. `None`
/// if there is nothing.
pub(super) fn cleaned(text: &str, host: &str, whole: &str) -> Option<String> {
    let pieces = pieces(&text.to_ascii_lowercase(), host);
    if pieces.is_empty() {
        return None;
    }
    let mut out = String::new();
    let mut done = 0;
    for piece in pieces {
        out.push_str(&text[done..piece.start]);
        if piece.is_all {
            out.push_str(whole);
        }
        done = piece.end;
    }
    out.push_str(&text[done..]);
    Some(out)
}

/// A part of a text.
struct Piece {
    /// With what is in front of the host.
    start: usize,
    end: usize,
    /// Whether it has the whole host.
    is_all: bool,
}

/// `text` is in lower case. Any run of the host's characters counts if it is
/// long enough. A shorter start of it only counts after `https://`, and if the
/// address breaks off there: `//` and two letters can be in any picture that is
/// written as text.
fn pieces(text: &str, host: &str) -> Vec<Piece> {
    let (bytes, host) = (text.as_bytes(), host.as_bytes());
    let mut places = [None; 256];
    for (place, b) in host.iter().enumerate() {
        places[usize::from(*b)] = Some(place);
    }
    let mut found = Vec::new();
    let (mut at, mut done) = (0, 0);
    while let Some(b) = bytes.get(at) {
        let Some(place) = places[usize::from(*b)] else {
            at += 1;
            continue;
        };
        let same = bytes[at..].iter().zip(&host[place..]);
        let length = same.take_while(|(a, b)| a == b).count();
        let (start, end) = (at, at + length);
        at = end;
        let before = &text[done..start];
        let scheme = STARTS
            .iter()
            .find(|(scheme, _)| place == 0 && before.ends_with(scheme));
        let next = match bytes.get(end) {
            Some(b'.') => bytes.get(end + 1),
            next => next,
        };
        let goes_on = |b: &u8| b.is_ascii_alphanumeric() || b"-_/:@%\\".contains(b);
        let is_short = scheme.is_some_and(|(scheme, _)| scheme.starts_with("http"))
            && !next.is_some_and(goes_on);
        if length < PIECE && !is_short {
            continue;
        }
        found.push(Piece {
            start: start - scheme.map_or(0, |(scheme, _)| scheme.len()),
            end,
            is_all: length == host.len(),
        });
        done = end;
    }
    found
}

/// How an address is written.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Form {
    Plain,
    /// `https:\/\/`, as JSON has it, or with `\u003A`.
    Script,
    /// `https%3A%2F%2F`, as a part of another address.
    Percent,
    /// The same, encoded once more.
    PercentTwice,
    /// `https&#x3A;&#x2F;&#x2F;`, from Twig's `html_attr`.
    Attribute,
    /// The host alone.
    Host,
}

/// What can be in front of the host. The longest of each kind comes first.
const STARTS: [(&str, Form); 13] = [
    ("https://", Form::Plain),
    ("http://", Form::Plain),
    ("//", Form::Plain),
    (r"https:\/\/", Form::Script),
    (r"http:\/\/", Form::Script),
    (r"https\u003a\/\/", Form::Script),
    (r"https\u003a\u002f\u002f", Form::Script),
    (r"\/\/", Form::Script),
    ("https%3a%2f%2f", Form::Percent),
    ("http%3a%2f%2f", Form::Percent),
    ("https%253a%252f%252f", Form::PercentTwice),
    ("https&#x3a;&#x2f;&#x2f;", Form::Attribute),
    ("http&#x3a;&#x2f;&#x2f;", Form::Attribute),
];

/// An address in a text.
#[derive(Debug)]
pub(super) struct Found {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) form: Form,
    /// What follows the host, decoded to an ordinary address.
    pub(super) tail: String,
}

/// The first address with the host `name` at or after `from`.
pub(super) fn find(text: &str, from: usize, name: &str) -> Option<Found> {
    let host = from + text[from..].find(name)?;
    let before = &text.as_bytes()[from..host];
    let start = STARTS.iter().find(|(start, _)| {
        before
            .len()
            .checked_sub(start.len())
            .is_some_and(|at| before[at..].eq_ignore_ascii_case(start.as_bytes()))
    });
    let (length, form) = start.map_or((0, Form::Host), |(start, form)| (start.len(), *form));
    let after = host + name.len();
    let (tail, taken) = match form {
        Form::Host => (String::new(), 0),
        form => tail(&text[after..], form),
    };
    Some(Found {
        start: host - length,
        end: after + taken,
        form,
        tail,
    })
}

/// Reads the rest of an address, and how many bytes of the text it takes.
fn tail(text: &str, form: Form) -> (String, usize) {
    let mut bytes: Vec<u8> = Vec::new();
    // Where each byte ends in the text.
    let mut ends = Vec::new();
    let mut at = 0;
    while let Some((c, length)) = unit(&text[at..], form) {
        // An address goes on with one of these after the host.
        if bytes.is_empty() && !"/?#".contains(c) {
            break;
        }
        at += length;
        match c {
            // A byte of a longer character.
            '\u{80}'..='\u{ff}' if matches!(form, Form::Percent | Form::PercentTwice) => {
                bytes.push(c as u8);
                ends.push(at);
            }
            c => {
                let mut buffer = [0; 4];
                for b in c.encode_utf8(&mut buffer).bytes() {
                    bytes.push(b);
                    ends.push(at);
                }
            }
        }
    }
    // The end of a sentence isn't a part of the address.
    while bytes.last().is_some_and(|b| b".,;:!".contains(b)) {
        bytes.pop();
        ends.pop();
    }
    let taken = ends.last().copied().unwrap_or(0);
    (String::from_utf8_lossy(&bytes).into_owned(), taken)
}

/// The next character of an address, and its length in the text. `None` where
/// the address ends.
fn unit(text: &str, form: Form) -> Option<(char, usize)> {
    let c = text.chars().next()?;
    let plain = |c: char| !c.is_whitespace() && !c.is_control() && !"\"'<>()`\\{}|^[]".contains(c);
    let hex = |start: usize, length: usize| {
        let digits = text.get(start..start + length)?;
        u32::from_str_radix(digits, 16).ok()
    };
    let (c, length) = match form {
        Form::Plain | Form::Script if c == '&' => {
            let ends = [
                "&quot;", "&#039;", "&#39;", "&apos;", "&lt;", "&gt;", "&nbsp;",
            ];
            if ends.iter().any(|end| text.starts_with(end)) {
                return None;
            }
            (c, 1)
        }
        Form::Script if text.starts_with(r"\/") => ('/', 2),
        Form::Script if text.starts_with(r"\u") => {
            let first = hex(2, 4)?;
            match char::from_u32(first) {
                Some(c) => (c, 6),
                None => {
                    let second = text
                        .get(6..8)
                        .filter(|s| *s == r"\u")
                        .and_then(|_| hex(8, 4))?;
                    let c = char::decode_utf16([first as u16, second as u16])
                        .next()?
                        .ok()?;
                    (c, 12)
                }
            }
        }
        Form::Percent if c == '%' => (char::from_u32(hex(1, 2)?)?, 3),
        Form::PercentTwice if text.starts_with("%25") => (char::from_u32(hex(3, 2)?)?, 5),
        Form::Percent | Form::PercentTwice => {
            let is_same = c.is_ascii_alphanumeric() || "-_.~".contains(c);
            return is_same.then_some((c, 1));
        }
        Form::Attribute if text.starts_with("&amp;") => ('&', 5),
        Form::Attribute if text.starts_with("&#x") => {
            let end = text.find(';').filter(|end| *end < 12)?;
            (char::from_u32(hex(3, end - 3)?)?, end + 1)
        }
        Form::Attribute => {
            let is_same = c.is_ascii_alphanumeric() || "-_.,".contains(c);
            return is_same.then_some((c, 1));
        }
        _ => (c, c.len_utf8()),
    };
    plain(c).then_some((c, length))
}

/// Writes an address in this form.
pub(super) fn encoded(address: &str, form: Form) -> String {
    let percent = |text: &str| utf8_percent_encode(text, URL_ENCODED).to_string();
    match form {
        Form::Plain | Form::Host => address.to_owned(),
        Form::Script => address.replace('/', r"\/"),
        Form::Percent => percent(address),
        Form::PercentTwice => percent(&percent(address)),
        Form::Attribute => super::html::escaped(address),
    }
}
