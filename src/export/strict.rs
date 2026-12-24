//! What the rules of `crate::security` stop in a site, and where it stands: in a template,
//! a style sheet, a page or an HTML file of the owner's.
//!
//! What a script does once it runs can't be seen from here.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use super::html::{RAW, attributes, markup_end, name_at, raw_end, unescaped};
use crate::security::{Security, host_of};

/// How much of a script or style is shown, in characters.
const SHOWN: usize = 40;

/// The style sheets of Google Fonts, and where these have their fonts from.
const GOOGLE_FONTS: (&str, &str) = ("fonts.googleapis.com", "fonts.gstatic.com");

/// Something that browsers refuse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blocked {
    /// The file to change, from the site's folder. `None` if it isn't clear which one it is,
    /// as a template puts it together.
    pub file: Option<String>,
    /// Counted from 1.
    pub line: Option<usize>,
    /// `scripts`, `styles`, `fonts` or `frames`, and at the first level `objects` or `base`.
    pub kind: &'static str,
    /// What it is, such as `the script from cdn.example.com`.
    pub what: String,
    /// What to do about it.
    pub hint: String,
    /// What to add to the setting to allow it: a kind, and the name of a website. Empty if
    /// it can't be allowed.
    pub allow: Vec<(&'static str, String)>,
    /// The addresses of the pages with it, such as `/about`. Empty for a file that is no page.
    pub pages: Vec<String>,
}

impl Blocked {
    /// In one line, without the file.
    pub(super) fn line(&self) -> String {
        let line = self
            .line
            .map_or(String::new(), |line| format!("line {line}: "));
        let why = match self.kind {
            "objects" | "base" => "browsers refuse",
            _ => "the strict setting stops",
        };
        let on = match &self.pages[..] {
            [] => String::new(),
            [one] => format!(" (on {one})"),
            [one, other] => format!(" (on {one} and {other})"),
            all => {
                // The front page is often unlike the others, and so is the 404 page.
                let is_usual = |name: &&String| name.len() > 1 && name.starts_with('/');
                let some = all.iter().find(is_usual).unwrap_or(&all[0]);
                format!(" (on {} pages, such as {some})", all.len())
            }
        };
        format!("{line}{why} {}: {}{on}", self.what, self.hint)
    }
}

/// How it is written.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Way {
    /// It comes from this website.
    From(String),
    /// It stands in the page itself. This is its start.
    Inline(String),
    /// What happens on a click, such as `onclick`.
    Handler(String),
    /// A link with `javascript:`.
    Link,
    /// It is written into an address, with `data:`.
    Data,
    /// Something of the site itself that isn't allowed either.
    Own,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Found {
    kind: &'static str,
    way: Way,
}

impl Found {
    /// Whether this one, from a template, is what a page has as `made`.
    fn becomes(&self, made: &Found) -> bool {
        self.kind == made.kind
            && match (&self.way, &made.way) {
                (Way::Inline(start), Way::Inline(whole)) => {
                    let start = start.split("{{").next().unwrap_or("");
                    let start = start.split("{%").next().unwrap_or("");
                    let start = start.split("{#").next().unwrap_or("").trim_end();
                    start == whole || !start.is_empty() && whole.starts_with(start)
                }
                (own, made) => own == made,
            }
    }

    fn what(&self) -> String {
        let one = match self.kind {
            "scripts" => "script",
            "styles" => "style sheet",
            "fonts" => "font",
            "frames" => "frame",
            "objects" => "<object> or <embed>",
            _ => "<base>",
        };
        match &self.way {
            Way::From(host) => format!("the {one} from {host}"),
            Way::Inline(start) => {
                let one = if self.kind == "styles" { "style" } else { one };
                match start.is_empty() {
                    true => format!("a {one} that stands in the page itself"),
                    false => format!("the {one} in the page itself that starts with \"{start}\""),
                }
            }
            Way::Handler(name) => format!("the script in an attribute {name}"),
            Way::Link => "a link that starts with `javascript:`".to_owned(),
            Way::Data => format!("the {one} that is written into an address with data:"),
            Way::Own => format!("the {one}"),
        }
    }

    fn allow(&self) -> Vec<(&'static str, String)> {
        match &self.way {
            Way::From(host) if !["objects", "base"].contains(&self.kind) => {
                let mut allow = vec![(self.kind, host.clone())];
                if self.kind == "styles" {
                    // Its fonts and icons are most likely beside it.
                    let fonts = match host == GOOGLE_FONTS.0 {
                        true => GOOGLE_FONTS.1,
                        false => host,
                    };
                    allow.push(("fonts", fonts.to_owned()));
                }
                allow
            }
            _ => Vec::new(),
        }
    }

