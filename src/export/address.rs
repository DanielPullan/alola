//! Finds the addresses which Alola made in a text, in whatever way a template
//! has encoded them.

use percent_encoding::utf8_percent_encode;

use crate::content::URL_ENCODED;

/// The host in the addresses of an export. No site has it.
pub(super) const HOST: &str = "alolaexport7q2x9k";

/// The base URL that pages are made with.
pub(super) const BASE: &str = "https://alolaexport7q2x9k/";

/// Each cut or changed piece of the host has one of these in it. Shorter ones
/// could be ordinary words, such as `export`.
const PIECES: [&str; 8] = [
    "alolae",
    "olaexport",
    "export7",
    "xport7q",
    "port7q2",
    "ort7q2x",
    "rt7q2x9",
    "t7q2x9k",
];

/// Takes away what is left of the made-up address in a finished page, as a
/// template can cut it or change its case. `whole` stands for all of it. `None`
/// if there is nothing.
pub(super) fn cleaned(text: &str, whole: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let mut out = String::new();
    let mut done = 0;
    while let Some((start, end, is_all)) = piece(&lower, done) {
        out.push_str(&text[done..start]);
        if is_all {
            out.push_str(whole);
        }
        done = end;
    }
    if done == 0 {
        return None;
    }
    out.push_str(&text[done..]);
    Some(out)
}

/// The first piece at or after `from`, with what is in front of the host, and
/// whether it is the whole host. `lower` is in lower case.
fn piece(lower: &str, from: usize) -> Option<(usize, usize, bool)> {
    let (bytes, host) = (lower.as_bytes(), HOST.as_bytes());
    let long = PIECES.iter().filter_map(|seed| {
        let at = from + lower[from..].find(seed)?;
        let in_host = HOST.find(seed)?;
        let before = (0..in_host)
            .take_while(|n| at - from > *n && bytes[at - n - 1] == host[in_host - n - 1]);
        let after = (in_host + seed.len()..host.len())
            .zip(at + seed.len()..bytes.len())
            .take_while(|(h, b)| host[*h] == bytes[*b]);
        let (before, after) = (before.count(), after.count());
        let is_all = before + seed.len() + after == host.len();
        let is_start = before == in_host;
        Some((at - before, at + seed.len() + after, is_all, is_start))
    });
    let long = long.min_by_key(|found| found.0);
    // Only the start of the host, and then the address breaks off.
    let short = ["https://", r"https:\/\/"].iter().filter_map(|scheme| {
        lower[from..].match_indices(scheme).find_map(|(at, _)| {
            let start = from + at + scheme.len();
            let rest = &bytes[start..];
            let same = rest.iter().zip(host).take_while(|(a, b)| a == b).count();
            let goes_on = |b: &u8| b.is_ascii_alphanumeric() || b"-_/:@%\\".contains(b);
            let next = match rest.get(same) {
                Some(b'.') => rest.get(same + 1),
                next => next,
            };
            let is_cut = !next.is_some_and(goes_on);
            ((2..6).contains(&same) && is_cut).then_some((start, start + same, false, true))
        })
    });
    let (start, end, is_all, is_start) = short.chain(long).min_by_key(|found| found.0)?;
    let scheme = STARTS
        .iter()
        .find(|(scheme, _)| is_start && lower[from..start].ends_with(scheme));
    let length = scheme.map_or(0, |(scheme, _)| scheme.len());
    Some((start - length, end, is_all))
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

/// The first address at or after `from`.
pub(super) fn find(text: &str, from: usize) -> Option<Found> {
    let host = from + text[from..].find(HOST)?;
    let before = &text.as_bytes()[from..host];
    let start = STARTS.iter().find(|(start, _)| {
        before
            .len()
            .checked_sub(start.len())
            .is_some_and(|at| before[at..].eq_ignore_ascii_case(start.as_bytes()))
    });
    let (length, form) = start.map_or((0, Form::Host), |(start, form)| (start.len(), *form));
    let after = host + HOST.len();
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
