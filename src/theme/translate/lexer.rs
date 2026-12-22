//! Splits a Twig file into text and tags, and the tags into tokens, by the
//! rules of Twig 1.x's own lexer. Whitespace control is applied here.

use super::Fail;

/// A part of the file. The counts are of line ends: those which whitespace
/// control took out are kept inside the tags, so that later lines keep their
/// numbers.
#[derive(Debug)]
pub(super) enum Piece {
    /// Never empty. The offset is where it starts.
    Text(String, usize),
    Comment {
        lead: usize,
        body: String,
        tail: usize,
        newline: bool,
    },
    Raw {
        lead: usize,
        open: usize,
        body: String,
        close: usize,
        tail: usize,
    },
    Tag(Tag),
}

#[derive(Debug)]
pub(super) struct Tag {
    /// `{{ }}`, not `{% %}`.
    pub print: bool,
    /// Where the tag starts and where its content ends.
    pub start: usize,
    pub end: usize,
    /// Line ends trimmed before the tag, inside it, and trimmed after it.
    pub lead: usize,
    pub inner: usize,
    pub tail: usize,
    /// Twig dropped the one line end straight after the tag.
    pub newline: bool,
    pub tokens: Vec<Token>,
}

#[derive(Debug, Clone)]
pub(super) struct Token {
    pub kind: Tok,
    pub at: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Tok {
    Name(String),
    Int(i64),
    Float(f64),
    Str(String),
    Op(&'static str),
    Punct(char),
    /// `#{` and its `}` in a string.
    InterpolationStart,
    InterpolationEnd,
    Arrow,
}

/// Longest first, as Twig tries them.
const OPERATORS: [&str; 30] = [
    "starts with",
    "ends with",
    "matches",
    "is not",
    "not in",
    "b-and",
    "b-xor",
    "b-or",
    "not",
    "and",
    "or",
    "is",
    "in",
    "==",
    "!=",
    "<=",
    ">=",
    "..",
    "//",
    "**",
    "??",
    "=",
    "<",
    ">",
    "+",
    "-",
    "~",
    "*",
    "/",
    "%",
];

/// `\s` in the regular expressions Twig uses.
pub(super) fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t'..=b'\r')
}

/// What `rtrim` removes.
fn is_trimmed(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0 | 0xb)
}

/// What `~` removes.
fn is_line_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | 0 | 0xb)
}

fn newlines(text: &str) -> usize {
    text.bytes().filter(|b| *b == b'\n').count()
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Tag,
    String,
    Interpolation,
}

/// `code` has only `\n` as line ends.
pub(super) fn lex(code: &str) -> Result<Vec<Piece>, Fail> {
    let mut lexer = Lexer { code, at: 0 };
    let mut pieces = Vec::new();
    while lexer.at < code.len() {
        lexer.piece(&mut pieces)?;
    }
    Ok(pieces)
}

struct Lexer<'a> {
    code: &'a str,
    at: usize,
}