    fn hint(&self) -> String {
        match (self.kind, &self.way) {
            ("objects", _) => {
                "`alola serve` allows none. Show the file in an <iframe>, or link to it".to_owned()
            }
            ("base", _) => {
                "with `alola serve`, links on the page start at the site itself. Take the <base> \
                 out, or set base_url to that address"
                    .to_owned()
            }
            (_, Way::From(_)) => {
                let names = self.allow();
                let names: Vec<String> = names
                    .iter()
                    .map(|(kind, host)| format!("`{kind}: {host}`"))
                    .collect();
                let other = match self.kind {
                    "frames" => "link to it instead",
                    _ => "take the file into the site",
                };
                format!("allow it with {}, or {other}", names.join(" and "))
            }
            ("styles", _) => "put it into a style sheet".to_owned(),
            ("scripts", Way::Handler(_) | Way::Link) => {
                "do it in a script file with addEventListener".to_owned()
            }
            ("scripts", _) => "put it into a file, and name that with <script src>".to_owned(),
            _ => "take the file into the site".to_owned(),
        }
    }
}

/// Which addresses are the site's own.
pub(super) struct Rules<'a> {
    pub(super) security: &'a Security,
    /// Whether to look for what only the strict setting stops.
    pub(super) strict: bool,
    /// Names of hosts, with their port.
    pub(super) own: Vec<String>,
}

impl Rules<'_> {
    /// Why something from this address is refused.
    fn way(&self, kind: &'static str, link: &str) -> Option<Way> {
        // Browsers drop these, and take a `\` for a `/`.
        let link: String = link
            .trim()
            .chars()
            .filter(|c| !"\t\r\n".contains(*c))
            .collect();
        let start = |start: &str| {
            link.get(..start.len())
                .is_some_and(|head| head.eq_ignore_ascii_case(start))
        };
        if start("data:") {
            return (kind != "fonts").then_some(Way::Data);
        }
        let host = host_of(&link)?;
        // A template puts it together.
        if host.contains(['{', '}', '%']) || host.is_empty() {
            return None;
        }
        (!self.is_own(&host) && !self.security.allows(kind, &host)).then_some(Way::From(host))
    }

    /// Everything in a page, a template or a text that would be refused, with its place.
    fn in_html(&self, html: &str) -> Vec<(Found, usize)> {
        let mut found = Vec::new();
        let mut at = 0;
        while let Some(next) = html[at..].find('<') {
            let start = at + next;
            if let Some(end) = markup_end(html, start) {
                at = end;
                continue;
            }
            let Some(tag) = name_at(html, start + 1) else {
                at = start + 1;
                continue;
            };
            let (attributes, end) = attributes(html, start + 1 + tag.len());
            at = match RAW.contains(&&*tag) {
                true => raw_end(html, end, &tag),
                false => end,
            };
            let value = |wanted: &str| {
                let found = attributes.iter().find(|one| one.name == wanted)?;
                Some(unescaped(&html[found.start..found.end]))
            };
            let mut add = |kind, way: Option<Way>| {
                if let Some(way) = way {
                    found.push((Found { kind, way }, start));
                }
            };
            match &*tag {
                "object" | "embed" | "applet" => {
                    let link = value("data").or_else(|| value("src"));
                    let way = link.as_deref().map(|link| {
                        host_of(link).map_or(Way::Own, |host| match self.is_own(&host) {
                            true => Way::Own,
                            false => Way::From(host),
                        })
                    });
                    let has_type = value("type").or_else(|| value("code")).is_some();
                    // Without either, it only holds what is in it.
                    add("objects", way.or(has_type.then_some(Way::Own)));
                }
                "base" => {
                    let link = value("href").unwrap_or_default();
                    let way = self.way("base", &link);
                    add("base", way.filter(|way| matches!(way, Way::From(_))));
                }
                _ if !self.strict => {}
                "script" => match value("src") {
                    Some(link) => add("scripts", self.way("scripts", &link)),
                    None if runs(value("type").as_deref()) => {
                        let text = &html[end..at];
                        let is_empty = text.trim().is_empty();
                        add("scripts", (!is_empty).then(|| Way::Inline(start_of(text))));
                    }
                    None => {}
                },
                "style" => {
                    let text = &html[end..at];
                    let is_empty = text.trim().is_empty();
                    add("styles", (!is_empty).then(|| Way::Inline(start_of(text))));
                }
                "link" => {
                    let rel = value("rel").unwrap_or_default().to_ascii_lowercase();
                    if rel.split_whitespace().any(|rel| rel == "stylesheet") {
                        let link = value("href").unwrap_or_default();
                        add("styles", self.way("styles", &link));
                    }
                }
                // With `srcdoc`, the page stands in the attribute.
                "iframe" | "frame" if value("srcdoc").is_none() => {
                    let link = value("src").unwrap_or_default();
                    add("frames", self.way("frames", &link));
                }
                _ => {}
            }
            if !self.strict {
                continue;
            }
            for one in &attributes {
                let text = html[one.start..one.end].trim();
                let is_handler = one.name.strip_prefix("on").is_some_and(|name| {
                    name.len() > 2 && name.bytes().all(|b| b.is_ascii_lowercase())
                });
                if is_handler && !text.is_empty() {
                    let way = Way::Handler(one.name.clone());
                    add("scripts", Some(way));
                }
                let is_link = ["href", "src", "action", "formaction", "xlink:href"];
                let is_script = |text: &str| {
                    let text = unescaped(text).trim_start().to_ascii_lowercase();
                    // `javascript:;` is only there to do nothing.
                    let code = text.strip_prefix("javascript:");
                    code.is_some_and(|code| {
                        !["", ";", "void(0)", "void(0);"].contains(&code.trim())
                    })
                };
                if is_link.contains(&&*one.name) && is_script(text) {
                    add("scripts", Some(Way::Link));
                }
            }
        }
        found
    }

    fn is_own(&self, host: &str) -> bool {
        self.own.iter().any(|own| own.eq_ignore_ascii_case(host))
    }

    /// The same for a style sheet: others that it takes in, and its fonts.
    fn in_style(&self, css: &str) -> Vec<(Found, usize)> {
        if !self.strict {
            return Vec::new();
        }
        let css = without_comments(css);
        let lower = css.to_ascii_lowercase();
        let mut found = Vec::new();
        for (kind, word, end) in [("styles", "@import", ';'), ("fonts", "@font-face", '}')] {
            for (at, _) in lower.match_indices(word) {
                let from = at + word.len();
                let rule = &css[from..];
                // An address can have a `;` in it, such as those of Google Fonts.
                for link in links_until(rule, end, kind == "styles") {
                    if let Some(way) = self.way(kind, link) {
                        found.push((Found { kind, way }, at));
                    }
                }
            }
        }
        found
    }
}

