//! The patterns for names of files in an `.htaccess`: those of a shell, and the
//! simple ones among regular expressions. Any other isn't understood, so that
//! nobody takes a file for public that isn't.

use std::collections::BTreeSet;

/// How deep groups can be in each other.
const DEPTH: usize = 20;

/// What a name has to be like, in any case.
#[derive(Debug, Clone)]
pub(super) struct Pattern {
    /// One of these is enough.
    ways: Vec<Vec<Part>>,
    /// Whether it can start anywhere in the name, and end anywhere.
    is_part: bool,
}

#[derive(Debug, Clone)]
enum Part {
    /// One of these characters, in lower case.
    One(Vec<char>),
    Any,
    Start,
    End,
    Group(Vec<Vec<Part>>),
    /// At least so many of the part, and only one if the last is `false`.
    Repeat(Box<Part>, usize, bool),
}

impl Pattern {
    /// The pattern of `<Files …>`, with `*` and `?`. `None` if it has more.
    pub(super) fn from_shell(text: &str) -> Option<Pattern> {
        if text.is_empty() || text.contains(['[', ']', '\\']) {
            return None;
        }
        let part = |c: char| match c {
            '*' => Part::Repeat(Box::new(Part::Any), 0, true),
            '?' => Part::Any,
            c => Part::One(c.to_lowercase().collect()),
        };
        Some(Pattern {
            ways: vec![text.chars().map(part).collect()],
            is_part: false,
        })
    }

    /// The pattern of `<FilesMatch …>`. `None` if it isn't a simple one.
    pub(super) fn from_regex(text: &str) -> Option<Pattern> {
        let mut parser = Parser {
            text: text.strip_prefix("(?i)").unwrap_or(text).chars().collect(),
            at: 0,
        };
        let ways = parser.ways(0)?;
        // An empty way would be about every file.
        let is_whole = parser.at == parser.text.len() && !ways.iter().any(Vec::is_empty);
        is_whole.then_some(Pattern {
            ways,
            is_part: true,
        })
    }

    pub(super) fn matches(&self, name: &str) -> bool {
        let name: Vec<char> = name.to_lowercase().chars().collect();
        let starts = match self.is_part {
            true => (0..=name.len()).collect(),
            false => BTreeSet::from([0]),
        };
        let ends = ends_of_ways(&self.ways, &name, &starts);
        match self.is_part {
            true => !ends.is_empty(),
            false => ends.contains(&name.len()),
        }
    }
}

/// Where a match can end that starts at one of `starts`. With sets of places,
/// no pattern takes long.
fn ends_of_ways(ways: &[Vec<Part>], name: &[char], starts: &BTreeSet<usize>) -> BTreeSet<usize> {
    let ends = ways.iter().flat_map(|way| {
        way.iter()
            .fold(starts.clone(), |starts, part| ends(part, name, &starts))
    });
    ends.collect()
}

fn ends(part: &Part, name: &[char], starts: &BTreeSet<usize>) -> BTreeSet<usize> {
    let after = |is_it: &dyn Fn(char) -> bool| {
        let found = starts
            .iter()
            .filter(|at| name.get(**at).is_some_and(|c| is_it(*c)));
        found.map(|at| at + 1).collect()
    };
    match part {
        Part::One(chars) => after(&|c| chars.contains(&c)),
        Part::Any => after(&|_| true),
        Part::Start => starts.iter().filter(|at| **at == 0).copied().collect(),
        Part::End => starts
            .iter()
            .filter(|at| **at == name.len())
            .copied()
            .collect(),
        Part::Group(ways) => ends_of_ways(ways, name, starts),
        Part::Repeat(part, least, has_more) => {
            let mut all = match least {
                0 => starts.clone(),
                _ => ends(part, name, starts),
            };
            let mut new = all.clone();
            while !new.is_empty() {
                let next = ends(part, name, &new);
                new = next.difference(&all).copied().collect();
                all.extend(&new);
                if !has_more {
                    break;
                }
            }
            all
        }
    }
}

struct Parser {
    text: Vec<char>,
    at: usize,
}

