//! Lines, and how blocks are made of them.

use std::borrow::Cow;

use super::blocks::{Block, Started};
use super::{Element, Parser, Refused};

/// A line as it is given to `linesElements`, and its number in the whole text.
#[derive(Debug)]
pub(super) struct SourceLine<'t> {
    pub number: usize,
    pub text: Cow<'t, str>,
}

impl SourceLine<'_> {
    pub fn into_owned(self) -> SourceLine<'static> {
        SourceLine {
            number: self.number,
            text: Cow::Owned(self.text.into_owned()),
        }
    }
}

/// Parsedown's `$Line`: one with spaces for its tabs, which is not blank.
pub(super) struct Line<'t> {
    pub number: usize,
    pub body: Cow<'t, str>,
    /// The number of spaces it starts with.
    pub indent: usize,
}

impl<'t> Line<'t> {
    /// `None` if it is blank.
    fn new(line: SourceLine<'t>) -> Option<Self> {
        if line.text.trim_end_matches(is_trimmed).is_empty() {
            return None;
        }
        let body = without_tabs(line.text);
        Some(Line {
            number: line.number,
            indent: body.len() - body.trim_start_matches(' ').len(),
            body,
        })
    }

    /// The line without its indent. It has at least one byte.
    pub fn text(&self) -> &str {
        &self.body[self.indent..]
    }

    /// The first byte of `text`.
    pub fn marker(&self) -> u8 {
        self.body.as_bytes()[self.indent]
    }

    /// The part of the body from the byte `at`, or nothing if it is shorter.
    pub fn from(&self, at: usize) -> SourceLine<'t> {
        let at = at.min(self.body.len());
        SourceLine {
            number: self.number,
            text: match &self.body {
                Cow::Borrowed(body) => Cow::Borrowed(&body[at..]),
                Cow::Owned(body) => Cow::Owned(body[at..].to_owned()),
            },
        }
    }
}

/// What PHP's `trim` and `chop` remove if they aren't told.
pub(super) fn is_trimmed(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\0' | '\u{b}')
}

/// Each tab becomes the spaces up to the next multiple of four characters.
fn without_tabs(text: Cow<'_, str>) -> Cow<'_, str> {
    if !text.contains('\t') {
        return text;
    }
    let mut line = String::with_capacity(text.len() + 16);
    let mut column = 0;
    for c in text.chars() {
        if c == '\t' {
            let shortage = 4 - column % 4;
            line.extend(std::iter::repeat_n(' ', shortage));
            column += shortage;
        } else {
            line.push(c);
            column += 1;
        }
    }
    Cow::Owned(line)
}

impl Parser {
    pub(super) fn lines_elements<'t>(
        &mut self,
        lines: impl IntoIterator<Item = SourceLine<'t>>,
    ) -> Result<Vec<Element<'t>>, Refused> {
        let mut elements = Vec::new();
        let mut current: Option<Block<'t>> = None;
        for line in lines {
            let Some(line) = Line::new(line) else {
                if let Some(block) = &mut current {
                    block.interrupted += 1;
                }
                continue;
            };
            if let Some(block) = &mut current
                && block.is_continuable()
            {
                if self.continue_block(&line, block) {
                    continue;
                }
                self.complete_block(block)?;
            }
            match self.start_block(&line, &mut current) {
                Some(Started::New(block)) => {
                    elements.extend(current.replace(block).map(Block::into_element));
                }
                Some(Started::Instead(block)) => current = Some(block),
                None => {
                    if !current
                        .as_mut()
                        .is_some_and(|block| block.continue_paragraph(&line))
                    {
                        let block = Block::paragraph(&line);
                        elements.extend(current.replace(block).map(Block::into_element));
                    }
                }
            }
        }
        if let Some(mut block) = current {
            if block.is_continuable() {
                self.complete_block(&mut block)?;
            }
            elements.push(block.into_element());
        }
        Ok(elements)
    }
}
