//! Filters for text.

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt::Write;

use minijinja::value::Value;
use minijinja::{Error, State};
use percent_encoding::utf8_percent_encode;

use super::value::{
    Builder, Php, charge, check_count, escape, fail, is_array, list, note, php, printed, text,
    whole,
};
use super::{Args, Helper, filter, function};
use crate::content::URL_ENCODED;
use crate::theme::translate::ESCAPES;

pub(super) const HELPERS: &[Helper] = &[
    function("twig_concat", &[], |state, args| {
        let mut out = Builder::default();
        for part in args.all() {
            out.push(&printed(state, part)?)?;
        }
        Ok(out.0.into())
    }),
    filter("safe", &[], |state, args| {
        Ok(safe(printed(state, args.get(0))?.into()))
    }),
    filter("twig_escape", &[], |state, args| {
        Ok(match php(args.get(0)) {
            Php::Safe(_) => args.get(0).clone(),
            _ => safe(escape(&printed(state, args.get(0))?)?),
        })
    }),
    filter("escape", &["strategy"], twig_escape_filter),
    filter("capitalize", &[], |_, args| {
        let text = text(args.get(0))?;
        let mut chars = text.chars();
        let first: String = chars
            .by_ref()
            .take(1)
            .flat_map(char::to_uppercase)
            .collect();
        Ok((first + &chars.as_str().to_lowercase()).into())
    }),
    filter("lower", &[], |_, args| {
        Ok(text(args.get(0))?.to_lowercase().into())
    }),
    filter("upper", &[], |_, args| {
        Ok(text(args.get(0))?.to_uppercase().into())
    }),
    filter(
        "title",
        &[],
        |_, args| Ok(title(&text(args.get(0))?).into()),
    ),
    filter("nl2br", &[], nl2br),
    filter("replace", &["from"], replace),
    filter("spaceless", &[], spaceless),
    filter("split", &["delimiter", "limit"], split),
    filter("striptags", &[], |_, args| {
        Ok(strip_tags(&text(args.get(0))?, false).into())
    }),
    filter("trim", &["characterMask", "side"], trim),
];

fn safe(text: String) -> Value {
    Value::from_safe_string(text)
}

fn twig_escape_filter(_: &State, args: &Args) -> Result<Value, Error> {
    let how = match args.given(1) {
        Some(how) => text(how)?,
        None => "html".into(),
    };
    let escape: fn(&str) -> Result<String, Error> = match &*how {
        "html" => escape,
        "html_attr" => |text| escape_letters(text, "-_.,", escape_for_attribute),
        "js" => |text| escape_letters(text, "_.,", escape_for_script),
        "css" => |text| escape_letters(text, "", |c, out| write!(out, "\\{:X} ", c as u32)),
        "url" => |text| Ok(utf8_percent_encode(text, URL_ENCODED).to_string()),
        _ => {
            let start: String = how.chars().take(40).collect();
            return Err(fail(format!(
                "there is no kind of escaping \"{start}\"; these work: {}",
                ESCAPES.join(", ")
            )));
        }
    };
    Ok(match php(args.get(0)) {
        Php::Text(text) | Php::Safe(text) => escape(text)?.into(),
        _ => args.get(0).clone(),
    })
}

/// Escapes everything but the letters a to z, digits and `kept`.
fn escape_letters(
    text: &str,
    kept: &str,
    escape: fn(char, &mut String) -> std::fmt::Result,
) -> Result<String, Error> {
    let mut out = Builder(String::with_capacity(text.len()));
    let mut escaped = String::new();
    for c in text.chars() {
        escaped.clear();
        if c.is_ascii_alphanumeric() || kept.contains(c) {
            escaped.push(c);
        } else {
            escape(c, &mut escaped).map_err(|e| fail(e.to_string()))?;
        }
        out.push(&escaped)?;
    }
    Ok(out.0)
}