impl Lexer<'_> {
    fn byte(&self, ahead: usize) -> Option<u8> {
        self.code.as_bytes().get(self.at + ahead).copied()
    }

    fn rest(&self) -> &str {
        &self.code[self.at..]
    }

    /// Skips the bytes which `wanted` accepts, and counts the line ends.
    /// `wanted` accepts ASCII only.
    fn skip(&mut self, wanted: fn(u8) -> bool) -> usize {
        let from = self.at;
        while self.byte(0).is_some_and(wanted) {
            self.at += 1;
        }
        newlines(&self.code[from..self.at])
    }

    fn eat(&mut self, text: &str) -> bool {
        let found = self.rest().starts_with(text);
        if found {
            self.at += text.len();
        }
        found
    }

    /// Text up to the next tag, and that tag.
    fn piece(&mut self, pieces: &mut Vec<Piece>) -> Result<(), Fail> {
        let from = self.at;
        let bytes = self.code.as_bytes();
        let open = memchr::memchr_iter(b'{', &bytes[from..])
            .map(|i| from + i)
            .find(|i| matches!(bytes.get(i + 1), Some(b'{' | b'%' | b'#')));
        let start = open.unwrap_or(self.code.len());
        let mut text = &self.code[from..start];
        self.at = (start + 2).min(self.code.len());
        let mut lead = 0;
        if open.is_some() {
            let trim: Option<fn(u8) -> bool> = match self.byte(0) {
                Some(b'-') => Some(is_trimmed),
                Some(b'~') => Some(is_line_space),
                _ => None,
            };
            if let Some(trim) = trim {
                self.at += 1;
                let kept = text.trim_end_matches(|c: char| c.is_ascii() && trim(c as u8));
                lead = newlines(&text[kept.len()..]);
                text = kept;
            }
        }
        if !text.is_empty() {
            pieces.push(Piece::Text(text.into(), from));
        }
        if open.is_none() {
            return Ok(());
        }
        pieces.push(match bytes[start + 1] {
            b'#' => self.comment(start, lead)?,
            b'%' => match self.raw(start, lead)? {
                Some(raw) => raw,
                None => self.tag(start, lead, false)?,
            },
            _ => self.tag(start, lead, true)?,
        });
        Ok(())
    }

    fn comment(&mut self, start: usize, lead: usize) -> Result<Piece, Fail> {
        let Some(end) = self.rest().find("#}") else {
            let hint = "add `#}` where the comment ends";
            return Err(Fail::new(start, "this comment is never closed", hint));
        };
        let body = &self.code[self.at..self.at + end];
        self.at += end + 2;
        let trim = body.bytes().next_back();
        let body = match trim {
            Some(b'-' | b'~') => &body[..body.len() - 1],
            _ => body,
        };
        let (tail, newline) = self.after(trim, true);
        Ok(Piece::Comment {
            lead,
            body: body.into(),
            tail,
            newline,
        })
    }

    /// What Twig drops after a tag: how many line ends `-` or `~` took, and
    /// whether the one straight after a plain `%}` or `#}` went.
    fn after(&mut self, trim: Option<u8>, drops_newline: bool) -> (usize, bool) {
        match trim {
            Some(b'-') => (self.skip(is_space), false),
            Some(b'~') => (self.skip(is_line_space), false),
            _ => (0, drops_newline && self.eat("\n")),
        }
    }

    /// Reads `-%}`, `~%}` or `%}`, with any space before it. Gives the line
    /// ends in that space, and the modifier.
    fn close(&mut self, end: &str) -> Option<(usize, Option<u8>)> {
        let from = self.at;
        let inner = self.skip(is_space);
        let trim = self.byte(0).filter(|b| matches!(b, b'-' | b'~'));
        self.at += usize::from(trim.is_some());
        if self.eat(end) {
            return Some((inner, trim));
        }
        self.at = from;
        None
    }

    /// `{% raw %}` or `{% verbatim %}`, up to its end.
    fn raw(&mut self, start: usize, lead: usize) -> Result<Option<Piece>, Fail> {
        let from = self.at;
        let mut open = self.skip(is_space);
        let name = ["raw", "verbatim"].into_iter().find(|name| self.eat(name));
        let (Some(name), Some((inner, trim))) = (name, self.close("%}")) else {
            self.at = from;
            return Ok(None);
        };
        open += inner + self.after(trim, false).0;
        let body = self.at;
        let end_name = format!("end{name}");
        while let Some(found) = self.rest().find("{%") {
            let end = self.at + found;
            self.at = end + 2;
            let before = self.byte(0).filter(|b| matches!(b, b'-' | b'~'));
            self.at += usize::from(before.is_some());
            let mut inner = self.skip(is_space);
            if !self.eat(&end_name) {
                self.at = end + 2;
                continue;
            }
            let Some((space, after)) = self.close("%}") else {
                self.at = end + 2;
                continue;
            };
            inner += space;
            let body = &self.code[body..end];
            let trim: fn(u8) -> bool = match before {
                Some(b'-') => is_trimmed,
                Some(_) => is_line_space,
                None => |_| false,
            };
            let kept = body.trim_end_matches(|c: char| c.is_ascii() && trim(c as u8));
            return Ok(Some(Piece::Raw {
                lead,
                open,
                body: kept.into(),
                close: newlines(&body[kept.len()..]) + inner,
                tail: self.after(after, false).0,
            }));
        }
        Err(Fail::new(
            start,
            format!("this `{name}` block is never closed"),
            format!("add `{{% end{name} %}}` where it ends"),
        ))
    }

    fn tag(&mut self, start: usize, lead: usize, print: bool) -> Result<Piece, Fail> {
        let from = self.at;
        let end_mark = if print { "}}" } else { "%}" };
        let mut tokens = Vec::new();
        let mut states = vec![State::Tag];
        let mut brackets: Vec<(char, usize)> = Vec::new();
        loop {
            match states.last() {
                Some(State::String) => self.string_part(&mut tokens, &mut states, &mut brackets)?,
                Some(State::Interpolation) if brackets.last().is_some_and(|b| b.0 == '#') => {
                    let before = self.at;
                    self.skip(is_space);
                    let at = self.at;
                    if self.eat("}") {
                        brackets.pop();
                        states.pop();
                        let kind = Tok::InterpolationEnd;
                        tokens.push(Token { kind, at });
                    } else {
                        self.at = before;
                        self.token(start, &mut tokens, &mut states, &mut brackets)?;
                    }
                }
                _ => {
                    let end = self.at;
                    if brackets.is_empty()
                        && let Some((_, trim)) = self.close(end_mark)
                    {
                        let inner = newlines(&self.code[from..self.at]);
                        let (tail, newline) = self.after(trim, !print);
                        return Ok(Piece::Tag(Tag {
                            print,
                            start,
                            end,
                            lead,
                            inner,
                            tail,
                            newline,
                            tokens,
                        }));
                    }
                    self.token(start, &mut tokens, &mut states, &mut brackets)?;
                }
            }
        }
    }

    fn token(
        &mut self,
        start: usize,
        tokens: &mut Vec<Token>,
        states: &mut Vec<State>,
        brackets: &mut Vec<(char, usize)>,
    ) -> Result<(), Fail> {
        self.skip(is_space);
        let at = self.at;
        let Some(first) = self.rest().chars().next() else {
            return Err(match brackets.last() {
                Some((bracket, at)) => unclosed(*bracket, *at),
                None => Fail::new(
                    start,
                    "this tag is never closed",
                    "add the missing `}}` or `%}`",
                ),
            });
        };
        let kind = if self.eat("=>") {
            Tok::Arrow
        } else if let Some(op) = self.operator() {
            Tok::Op(op)
        } else if is_name(first) {
            let rest = self.rest();
            let end = rest.find(|c| !is_name(c) && !c.is_ascii_digit());
            let name = rest[..end.unwrap_or(rest.len())].to_string();
            self.at += name.len();
            Tok::Name(name)
        } else if first.is_ascii_digit() {
            self.number()?
        } else if "()[]{}?:.,|".contains(first) {
            self.at += 1;
            match first {
                '(' | '[' | '{' => brackets.push((first, at)),
                ')' | ']' | '}' => {
                    let Some((open, opened)) = brackets.pop() else {
                        let hint = "remove it, or add the bracket which should open it";
                        return Err(Fail::new(at, format!("unexpected `{first}`"), hint));
                    };
                    if !matches!((open, first), ('(', ')') | ('[', ']') | ('{', '}')) {
                        return Err(unclosed(open, opened));
                    }
                }
                _ => {}
            }
            Tok::Punct(first)
        } else if first == '\'' {
            self.at += 1;
            let text = self.string_text(b'\'').ok_or_else(|| unclosed('\'', at))?;
            self.at += 1;
            Tok::Str(unescape(&text, at)?)
        } else if first == '"' {
            self.at += 1;
            if self.eat("\"") {
                Tok::Str(String::new())
            } else {
                brackets.push(('"', at));
                states.push(State::String);
                return Ok(());
            }
        } else {
            let hint = "Twig has no such character outside a string";
            return Err(Fail::new(at, format!("unexpected `{first}`"), hint));
        };
        tokens.push(Token { kind, at });
        Ok(())
    }

    /// The next part of a string in double quotes, which can hold `#{ }`.
    fn string_part(
        &mut self,
        tokens: &mut Vec<Token>,
        states: &mut Vec<State>,
        brackets: &mut Vec<(char, usize)>,
    ) -> Result<(), Fail> {
        let at = self.at;
        if self.eat("#{") {
            brackets.push(('#', at));
            states.push(State::Interpolation);
            let kind = Tok::InterpolationStart;
            tokens.push(Token { kind, at });
        } else if self.eat("\"") {
            brackets.pop();
            states.pop();
        } else {
            let opened = brackets.last().map_or(at, |b| b.1);
            let text = self
                .string_text(b'"')
                .ok_or_else(|| unclosed('"', opened))?;
            let kind = Tok::Str(unescape(&text, opened)?);
            tokens.push(Token { kind, at });
        }
        Ok(())
    }

    /// Reads up to the quote, or to `#{` in double quotes.
    fn string_text(&mut self, quote: u8) -> Option<String> {
        let from = self.at;
        loop {
            match self.byte(0)? {
                b'\\' => self.at += 1 + usize::from(self.byte(1).is_some()),
                b if b == quote => break,
                b'#' if quote == b'"' && self.byte(1) == Some(b'{') => break,
                _ => self.at += 1,
            }
        }
        Some(self.code[from..self.at].into())
    }

    fn operator(&mut self) -> Option<&'static str> {
        let before = self.at.checked_sub(1).map(|i| self.code.as_bytes()[i]);
        let word_allowed = !matches!(before, Some(b'.' | b'|'));
        for op in OPERATORS {
            let is_word = op.as_bytes()[0].is_ascii_lowercase();
            if is_word && !word_allowed {
                continue;
            }
            let from = self.at;
            let mut parts = op.split(' ');
            let mut found = parts.next().is_some_and(|part| self.eat(part));
            for part in parts {
                let space = self.at;
                self.skip(is_space);
                found = found && self.at > space && self.eat(part);
            }
            let ends = !is_word
                || self
                    .byte(0)
                    .is_some_and(|b| is_space(b) || b"()[{".contains(&b));
            if found && ends {
                return Some(op);
            }
            self.at = from;
        }
        None
    }

    fn number(&mut self) -> Result<Tok, Fail> {
        let from = self.at;
        self.skip(|b| b.is_ascii_digit());
        let is_digit = |b: Option<u8>| b.is_some_and(|b| b.is_ascii_digit());
        if self.byte(0) == Some(b'.') && is_digit(self.byte(1)) {
            self.at += 1;
            self.skip(|b| b.is_ascii_digit());
        }
        if matches!(self.byte(0), Some(b'e' | b'E'))
            && matches!(self.byte(1), Some(b'+' | b'-'))
            && is_digit(self.byte(2))
        {
            self.at += 2;
            self.skip(|b| b.is_ascii_digit());
        }
        let text = &self.code[from..self.at];
        if let Ok(whole) = text.parse() {
            return Ok(Tok::Int(whole));
        }
        match text.parse::<f64>() {
            Ok(number) if number.is_finite() => Ok(Tok::Float(number)),
            _ => Err(Fail::new(
                from,
                "this number is too large",
                "use a smaller number",
            )),
        }
    }
}

