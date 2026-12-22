//! What PHP's `strtotime` looks for in a text, as patterns. They are those of
//! `parse_date.re` in timelib 2018, the library in PHP 7.4, and are written as
//! there: `'a'` is a text in any case and `"a"` one as it stands. timelib is
//! under the MIT licence in `licences/timelib.txt`.

use std::collections::HashMap;
use std::sync::LazyLock;

/// Parts of the patterns below. Each can use those before it.
const PARTS: &[(&str, &str)] = &[
    ("space", r#"[ \t]+"#),
    ("frac", r#""."[0-9]+"#),
    ("hour24", r#"[01]?[0-9] | "2"[0-4]"#),
    ("hour24lz", r#"[01][0-9] | "2"[0-4]"#),
    ("hour12", r#""0"?[1-9] | "1"[0-2]"#),
    ("minute", r#"[0-5]?[0-9]"#),
    ("minutelz", r#"[0-5][0-9]"#),
    ("second", r#"minute | "60""#),
    ("secondlz", r#"minutelz | "60""#),
    ("meridian", r#"[AaPp] "."? [Mm] "."? [\0\t ]"#),
    (
        "tz",
        r#""("? [A-Za-z]{1,6} ")"? | [A-Z][a-z]+([_/][A-Za-z]+)+"#,
    ),
    ("tzcorrection", r#""GMT"? [+-] hour24 ":"? minute?"#),
    ("month", r#""0"?[0-9] | "1"[0-2]"#),
    (
        "day",
        r#"([0-2]?[0-9] | "3"[01]) ("st" | "nd" | "rd" | "th")?"#,
    ),
    ("year", r#"[0-9]{1,4}"#),
    ("year2", r#"[0-9]{2}"#),
    ("year4", r#"[0-9]{4}"#),
    ("year4withsign", r#"[+-]? [0-9]{4}"#),
    (
        "dayofyear",
        r#""00"[1-9] | "0"[1-9][0-9] | [12][0-9][0-9] | "3"[0-5][0-9] | "36"[0-6]"#,
    ),
    ("weekofyear", r#""0"[1-9] | [1-4][0-9] | "5"[0-3]"#),
    ("monthlz", r#""0"[0-9] | "1"[0-2]"#),
    ("daylz", r#""0"[0-9] | [12][0-9] | "3"[01]"#),
    (
        "dayname",
        r#"'sunday' | 'monday' | 'tuesday' | 'wednesday' | 'thursday' | 'friday' | 'saturday'
         | 'sun' | 'mon' | 'tue' | 'wed' | 'thu' | 'fri' | 'sat'"#,
    ),
    ("daytext", r#"dayname | 'weekday' | 'weekdays'"#),
    (
        "monthfull",
        r#"'january' | 'february' | 'march' | 'april' | 'may' | 'june' | 'july' | 'august'
         | 'september' | 'october' | 'november' | 'december'"#,
    ),
    (
        "monthabbr",
        r#"'jan' | 'feb' | 'mar' | 'apr' | 'may' | 'jun' | 'jul' | 'aug' | 'sep' | 'sept' | 'oct'
         | 'nov' | 'dec'"#,
    ),
    (
        "monthroman",
        r#""I" | "II" | "III" | "IV" | "V" | "VI" | "VII" | "VIII" | "IX" | "X" | "XI" | "XII""#,
    ),
    ("monthtext", r#"monthfull | monthabbr | monthroman"#),
    ("timetiny12", r#"hour12 space? meridian"#),
    ("timeshort12", r#"hour12 [:.] minutelz space? meridian"#),
    (
        "timelong12",
        r#"hour12 [:.] minute [:.] secondlz space? meridian"#,
    ),
    ("timeshort24", r#"'t'? hour24 [:.] minute"#),
    ("timelong24", r#"'t'? hour24 [:.] minute [:.] second"#),
    ("iso8601long", r#"'t'? hour24 [:.] minute [:.] second frac"#),
    (
        "iso8601normtz",
        r#"'t'? hour24 [:.] minute [:.] secondlz space? (tzcorrection | tz)"#,
    ),
    (
        "datenoyear",
        r#"monthtext [ .\t-]* day ([,.stndrh\t ]+ | [\0])"#,
    ),
    (
        "reltextnumber",
        r#"'first' | 'second' | 'third' | 'fourth' | 'fifth' | 'sixth' | 'seventh' | 'eighth'
         | 'eight' | 'ninth' | 'tenth' | 'eleventh' | 'twelfth'"#,
    ),
    ("reltexttext", r#"'next' | 'last' | 'previous' | 'this'"#),
    (
        "reltextunit",
        r#"'ms' | ('msec' | 'millisecond' | 'microsecond' | 'usec' | 'sec' | 'second' | 'min'
         | 'minute' | 'hour' | 'day' | 'fortnight' | 'forthnight' | 'month' | 'year') 's'?
         | 'weeks' | daytext"#,
    ),
];

/// What a piece of the text is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Rule {
    Yesterday,
    Now,
    Noon,
    Today,
    Tomorrow,
    Timestamp,
    FirstOrLastDay,
    AroundHour,
    WeekdayOf,
    Time12,
    TimeSql,
    Time24,
    TimeOrYear,
    TimeDigits,
    American,
    YearMonthDay,
    ShortYearMonthDay,
    YearMonth,
    DayMonthYear,
    DayMonthNumber,
    MonthYear,
    MonthDay,
    DayMonth,
    DateDigits,
    DateAndTime,
    DayOfYear,
    WeekAndDay,
    Week,
    Log,
    Year,
    Ago,
    Weekday,
    RelativeWeek,
    RelativeText,
    Month,
    Zone,
    MonthDayTime12,
    MonthDayTime24,
    Relative,
}

/// The longest match counts, and of those the first.
const RULES: &[(Rule, &str)] = &[
    (Rule::Yesterday, r#"'yesterday'"#),
    (Rule::Now, r#"'now'"#),
    (Rule::Noon, r#"'noon'"#),
    (Rule::Today, r#"'midnight' | 'today'"#),
    (Rule::Tomorrow, r#"'tomorrow'"#),
    (Rule::Timestamp, r#""@" "-"? [0-9]+ ("." [0-9]{6})?"#),
    (Rule::FirstOrLastDay, r#"'first day of' | 'last day of'"#),
    (
        Rule::AroundHour,
        r#"('back of ' | 'front of ') hour24 (space? meridian)?"#,
    ),
    (
        Rule::WeekdayOf,
        r#"(reltextnumber | reltexttext) space dayname space 'of'"#,
    ),
    (Rule::Time12, r#"timetiny12 | timeshort12 | timelong12"#),
    (
        Rule::TimeSql,
        r#"hour12 ":" minutelz ":" secondlz [:.] [0-9]+ meridian"#,
    ),
    (Rule::Time24, r#"timeshort24 | timelong24 | iso8601long"#),
    (Rule::TimeOrYear, r#"'t'? hour24lz minutelz"#),
    (Rule::TimeDigits, r#"'t'? hour24lz minutelz secondlz"#),
    (Rule::American, r#"month "/" day ("/" year)?"#),
    (
        Rule::YearMonthDay,
        r#"year4withsign "-" monthlz "-" daylz | year4 "/" monthlz "/" daylz "/"?
         | year4 "/" month "/" day"#,
    ),
    (Rule::ShortYearMonthDay, r#"year2 "-" monthlz "-" daylz"#),
    (Rule::YearMonth, r#"year4 "-" month"#),
    (Rule::ShortYearMonthDay, r#"year "-" month "-" day"#),
    (
        Rule::DayMonthYear,
        r#"day [ \t.-]* monthtext [ \t.-]* year"#,
    ),
    (
        Rule::DayMonthNumber,
        r#"day [.\t-] month [.-] year4 | day [.\t] month "." year2"#,
    ),
    (
        Rule::MonthYear,
        r#"monthtext [ .\t-]* year4 | year4 [ .\t-]* monthtext"#,
    ),
    (
        Rule::MonthDay,
        r#"monthtext [ .\t-]* day [,.stndrh\t ]+ year | datenoyear"#,
    ),
    (Rule::DayMonth, r#"day [ .\t-]* monthtext"#),
    (Rule::DateDigits, r#"year4 monthlz daylz"#),
    (
        Rule::DateAndTime,
        r#"year4 "-" monthlz "-" daylz "T" hour24lz ":" minutelz ":" secondlz frac tzcorrection?
         | year4 monthlz daylz "T" hour24 ":" minutelz ":" secondlz
         | year4 monthlz daylz 't' hour24 minutelz secondlz
         | year4 "-" month "-" day "T" hour24 ":" minute ":" second
         | year4 ":" monthlz ":" daylz " " hour24lz ":" minutelz ":" secondlz"#,
    ),
    (Rule::DayOfYear, r#"year4 "."? dayofyear"#),
    (Rule::WeekAndDay, r#"year4 "-"? "W" weekofyear "-"? [0-7]"#),
    (Rule::Week, r#"year4 "-"? "W" weekofyear"#),
    (Rule::MonthDay, r#"monthabbr "-" daylz "-" year"#),
    (Rule::ShortYearMonthDay, r#"year "-" monthabbr "-" daylz"#),
    (
        Rule::Log,
        r#"day "/" monthabbr "/" year4 ":" hour24lz ":" minutelz ":" secondlz space tzcorrection"#,
    ),
    (Rule::Year, r#"year4"#),
    (Rule::Ago, r#"'ago'"#),
    (Rule::Weekday, r#"daytext"#),
    (Rule::RelativeWeek, r#"reltexttext space 'week'"#),
    (
        Rule::RelativeText,
        r#"(reltextnumber | reltexttext) space reltextunit"#,
    ),
    (Rule::Month, r#"monthfull | monthabbr"#),
    (Rule::Zone, r#"tzcorrection | tz"#),
    (
        Rule::MonthDayTime12,
        r#"datenoyear (timeshort12 | timelong12)"#,
    ),
    (
        Rule::MonthDayTime24,
        r#"datenoyear (timeshort24 | timelong24 | iso8601normtz)"#,
    ),
    (
        Rule::Relative,
        r#"[+-]* [ \t]* [0-9]{1,13} space? (reltextunit | 'week')"#,
    ),
];

#[derive(Debug, Clone)]
enum Node {
    /// One of these bytes, all of ASCII.
    Any(u128),
    Text {
        text: String,
        any_case: bool,
    },
    Each(Vec<Node>),
    Either(Vec<Node>),
    Repeat(Box<Node>, usize, usize),
}

static PATTERNS: LazyLock<Vec<(Rule, u128, Node)>> = LazyLock::new(|| {
    let mut parts = HashMap::new();
    for (name, pattern) in PARTS {
        let node = Reader::read(pattern, &parts);
        parts.insert(*name, node);
    }
    let rules = RULES.iter().map(|(rule, pattern)| {
        let node = Reader::read(pattern, &parts);
        (*rule, node.starts().0, node)
    });
    rules.collect()
});

/// What `text` starts with, and how long it is. After its end `text` goes on
/// with NUL, which can be a part of the match.
pub(super) fn longest(text: &[u8]) -> Option<(Rule, usize)> {
    let start = bit(text.first().copied().unwrap_or(0));
    let mut best = None;
    for (rule, starts, node) in PATTERNS.iter() {
        if starts & start == 0 {
            continue;
        }
        let length = node.ends(text, &[0]).last().copied().unwrap_or(0);
        if length > best.map_or(0, |(_, length)| length) {
            best = Some((*rule, length));
        }
    }
    best
}

fn bit(byte: u8) -> u128 {
    1_u128.checked_shl(byte.into()).unwrap_or(0)
}

impl Node {
    /// Where a match can end which starts at one of `from`, in order.
    fn ends(&self, text: &[u8], from: &[usize]) -> Vec<usize> {
        let at = |place: usize| text.get(place).copied().unwrap_or(0);
        match self {
            Node::Any(bytes) => {
                let fits = from.iter().filter(|&&start| bytes & bit(at(start)) != 0);
                fits.map(|start| start + 1).collect()
            }
            Node::Text {
                text: wanted,
                any_case,
            } => {
                let fits = |start: &&usize| {
                    let found = text.get(**start..**start + wanted.len());
                    found.is_some_and(|found| {
                        found == wanted.as_bytes()
                            || *any_case && found.eq_ignore_ascii_case(wanted.as_bytes())
                    })
                };
                let fits = from.iter().filter(fits);
                fits.map(|start| start + wanted.len()).collect()
            }
            Node::Each(nodes) => {
                let mut ends = from.to_vec();
                for node in nodes {
                    if ends.is_empty() {
                        break;
                    }
                    ends = node.ends(text, &ends);
                }
                ends
            }
            Node::Either(nodes) => {
                let ends = nodes.iter().flat_map(|node| node.ends(text, from));
                in_order(ends.collect())
            }
            Node::Repeat(node, least, most) => {
                let mut ends = if *least == 0 {
                    from.to_vec()
                } else {
                    Vec::new()
                };
                let mut last = from.to_vec();
                for count in 1..=*most {
                    last = node.ends(text, &last);
                    if last.is_empty() {
                        break;
                    }
                    if count >= *least {
                        ends.extend(&last);
                    }
                }
                in_order(ends)
            }
        }
    }

    /// The bytes that a match can start with, and whether it can be empty.
    fn starts(&self) -> (u128, bool) {
        match self {
            Node::Any(bytes) => (*bytes, false),
            Node::Text { text, any_case } => {
                let first = text.bytes().next().unwrap_or(0);
                let other = if *any_case {
                    first.to_ascii_uppercase()
                } else {
                    first
                };
                (bit(first) | bit(other), false)
            }
            Node::Each(nodes) => {
                let mut all = 0;
                for node in nodes {
                    let (starts, can_be_empty) = node.starts();
                    all |= starts;
                    if !can_be_empty {
                        return (all, false);
                    }
                }
                (all, true)
            }
            Node::Either(nodes) => nodes.iter().fold((0, false), |(all, empty), node| {
                let (starts, can_be_empty) = node.starts();
                (all | starts, empty || can_be_empty)
            }),
            Node::Repeat(node, least, _) => {
                let (starts, can_be_empty) = node.starts();
                (starts, can_be_empty || *least == 0)
            }
        }
    }
}

fn in_order(mut places: Vec<usize>) -> Vec<usize> {
    places.sort_unstable();
    places.dedup();
    places
}

/// Reads the patterns above. They are fixed, so a mistake in one is a panic,
/// which every test of a date would find.
struct Reader<'a> {
    rest: &'a str,
    parts: &'a HashMap<&'static str, Node>,
}

impl<'a> Reader<'a> {
    fn read(pattern: &str, parts: &HashMap<&'static str, Node>) -> Node {
        let mut reader = Reader {
            rest: pattern,
            parts,
        };
        let node = reader.either();
        assert!(reader.rest.is_empty(), "left over: {}", reader.rest);
        node
    }

    fn eat(&mut self, c: char) -> bool {
        self.rest = self.rest.trim_start();
        let rest = self.rest.strip_prefix(c);
        self.rest = rest.unwrap_or(self.rest);
        rest.is_some()
    }

    /// Everything before `end`, which is taken too.
    fn until(&mut self, end: char) -> &'a str {
        let (text, rest) = self.rest.split_once(end).unwrap_or((self.rest, ""));
        self.rest = rest;
        text
    }

    fn either(&mut self) -> Node {
        let mut nodes = vec![self.each()];
        while self.eat('|') {
            nodes.push(self.each());
        }
        if nodes.len() == 1 {
            nodes.remove(0)
        } else {
            Node::Either(nodes)
        }
    }

    fn each(&mut self) -> Node {
        let mut nodes = Vec::new();
        loop {
            self.rest = self.rest.trim_start();
            if self.rest.is_empty() || self.rest.starts_with(['|', ')']) {
                return Node::Each(nodes);
            }
            let node = self.one();
            nodes.push(self.repeated(node));
        }
    }

    fn one(&mut self) -> Node {
        if self.eat('(') {
            let node = self.either();
            assert!(self.eat(')'), "no `)` before {}", self.rest);
            return node;
        }
        if self.eat('[') {
            return Node::Any(class(self.until(']')));
        }
        for quote in ['\'', '"'] {
            if self.eat(quote) {
                return Node::Text {
                    text: self.until(quote).to_owned(),
                    any_case: quote == '\'',
                };
            }
        }
        let is_name = |c: char| c.is_ascii_alphanumeric();
        let end = self.rest.find(|c| !is_name(c)).unwrap_or(self.rest.len());
        let (name, rest) = self.rest.split_at(end);
        self.rest = rest;
        self.parts[name].clone()
    }

    fn repeated(&mut self, node: Node) -> Node {
        let (least, most) = match self.rest.chars().next() {
            Some('?') => (0, 1),
            Some('*') => (0, usize::MAX),
            Some('+') => (1, usize::MAX),
            Some('{') => {
                self.rest = &self.rest[1..];
                let numbers = self.until('}');
                let (least, most) = numbers.split_once(',').unwrap_or((numbers, numbers));
                let number = |text: &str| text.parse().unwrap_or(1);
                return Node::Repeat(Box::new(node), number(least), number(most));
            }
            _ => return node,
        };
        self.rest = &self.rest[1..];
        Node::Repeat(Box::new(node), least, most)
    }
}

/// The bytes in `[…]`.
fn class(text: &str) -> u128 {
    let text = text.replace("\\t", "\t").replace("\\0", "\0");
    let bytes = text.as_bytes();
    let mut all = 0;
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at..] {
            [first, b'-', last, ..] => {
                all |= (first..=last).fold(0, |all, byte| all | bit(byte));
                at += 3;
            }
            _ => {
                all |= bit(bytes[at]);
                at += 1;
            }
        }
    }
    all
}