/// For HTML attributes, also those without quotes.
fn escape_for_attribute(c: char, out: &mut String) -> std::fmt::Result {
    match c {
        '\t' | '\n' | '\r' => write!(out, "&#x{:02X};", c as u32),
        // HTML has no such characters. Twig goes by the first byte of a
        // character, so U+0080 to U+009F are not among them.
        '\0'..='\x1f' | '\x7f' => out.write_str("&#xFFFD;"),
        '"' => out.write_str("&quot;"),
        '&' => out.write_str("&amp;"),
        '<' => out.write_str("&lt;"),
        '>' => out.write_str("&gt;"),
        _ if c.is_ascii() => write!(out, "&#x{:02X};", c as u32),
        _ => write!(out, "&#x{:04X};", c as u32),
    }
}

/// For a text in JavaScript.
fn escape_for_script(c: char, out: &mut String) -> std::fmt::Result {
    match c {
        '\\' => out.write_str("\\\\"),
        '/' => out.write_str("\\/"),
        '\x08' => out.write_str("\\b"),
        '\x0c' => out.write_str("\\f"),
        '\n' => out.write_str("\\n"),
        '\r' => out.write_str("\\r"),
        '\t' => out.write_str("\\t"),
        _ => {
            for unit in c.encode_utf16(&mut [0; 2]) {
                write!(out, "\\u{unit:04X}")?;
            }
            Ok(())
        }
    }
}

/// PHP's `mb_convert_case` with `MB_CASE_TITLE`: a capital after anything
/// which isn't a letter or a mark that can be inside a word.
fn title(text: &str) -> String {
    let inside = |c: char| {
        "'.:^`\u{a8}\u{ad}\u{af}\u{b4}\u{b7}\u{b8}\u{2018}\u{2019}\u{2024}\u{2027}".contains(c)
            || ('\u{300}'..='\u{36f}').contains(&c)
            || ('\u{200b}'..='\u{200f}').contains(&c)
    };
    // Every letter is looked up.
    note(3 * text.len());
    let mut out = String::with_capacity(text.len());
    let mut in_word = false;
    for c in text.chars() {
        let is_cased = c.is_lowercase() || c.is_uppercase();
        if is_cased && !in_word {
            let mut upper = c.to_uppercase();
            out.extend(upper.next());
            out.extend(upper.flat_map(char::to_lowercase));
        } else {
            out.extend(c.to_lowercase());
        }
        in_word = is_cased || (in_word && inside(c));
    }
    out
}

fn nl2br(_: &State, args: &Args) -> Result<Value, Error> {
    let text = text(args.get(0))?;
    let mut out = Builder::default();
    let mut rest = &*text;
    while let Some(at) = rest.find(['\r', '\n']) {
        let ending = &rest[at..];
        let length = match ending.as_bytes() {
            [b'\r', b'\n', ..] | [b'\n', b'\r', ..] => 2,
            _ => 1,
        };
        out.push(&rest[..at])?;
        out.push("<br />")?;
        out.push(&ending[..length])?;
        rest = &ending[length..];
    }
    out.push(rest)?;
    Ok(out.0.into())
}

/// PHP's `strtr` with a map: the longest name first, and nothing is replaced
/// twice.
fn replace(state: &State, args: &Args) -> Result<Value, Error> {
    let subject = text(args.get(0))?;
    let pairs = args.array(1, "replace")?;
    let mut names: HashMap<Cow<[u8]>, Cow<str>> = HashMap::new();
    for (name, value) in &pairs {
        let name = match text(name)? {
            Cow::Borrowed(name) => Cow::Borrowed(name.as_bytes()),
            Cow::Owned(name) => Cow::Owned(name.into_bytes()),
        };
        if !name.is_empty() {
            names.insert(name, text(value)?);
        }
    }
    let mut lengths: Vec<usize> = names.keys().map(|name| name.len()).collect();
    lengths.sort_unstable_by(|a, b| b.cmp(a));
    lengths.dedup();
    // Looking up a name takes as long as it is.
    let work = lengths.iter().map(|length| 1 + length / 64).sum::<usize>();
    charge(state, work.saturating_mul(1 + subject.len() / 8))?;

    let bytes = subject.as_bytes();
    let mut out = Builder::default();
    let (mut at, mut done) = (0, 0);
    while at < bytes.len() {
        let found = lengths.iter().find_map(|&length| {
            let name = bytes.get(at..at + length)?;
            names.get(name).map(|value| (length, value))
        });
        match found {
            // Both ends of a name are between characters.
            Some((length, value)) => {
                out.push(&subject[done..at])?;
                out.push(value)?;
                at += length;
                done = at;
            }
            None => at += 1,
        }
    }
    out.push(&subject[done..])?;
    Ok(out.0.into())
}

