//! The patterns in an `.htaccess`: those of a shell for names of files, and
//! regular expressions. One with something else in it isn't understood, so that
//! nobody takes a file for public that isn't.
//!
//! A pattern becomes a list of steps, and a text is read once with all steps
//! that are possible at each place. So the time grows with the length of the
//! text times that of the pattern, whatever the pattern is.

use unicode_normalization::UnicodeNormalization;

#[cfg(test)]
thread_local! {
    /// How many regular expressions a test has read.
    pub(crate) static READ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How deep groups can be in each other.
const DEPTH: usize = 20;

/// How many steps a pattern can have.
const STEPS: usize = 4000;

/// How many characters a pattern can have. `{2}` can make it many more steps.
const LENGTH: usize = 2000;

/// What a text has to be like.
#[derive(Debug, Clone)]
pub(super) struct Pattern {
    steps: Vec<Step>,
    /// With `(?i)` at its start, the case never counts.
    any_case: bool,
    /// The plain start of the text, if the pattern has `^` first.
    start: String,
}

#[derive(Debug, Clone)]
enum Step {
    /// Goes on at the next step, one character further.
    One(Class),
    /// Goes on at each of these, in the same place.
    Either(Vec<usize>),
    /// Goes on if the place is right.
    At(Place),
    /// Goes on if the steps fit from here, or if they don't.
    Look(Vec<Step>, bool),
    Done,
}

#[derive(Debug, Clone, Copy)]
enum Place {
    Start,
    End,
    /// Between a letter of a word and something else, or not.
    Edge(bool),
}

/// Characters from one to another, or all but these.
#[derive(Debug, Clone, Default)]
struct Class {
    ranges: Vec<(char, char)>,
    is_not: bool,
}

#[derive(Debug, Clone)]
enum Part {
    One(Class),
    At(Place),
    Group(Vec<Vec<Part>>),
    Look(Vec<Vec<Part>>, bool),
    /// So many of the part, without an end if the last is `None`.
    Repeat(Box<Part>, usize, Option<usize>),
}

impl Class {
    fn of(c: char) -> Class {
        Class {
            ranges: vec![(c, c)],
            is_not: false,
        }
    }

    /// `.`
    fn any() -> Class {
        Class {
            ranges: Vec::new(),
            is_not: true,
        }
    }

    fn has(&self, c: char, any_case: bool) -> bool {
        let is_in = |c: char| self.ranges.iter().any(|(a, z)| (*a..=*z).contains(&c));
        let is_in =
            is_in(c) || any_case && (c.to_lowercase().any(is_in) || c.to_uppercase().any(is_in));
        is_in != self.is_not
    }
}

impl Pattern {
    /// The pattern of `<Files …>`, with `*` and `?`. `None` if it has more.
    pub(super) fn from_shell(text: &str) -> Option<Pattern> {
        if text.is_empty() || text.contains(['[', ']', '\\']) {
            return None;
        }
        let part = |c: char| match c {
            '*' => Part::Repeat(Box::new(Part::One(Class::any())), 0, None),
            '?' => Part::One(Class::any()),
            c => Part::One(Class::of(c)),
        };
        let mut way = vec![Part::At(Place::Start)];
        way.extend(text.nfc().map(part));
        way.push(Part::At(Place::End));
        Pattern::new(&[way])
    }

    /// A regular expression. `None` if it has something odd.
    pub(super) fn from_regex(text: &str) -> Option<Pattern> {
        #[cfg(test)]
        READ.set(READ.get() + 1);
        let mut parser = Parser {
            text: text.nfc().collect(),
            at: 0,
            is_in_look: false,
        };
        let any_case = parser.next_is("(?i)");
        let ways = parser.ways(0)?;
        (parser.at == parser.text.len() && parser.at <= LENGTH).then_some(())?;
        Some(Pattern {
            any_case,
            ..Pattern::new(&ways)?
        })
    }

    fn new(ways: &[Vec<Part>]) -> Option<Pattern> {
        let mut steps = Vec::new();
        add_ways(&mut steps, ways)?;
        steps.push(Step::Done);
        Some(Pattern {
            steps,
            any_case: false,
            start: plain_start(ways),
        })
    }

    pub(super) fn starts_with_slash(&self) -> bool {
        self.start.starts_with('/')
    }

    /// The folders that a pattern for whole addresses names at its start: `a`
    /// and `a/b` for `^/a/b/.*`.
    pub(super) fn folders(&self) -> Vec<String> {
        let start = self.start.strip_prefix('/').unwrap_or("");
        let ends = start.match_indices('/').map(|(at, _)| at);
        ends.map(|at| start[..at].to_owned()).collect()
    }

    /// Whether the pattern fits anywhere in the text.
    pub(super) fn matches(&self, text: &str, any_case: bool) -> bool {
        let text: Vec<char> = text.nfc().collect();
        fits(&self.steps, &text, 0, true, any_case || self.any_case)
    }
}

fn plain_start(ways: &[Vec<Part>]) -> String {
    let mut plain = String::new();
    if let [way] = ways
        && let [Part::At(Place::Start), rest @ ..] = &way[..]
    {
        for part in rest {
            match part {
                Part::One(Class {
                    ranges,
                    is_not: false,
                }) if ranges.len() == 1 && ranges[0].0 == ranges[0].1 => plain.push(ranges[0].0),
                _ => break,
            }
        }
    }
    plain
}

/// Whether the steps fit from the place `start`, or from any after it.
fn fits(steps: &[Step], text: &[char], start: usize, anywhere: bool, any_case: bool) -> bool {
    let mut now = Vec::new();
    let mut next = Vec::new();
    // The last place where each step was possible.
    let mut seen = vec![usize::MAX; steps.len()];
    for at in start..=text.len() {
        if at == start || anywhere {
            now.push(0);
        }
        while let Some(step) = now.pop() {
            if seen[step] == at {
                continue;
            }
            seen[step] = at;
            match &steps[step] {
                Step::Done => return true,
                Step::One(class) => {
                    if text.get(at).is_some_and(|c| class.has(*c, any_case)) {
                        next.push(step + 1);
                    }
                }
                Step::Either(steps) => now.extend(steps),
                Step::At(place) => {
                    if is_at(*place, text, at) {
                        now.push(step + 1);
                    }
                }
                Step::Look(ahead, wanted) => {
                    if fits(ahead, text, at, false, any_case) == *wanted {
                        now.push(step + 1);
                    }
                }
            }
        }
        if next.is_empty() && !anywhere {
            return false;
        }
        std::mem::swap(&mut now, &mut next);
    }
    false
}

fn is_at(place: Place, text: &[char], at: usize) -> bool {
    let is_word = |c: Option<&char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_');
    match place {
        Place::Start => at == 0,
        Place::End => at == text.len(),
        Place::Edge(wanted) => {
            let before = at.checked_sub(1).and_then(|at| text.get(at));
            (is_word(before) != is_word(text.get(at))) == wanted
        }
    }
}

fn add_ways(steps: &mut Vec<Step>, ways: &[Vec<Part>]) -> Option<()> {
    let fork = steps.len();
    steps.push(Step::Either(Vec::new()));
    let mut starts = Vec::new();
    let mut ends = Vec::new();
    for way in ways {
        starts.push(steps.len());
        for part in way {
            add(steps, part)?;
        }
        ends.push(steps.len());
        steps.push(Step::Either(Vec::new()));
    }
    let after = steps.len();
    steps[fork] = Step::Either(starts);
    for end in ends {
        steps[end] = Step::Either(vec![after]);
    }
    Some(())
}

fn add(steps: &mut Vec<Step>, part: &Part) -> Option<()> {
    if steps.len() > STEPS {
        return None;
    }
    match part {
        Part::One(class) => steps.push(Step::One(class.clone())),
        Part::At(place) => steps.push(Step::At(*place)),
        Part::Group(ways) => add_ways(steps, ways)?,
        Part::Look(ways, wanted) => {
            let ahead = Pattern::new(ways)?;
            steps.push(Step::Look(ahead.steps, *wanted));
        }
        Part::Repeat(part, least, most) => {
            let mut last = None;
            for _ in 0..*least {
                last = Some(steps.len());
                add(steps, part)?;
            }
            // Again and again, without another copy of the part.
            if let (Some(last), None) = (last, most) {
                steps.push(Step::Either(vec![last, steps.len() + 1]));
                return Some(());
            }
            // Each of these can be left out.
            let mut forks = Vec::new();
            for _ in 0..most.map_or(1, |most| most - least) {
                forks.push(steps.len());
                steps.push(Step::Either(Vec::new()));
                add(steps, part)?;
            }
            if most.is_none() {
                steps.push(Step::Either(vec![forks[0]]));
            }
            let after = steps.len();
            for fork in forks {
                steps[fork] = Step::Either(vec![fork + 1, after]);
            }
        }
    }
    Some(())
}

struct Parser {
    text: Vec<char>,
    at: usize,
    is_in_look: bool,
}

impl Parser {
    fn next_is(&mut self, wanted: &str) -> bool {
        let is_it = self.text[self.at.min(self.text.len())..]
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
        while let Some(c) = self.text.get(self.at).copied() {
            if matches!(c, '|' | ')') {
                break;
            }
            self.at += 1;
            let part = match c {
                '^' => Part::At(Place::Start),
                '$' => Part::At(Place::End),
                '(' => self.group(depth + 1)?,
                '[' => Part::One(self.class()?),
                '\\' if self.next_is("b") => Part::At(Place::Edge(true)),
                '\\' if self.next_is("B") => Part::At(Place::Edge(false)),
                '\\' => Part::One(self.escaped()?),
                '.' => Part::One(Class::any()),
                '*' | '+' | '?' | '{' => return None,
                c => Part::One(Class::of(c)),
            };
            parts.push(self.repeated(part)?);
        }
        Some(parts)
    }

    fn repeated(&mut self, part: Part) -> Option<Part> {
        let (least, most) = match self.text.get(self.at) {
            Some('*') => (0, None),
            Some('+') => (1, None),
            Some('?') => (0, Some(1)),
            Some('{') => self.times()?,
            _ => return Some(part),
        };
        self.at += 1;
        // `*?` finds the same texts.
        let _ = self.next_is("?");
        let is_odd = matches!(self.text.get(self.at), Some('*' | '+' | '?' | '{'));
        let is_part = matches!(part, Part::One(_) | Part::Group(_));
        // Each place has a look of its own, so none may take long.
        let is_long = self.is_in_look && most != Some(1);
        (!is_odd && is_part && !is_long).then(|| Part::Repeat(Box::new(part), least, most))
    }

    /// Such as `{2}` or `{2,}`. It leaves the `}`.
    fn times(&mut self) -> Option<(usize, Option<usize>)> {
        self.at += 1;
        let mut text = String::new();
        while *self.text.get(self.at)? != '}' {
            text.extend(self.take());
        }
        let number = |text: &str| {
            let is_number = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
            let number: usize = is_number.then(|| text.parse().ok())??;
            (number <= STEPS).then_some(number)
        };
        match text.split_once(',') {
            None => number(&text).map(|times| (times, Some(times))),
            Some((least, "")) => Some((number(least)?, None)),
            Some((least, most)) => {
                let (least, most) = (number(least)?, number(most)?);
                (least <= most).then_some((least, Some(most)))
            }
        }
    }

    fn group(&mut self, depth: usize) -> Option<Part> {
        let look = match () {
            () if self.next_is("?=") => Some(true),
            () if self.next_is("?!") => Some(false),
            () if self.next_is("?:") || self.next_is("?i:") => None,
            () if self.next_is("?") => return None,
            () => None,
        };
        if depth > DEPTH || look.is_some() && self.is_in_look {
            return None;
        }
        self.is_in_look |= look.is_some();
        let ways = self.ways(depth)?;
        self.is_in_look &= look.is_none();
        self.next_is(")").then_some(match look {
            Some(wanted) => Part::Look(ways, wanted),
            None => Part::Group(ways),
        })
    }

    fn escaped(&mut self) -> Option<Class> {
        let c = self.take()?;
        let ranges = match c.to_ascii_lowercase() {
            'd' => vec![('0', '9')],
            'w' => vec![('0', '9'), ('A', 'Z'), ('_', '_'), ('a', 'z')],
            's' => vec![('\t', '\r'), (' ', ' ')],
            c if !c.is_alphanumeric() => vec![(c, c)],
            _ => return None,
        };
        Some(Class {
            ranges,
            is_not: c.is_ascii_uppercase(),
        })
    }

    /// Such as `[a-z0-9_]`, after its `[`.
    fn class(&mut self) -> Option<Class> {
        let mut class = Class {
            is_not: self.next_is("^"),
            ranges: Vec::new(),
        };
        let mut is_first = true;
        loop {
            let first = match self.take()? {
                ']' if !is_first => return Some(class),
                // `[:alpha:]` and the like.
                '[' if matches!(self.text.get(self.at), Some(':' | '.' | '=')) => return None,
                '\\' => {
                    let escaped = self.escaped()?;
                    if escaped.is_not {
                        return None;
                    }
                    match escaped.ranges[..] {
                        [(a, z)] if a == z => a,
                        _ => {
                            class.ranges.extend(escaped.ranges);
                            is_first = false;
                            continue;
                        }
                    }
                }
                c => c,
            };
            is_first = false;
            let is_range = self.text.get(self.at) == Some(&'-')
                && self.text.get(self.at + 1).is_some_and(|c| *c != ']');
            let mut last = first;
            if is_range {
                self.at += 1;
                last = match self.take()? {
                    '\\' => match self.escaped()?.ranges[..] {
                        [(a, z)] if a == z => a,
                        _ => return None,
                    },
                    '[' => return None,
                    c => c,
                };
                if last < first {
                    return None;
                }
            }
            class.ranges.push((first, last));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_fit_as_in_other_programs() {
        for (pattern, yes, no) in [
            (
                "^(config|lib)(/|$)",
                "config|lib/a|config/",
                "configs|a/lib|li",
            ),
            (
                r"(^\.|/\.)(?!well-known(/|$))",
                ".git|a/.x|.well-knowns",
                ".well-known|.well-known/a|a.b",
            ),
            ("^[^/]+$", "a|a.b", "a/b|/"),
            (r"^a{2,3}$", "aa|aaa", "a|aaaa"),
            (r"^(ab){2,}$", "abab|ababab", "ab|aba"),
            (r"^a.c$", "abc|a/c", "ac|abbc"),
            (r"^\w+\s\d*$", "ab |ab 12", "ab|a-b 1"),
            (r"^members\b", "members|members/a|members-a", "members1|a"),
            (
                r"^[\w.-]+\.(?:jpe?g|png)$",
                "a-b.jpg|a.b.jpeg",
                "a b.jpg|a.jpgs",
            ),
            (r"^.*?a+?$", "a|ba", "b"),
            ("^(?=mem)", "members", "amem"),
            ("a||b", "|x", ""),
            ("^[]a]$", "]|a", "b"),
            (r"^[a\-z]$", "a|-|z", "b"),
            ("^(a*)*b$", "b|aaab", "aaa"),
        ] {
            let found = Pattern::from_regex(pattern).expect(pattern);
            for (texts, wanted) in [(yes, true), (no, false)] {
                for text in texts.split('|').filter(|text| wanted || !text.is_empty()) {
                    assert_eq!(found.matches(text, false), wanted, "{pattern}: {text:?}");
                }
            }
        }
        let found = Pattern::from_regex("(?i)^Members").unwrap();
        assert!(found.matches("members/", false));
        let found = Pattern::from_regex("^Members[^A-C]").unwrap();
        assert!(!found.matches("members/", false) && found.matches("members/", true));
        assert!(!found.matches("membersb", true));
    }

    #[test]
    fn odd_patterns_are_not_understood() {
        let deep = format!("{}a{}", "(".repeat(30), ")".repeat(30));
        for pattern in [
            "(a",
            "a)",
            "[a",
            "*a",
            "a**",
            "a++",
            r"(a)\1",
            "(?<n>a)",
            "(?>a)",
            "(?<=a)b",
            r"\pL",
            "[[:alpha:]]",
            "a{3,2}",
            "a{x}",
            "a{5000}",
            "(a{100}){100}",
            "(?!.*a)",
            "(?!(?!a))",
            "^*",
            "[z-a]",
            &deep,
            "\\",
        ] {
            assert!(Pattern::from_regex(pattern).is_none(), "{pattern}");
        }
    }

    /// Other programs need twice the time for each more of these.
    #[test]
    fn no_pattern_takes_long() {
        let start = std::time::Instant::now();
        let nested = format!("{}a+{}$", "(?:".repeat(18), ")+".repeat(18));
        let text = "a".repeat(200) + "!";
        for pattern in [
            &*nested,
            "^(a|aa|a*)*$",
            "^(a?){200}a{200}$",
            "(a*)*(a*)*(a*)*b",
            "(?:a(?!b))+$",
        ] {
            let pattern = Pattern::from_regex(pattern).expect(pattern);
            for _ in 0..10 {
                assert!(!pattern.matches(&text, true));
            }
        }
        assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
    }
}