/// Whether a browser runs a script of this type.
fn runs(kind: Option<&str>) -> bool {
    let kind = kind.unwrap_or("").trim().to_ascii_lowercase();
    ["", "module", "importmap", "speculationrules"].contains(&&*kind)
        || ["javascript", "ecmascript", "jscript", "livescript"]
            .iter()
            .any(|name| kind.contains(name))
}

/// The start of a script or style, on one line.
fn start_of(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().take(SHOWN).collect();
    words.join(" ").chars().take(SHOWN).collect()
}

/// The same text with spaces for its comments, so that all else keeps its place.
fn without_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(at) = rest.find("/*") {
        out.push_str(&rest[..at]);
        let end = rest[at + 2..]
            .find("*/")
            .map_or(rest.len(), |end| at + 2 + end + 2);
        let blank = |b: u8| if b == b'\n' { '\n' } else { ' ' };
        out.extend(rest[at..end].bytes().map(blank));
        rest = &rest[end..];
    }
    out + rest
}

/// The addresses in a rule of CSS up to its end. In an `@import`, one can stand in quotes
/// alone.
fn links_until(rule: &str, end: char, can_be_bare: bool) -> Vec<&str> {
    let mut links = Vec::new();
    let mut at = 0;
    while let Some(c) = rest_char(rule, at) {
        if c == end {
            break;
        }
        let is_url = rule
            .get(at..at + 4)
            .is_some_and(|start| start.eq_ignore_ascii_case("url("));
        if is_url {
            at += 4;
            at += rule[at..].len() - rule[at..].trim_start().len();
            if !rule[at..].starts_with(['"', '\'']) {
                let length = rule[at..].find(')').unwrap_or(rule.len() - at);
                links.push(rule[at..at + length].trim());
                at += length;
                continue;
            }
        }
        match rest_char(rule, at) {
            Some(quote @ ('"' | '\'')) => {
                let from = at + 1;
                let length = rule[from..].find(quote).unwrap_or(rule.len() - from);
                if is_url || can_be_bare && links.is_empty() {
                    links.push(&rule[from..from + length]);
                }
                at = from + length + 1;
            }
            Some(c) => at += c.len_utf8(),
            None => break,
        }
    }
    links
}