/// The bytes PCRE's `\s` stands for.
const BLANKS: [char; 6] = [' ', '\t', '\n', '\r', '\u{b}', '\u{c}'];

/// What PHP's `trim` takes off if it isn't told otherwise.
const TRIMMED: [char; 6] = [' ', '\t', '\n', '\r', '\0', '\u{b}'];

fn spaceless(_: &State, args: &Args) -> Result<Value, Error> {
    let text = text(args.get(0))?;
    let mut out = String::with_capacity(text.len());
    let mut rest = &*text;
    while let Some(at) = rest.find('>') {
        out.push_str(&rest[..=at]);
        rest = &rest[at + 1..];
        let after = rest.trim_start_matches(BLANKS);
        if after.starts_with('<') {
            rest = after;
        }
    }
    out.push_str(rest);
    Ok(out.trim_matches(TRIMMED).into())
}

fn split(_: &State, args: &Args) -> Result<Value, Error> {
    let subject = text(args.get(0))?;
    let delimiter = text(args.get(1))?;
    let limit = args.not_null(2).map(whole).transpose()?;
    if delimiter.is_empty() {
        let size = usize::try_from(limit.unwrap_or(1).max(1)).unwrap_or(usize::MAX);
        let letters = subject.chars().count();
        if letters <= size {
            return Ok(list(vec![(&*subject).into()]));
        }
        check_count(letters.div_ceil(size))?;
        let mut parts = vec![String::new()];
        for (at, letter) in subject.chars().enumerate() {
            if at > 0 && at % size == 0 {
                parts.push(String::new());
            }
            if let Some(part) = parts.last_mut() {
                part.push(letter);
            }
        }
        return Ok(list(parts.into_iter().map(Value::from).collect()));
    }
    let at_most = match limit {
        Some(limit @ 0..) => usize::try_from(limit).unwrap_or(usize::MAX).max(1),
        _ => usize::MAX,
    };
    check_count(subject.splitn(at_most, &*delimiter).count())?;
    let mut parts: Vec<Value> = subject
        .splitn(at_most, &*delimiter)
        .map(Value::from)
        .collect();
    if let Some(dropped) = limit.filter(|limit| *limit < 0) {
        let dropped = usize::try_from(dropped.unsigned_abs()).unwrap_or(usize::MAX);
        parts.truncate(parts.len().saturating_sub(dropped));
    }
    Ok(list(parts))
}