impl Parser {
    fn next_is(&mut self, wanted: &str) -> bool {
        let is_it = self.text[self.at..]
            .iter()
            .copied()
            .take(wanted.len())
            .eq(wanted.chars());
        if is_it {
            self.at += wanted.len();
        }
        is_it
    }

    fn take(&mut self) -> Option<char> {
        let c = self.text.get(self.at).copied();
        self.at += 1;
        c
    }

    /// Up to the end or to a `)`, which it leaves.
    fn ways(&mut self, depth: usize) -> Option<Vec<Vec<Part>>> {
        let mut ways = Vec::new();
        loop {
            ways.push(self.way(depth)?);
            if !self.next_is("|") {
                return Some(ways);
            }
        }
    }

    fn way(&mut self, depth: usize) -> Option<Vec<Part>> {
        let mut parts = Vec::new();
        if depth == 0 {
            // What comes first may be anything, if something follows.
            let start = self.at;
            let _ = self.next_is("^");
            let is_open = self.next_is(".*") || self.next_is(".+");
            let is_last = matches!(self.text.get(self.at), None | Some('|' | '$'));
            if is_open && is_last {
                return None;
            }
            if !is_open {
                self.at = start;
            }
        }
        while let Some(c) = self.text.get(self.at).copied() {
            if matches!(c, '|' | ')') {
                break;
            }
            if !parts.is_empty() && (self.next_is(".*") || self.next_is(".+")) {
                // Only between two parts, so that the pattern still says
                // something about both ends.
                if matches!(
                    self.text.get(self.at),
                    None | Some('|' | ')' | '$' | '?' | '+')
                ) {
                    return None;
                }
                let least = usize::from(self.text[self.at - 1] == '+');
                parts.push(Part::Repeat(Box::new(Part::Any), least, true));
                continue;
            }
            self.at += 1;
            let part = match c {
                '^' => Part::Start,
                '$' => Part::End,
                '(' => self.group(depth + 1)?,
                '[' => Part::One(self.class()?),
                '\\' => Part::One(self.escaped()?),
                '.' | '*' | '+' | '?' | '{' | '}' | ']' => return None,
                c => Part::One(c.to_lowercase().collect()),
            };
            parts.push(self.repeated(part)?);
        }
        Some(parts)
    }

    fn repeated(&mut self, part: Part) -> Option<Part> {
        let (least, has_more) = match self.text.get(self.at) {
            Some('*') => (0, true),
            Some('+') => (1, true),
            Some('?') => (0, false),
            Some('{') => return None,
            _ => return Some(part),
        };
        self.at += 1;
        // `*?` and `*+` are other kinds of the same.
        let is_odd = matches!(self.text.get(self.at), Some('*' | '+' | '?' | '{'));
        (!is_odd).then(|| Part::Repeat(Box::new(part), least, has_more))
    }

    fn group(&mut self, depth: usize) -> Option<Part> {
        if self.next_is("?") && !self.next_is(":") && !self.next_is("i:") {
            return None;
        }
        if depth > DEPTH {
            return None;
        }
        let ways = self.ways(depth)?;
        self.next_is(")").then_some(Part::Group(ways))
    }

    fn escaped(&mut self) -> Option<Vec<char>> {
        match self.take()? {
            'd' => Some(('0'..='9').collect()),
            c if c.is_ascii_punctuation() => Some(vec![c]),
            _ => None,
        }
    }

    /// Such as `[a-z0-9_]`, after its `[`.
    fn class(&mut self) -> Option<Vec<char>> {
        let mut chars = Vec::new();
        loop {
            match self.take()? {
                ']' if !chars.is_empty() => return Some(chars),
                '^' | '[' | ']' if chars.is_empty() => return None,
                '[' => return None,
                '\\' => chars.extend(self.escaped()?),
                first => {
                    let is_range = self.text.get(self.at) == Some(&'-')
                        && self.text.get(self.at + 1).is_some_and(|c| *c != ']');
                    let mut last = first;
                    if is_range {
                        self.at += 1;
                        last = self.take().filter(char::is_ascii_alphanumeric)?;
                        if !first.is_ascii_alphanumeric() || last < first {
                            return None;
                        }
                    }
                    chars.extend((first..=last).flat_map(char::to_lowercase));
                }
            }
        }
    }
}