fn is_name(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_' || c >= '\u{7f}'
}

fn unclosed(bracket: char, at: usize) -> Fail {
    let (open, close) = match bracket {
        '(' => ("(", ")"),
        '[' => ("[", "]"),
        '{' => ("{", "}"),
        '#' => ("#{", "}"),
        '"' => ("\"", "\""),
        _ => ("'", "'"),
    };
    Fail::new(
        at,
        format!("`{open}` is never closed"),
        format!("add the missing `{close}`"),
    )
}

/// PHP's `stripcslashes`.
fn unescape(text: &str, at: usize) -> Result<String, Fail> {
    if !text.contains('\\') {
        return Ok(text.into());
    }
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        i += 1;
        if b != b'\\' {
            out.push(b);
            continue;
        }
        let Some(&b) = bytes.get(i) else { break };
        i += 1;
        let mut digits = |i: &mut usize, most: usize, radix: u32, start: u32| {
            let mut value = start;
            for _ in 0..most {
                let digit = bytes.get(*i).and_then(|b| char::from(*b).to_digit(radix));
                let Some(digit) = digit else { break };
                value = value * radix + digit;
                *i += 1;
            }
            // Larger octal numbers wrap round, as in PHP.
            out.push(value as u8);
        };
        match b {
            b'x' if bytes.get(i).is_some_and(u8::is_ascii_hexdigit) => digits(&mut i, 2, 16, 0),
            b'0'..=b'7' => digits(&mut i, 2, 8, u32::from(b - b'0')),
            _ => out.push(match b {
                b'n' => b'\n',
                b't' => b'\t',
                b'r' => b'\r',
                b'a' => 7,
                b'b' => 8,
                b'v' => 0xb,
                b'f' => 0xc,
                other => other,
            }),
        }
    }
    String::from_utf8(out).map_err(|_| {
        Fail::new(
            at,
            "the escapes in this string do not make UTF-8 text",
            "write the characters themselves",
        )
    })
}