/// PHP's `strip_tags`. With `spaces`, `< b>` is a tag too.
///
/// It follows PHP's own rules, so a `<` with no end takes the rest along. So
/// does `<?` without a `?>` which is outside of quotes and brackets.
pub(crate) fn strip_tags(text: &str, spaces: bool) -> String {
    #[derive(PartialEq)]
    enum In {
        Text,
        Tag,
        /// `<!` and what isn't a comment.
        Declaration,
        Comment,
        /// PHP code, from `<?`.
        Code,
    }
    let bytes = text.as_bytes();
    let before = |at: usize, by: usize| at.checked_sub(by).map(|at| bytes[at]);
    let is_blank = |at: usize| matches!(bytes.get(at), Some(b' ' | 9..=13));
    let mut out = String::with_capacity(text.len());
    let mut place = In::Text;
    // Tags inside a tag, and the quote which is open in one.
    let mut depth = 0_usize;
    let mut quote = None;
    // Brackets which are open in PHP code, and the last quote or bracket.
    let mut brackets = 0_i64;
    let mut last = '\0';
    for (at, c) in text.char_indices() {
        if c == '\0' {
            continue;
        }
        match place {
            In::Text => match c {
                '<' if spaces || !is_blank(at + 1) => place = In::Tag,
                '>' if depth > 0 => depth -= 1,
                _ => out.push(c),
            },
            In::Tag => match c {
                '<' if quote.is_none() && (spaces || !is_blank(at + 1)) => depth += 1,
                '>' if depth > 0 => depth -= 1,
                '>' if quote.is_none() => place = In::Text,
                '"' | '\'' if quote == Some(c) => quote = None,
                '"' | '\'' if quote.is_none() => quote = Some(c),
                '!' if before(at, 1) == Some(b'<') => place = In::Declaration,
                '?' if before(at, 1) == Some(b'<') => {
                    let name = bytes.get(at + 1..at + 4).unwrap_or_default();
                    if !name.eq_ignore_ascii_case(b"xml") {
                        brackets = 0;
                        place = In::Code;
                    }
                }
                _ => {}
            },
            In::Declaration => match c {
                '>' if depth > 0 => depth -= 1,
                '>' if quote.is_none() => place = In::Text,
                '"' | '\'' if quote == Some(c) => quote = None,
                '"' | '\'' if quote.is_none() => quote = Some(c),
                '-' if before(at, 1) == Some(b'-') && before(at, 2) == Some(b'!') => {
                    place = In::Comment;
                }
                'e' | 'E' if at >= 8 && bytes[at - 8..at].eq_ignore_ascii_case(b"<!doctyp") => {
                    place = In::Tag;
                }
                _ => {}
            },
            In::Code => match c {
                '(' if !['"', '\''].contains(&last) => {
                    last = c;
                    brackets += 1;
                }
                ')' if !['"', '\''].contains(&last) => {
                    last = c;
                    brackets -= 1;
                }
                '>' if depth > 0 => depth -= 1,
                '>' if quote.is_none()
                    && brackets == 0
                    && last != '"'
                    && before(at, 1) == Some(b'?') =>
                {
                    place = In::Text;
                }
                '"' | '\'' if before(at, 1) != Some(b'\\') => {
                    last = if last == c { '\0' } else { c };
                    if quote == Some(c) {
                        quote = None;
                    } else if quote.is_none() {
                        quote = Some(c);
                    }
                }
                _ => {}
            },
            In::Comment => {
                if c == '>' && before(at, 1) == Some(b'-') && before(at, 2) == Some(b'-') {
                    place = In::Text;
                    quote = None;
                }
            }
        }
    }
    out
}

/// The characters of a mask, in which `a..z` is a range. The ranges are in
/// order and don't touch.
fn masked(mask: &str) -> Vec<(char, char)> {
    let chars: Vec<char> = mask.chars().collect();
    let mut ranges = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        match chars[at..] {
            [first, '.', '.', last, ..] if last >= first => {
                ranges.push((first, last));
                at += 4;
            }
            [one, ..] => {
                ranges.push((one, one));
                at += 1;
            }
            [] => break,
        }
    }
    ranges.sort_unstable();
    let mut merged: Vec<(char, char)> = Vec::new();
    for (first, last) in ranges {
        match merged.last_mut() {
            Some((_, end)) if first <= *end => *end = last.max(*end),
            _ => merged.push((first, last)),
        }
    }
    merged
}

fn trim(state: &State, args: &Args) -> Result<Value, Error> {
    let subject = text(args.get(0))?;
    let mask = args
        .not_null(1)
        .map_or(Ok(TRIMMED.iter().collect::<String>().into()), text)?;
    // Each letter of the mask is put in order.
    charge(state, mask.len() / 2)?;
    let ranges = masked(&mask);
    let steps = 1 + (1 + ranges.len()).ilog2() as usize;
    charge(state, (1 + subject.len() / 32) * steps)?;
    let taken = |c: char| {
        let after = ranges.partition_point(|&(first, _)| first <= c);
        after > 0 && c <= ranges[after - 1].1
    };
    let side = match args.given(2) {
        Some(side) if is_array(side) => "".into(),
        Some(side) => text(side)?,
        None => "both".into(),
    };
    Ok(match &*side {
        "both" => subject.trim_matches(taken),
        "left" => subject.trim_start_matches(taken),
        "right" => subject.trim_end_matches(taken),
        _ => {
            return Err(fail(
                "the side of `trim` must be \"left\", \"right\" or \"both\"",
            ));
        }
    }
    .into())
}