fn rest_char(text: &str, at: usize) -> Option<char> {
    text.get(at..)?.chars().next()
}

/// A text in which something can stand, by the name of its file.
struct Source {
    file: String,
    found: Vec<(Found, usize)>,
}

/// Collects what is refused on all pages.
pub(super) struct Finder<'a> {
    rules: Rules<'a>,
    templates: Vec<Source>,
    /// What was found, by its file and line, with the pages that have it.
    all: BTreeMap<(Option<String>, Option<usize>, Found), BTreeSet<usize>>,
    /// The names of the pages, in the order of the site.
    pages: Vec<String>,
}

impl<'a> Finder<'a> {
    /// `theme` is the folder with the templates, and `name` the name of the theme.
    pub(super) fn new(rules: Rules<'a>, theme: &Path, name: &str) -> Finder<'a> {
        let mut templates = Vec::new();
        let mut folders = vec![(theme.to_owned(), format!("themes/{name}"))];
        while let Some((folder, above)) = folders.pop() {
            // What can't be read is no template that a page was made with.
            for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                let file = format!("{above}/{name}");
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                let lower = name.to_ascii_lowercase();
                let is_template = [".twig", ".html", ".htm"]
                    .iter()
                    .any(|ending| lower.ends_with(ending));
                if kind.is_dir() {
                    folders.push((entry.path(), file));
                } else if kind.is_file()
                    && is_template
                    && let Ok(text) = fs::read_to_string(entry.path())
                {
                    let found = with_lines(rules.in_html(&text), &text);
                    templates.push(Source { file, found });
                }
            }
        }
        templates.sort_by(|a, b| a.file.cmp(&b.file));
        Finder {
            rules,
            templates,
            all: BTreeMap::new(),
            pages: Vec::new(),
        }
    }

    /// Looks at a page as visitors get it. `source` is the text of its file, if it has one.
    pub(super) fn page(&mut self, name: &str, html: &str, source: Option<(&str, &str)>) {
        let at = self.pages.len();
        self.pages.push(name.to_owned());
        let mut found: Vec<Found> = Vec::new();
        for (one, _) in self.rules.in_html(html) {
            if !found.contains(&one) {
                found.push(one);
            }
        }
        if found.is_empty() {
            return;
        }
        let own = source.map(|(file, text)| Source {
            file: file.to_owned(),
            found: with_lines(self.rules.in_html(text), text),
        });
        for made in found {
            let mut places = Vec::new();
            for source in self.templates.iter().chain(&own) {
                let first = source.found.iter().find(|(one, _)| one.becomes(&made));
                places.extend(first.map(|(_, line)| (Some(source.file.clone()), Some(*line))));
            }
            if places.is_empty() {
                places.push((None, None));
            }
            for (file, line) in places {
                let place = (file, line, made.clone());
                self.all.entry(place).or_default().insert(at);
            }
        }
    }

    /// Looks at a style sheet, or at an HTML file of the owner's.
    pub(super) fn file(&mut self, name: &str, text: &str, is_style: bool) {
        let found = match is_style {
            true => self.rules.in_style(text),
            false => self.rules.in_html(text),
        };
        let mut said: Vec<Found> = Vec::new();
        for (one, line) in with_lines(found, text) {
            if !said.contains(&one) {
                said.push(one.clone());
                let place = (Some(name.to_owned()), Some(line), one);
                self.all.entry(place).or_default();
            }
        }
    }

    pub(super) fn finish(self) -> Vec<Blocked> {
        let all = self
            .all
            .into_iter()
            .map(|((file, line, found), on)| Blocked {
                file,
                line,
                kind: found.kind,
                what: found.what(),
                hint: found.hint(),
                allow: found.allow(),
                pages: on.into_iter().map(|at| self.pages[at].clone()).collect(),
            });
        all.collect()
    }
}

/// With the number of the line in place of the place in the text.
fn with_lines(found: Vec<(Found, usize)>, text: &str) -> Vec<(Found, usize)> {
    let line = |at: usize| {
        text.as_bytes()[..at]
            .iter()
            .filter(|b| **b == b'\n')
            .count()
            + 1
    };
    found
        .into_iter()
        .map(|(found, at)| (found, line(at)))
        .collect()
}
