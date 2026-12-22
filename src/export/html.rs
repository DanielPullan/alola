//! Changes the links in the HTML of a page. Everything else stays as it is,
//! to the last byte.

use super::address::HOST;
use super::links::{Links, Place, Seen};

/// Attributes that hold one address.
const LINK: [&str; 12] = [
    "action",
    "background",
    "cite",
    "data",
    "formaction",
    "href",
    "longdesc",
    "manifest",
    "poster",
    "src",
    "srcset",
    "xlink:href",
];

/// Attributes that scripts read. They hold an address if it leads somewhere.
const MAYBE_LINK: [&str; 11] = [
    "data-background",
    "data-bg",
    "data-full",
    "data-href",
    "data-image",
    "data-large",
    "data-lazy",
    "data-lazy-src",
    "data-original",
    "data-src",
    "data-thumb",
];

/// Attributes with several addresses.
const LINKS: [&str; 3] = ["data-srcset", "imagesrcset", "srcset"];

/// Tags whose text has no tags in it.
const RAW: [&str; 8] = [
    "iframe", "noembed", "noframes", "script", "style", "textarea", "title", "xmp",
];

/// An attribute, as places in the text.
struct Attribute {
    name: String,
    /// Without the quotes.
    start: usize,
    end: usize,
    has_value: bool,
}

struct Writer<'a, 'l> {
    links: &'a Links<'l>,
    place: Place,
    seen: Seen,
    html: &'a str,
    out: String,
    /// How much of `html` is in `out`.
    done: usize,
}

/// The page with its links changed, and what was seen in it.
pub(super) fn write(links: &Links, place: Place, html: &str) -> (String, Seen) {
    let mut writer = Writer {
        links,
        place,
        seen: Seen::default(),
        html,
        out: String::with_capacity(html.len()),
        done: 0,
    };
    if is_html(html) {
        writer.page();
    } else {
        // A feed or a list for scripts, which can be read from anywhere.
        writer.text(html.len(), true);
    }
    (writer.out, writer.seen)
}

/// Whether this isn't a feed, a site map or JSON.
pub(super) fn is_html(text: &str) -> bool {
    let text = text.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    let starts = |start: &str| {
        text.get(..start.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(start))
    };
    if starts("<?xml") {
        // Old pages in XHTML start like this too.
        let head: String = text.chars().take(1000).collect();
        return head.to_ascii_lowercase().contains("<html");
    }
    if starts("{") || starts("[") {
        return serde_json::from_str::<serde_json::Value>(text).is_err();
    }
    !["<rss", "<feed", "<urlset", "<sitemapindex"]
        .iter()
        .any(|start| starts(start))
}

impl Writer<'_, '_> {
    /// Copies up to `end`, and changes only the addresses that Alola made.
    fn text(&mut self, end: usize, whole: bool) {
        let text = &self.html[self.done..end];
        if text.contains(HOST) {
            let text = self.links.fill(text, &self.place, whole, &mut self.seen);
            self.out.push_str(&text);
        } else {
            self.out.push_str(text);
        }
        self.done = end;
    }

    fn page(&mut self) {
        let html = self.html;
        while let Some(at) = html[self.done..].find('<') {
            let start = self.done + at;
            let rest = &html[start..];
            if let Some(comment) = rest.strip_prefix("<!--") {
                let end = comment
                    .find("-->")
                    .map_or(html.len(), |at| start + 4 + at + 3);
                self.text(start, true);
                self.text(end, false);
            } else if rest[1..].starts_with(|c: char| c.is_ascii_alphabetic()) {
                self.text(start, true);
                self.tag(start);
            } else {
                self.text(start + 1, true);
            }
        }
        self.text(html.len(), true);
    }

    fn tag(&mut self, start: usize) {
        let html = self.html;
        let is_end = |c: char| c.is_ascii_whitespace() || c == '/' || c == '>';
        let name_end = html[start + 1..]
            .find(is_end)
            .map_or(html.len(), |at| start + 1 + at);
        let name = html[start + 1..name_end].to_ascii_lowercase();
        let (attributes, end) = attributes(html, name_end);
        let value = |wanted: &str| {
            let found = attributes
                .iter()
                .find(|attribute| attribute.name == wanted)?;
            Some(unescaped(&html[found.start..found.end]))
        };
        if name == "form" {
            let is_dialog = value("method").is_some_and(|how| how.eq_ignore_ascii_case("dialog"));
            let action = value("action");
            self.seen.has_form |=
                !is_dialog && self.links.is_own_form(action.as_deref(), &self.place);
        }
        let whole = needs_whole(&name, &value);
        let is_refresh = name == "meta"
            && value("http-equiv").is_some_and(|v| v.eq_ignore_ascii_case("refresh"));
        for attribute in &attributes {
            if !attribute.has_value {
                continue;
            }
            self.text(attribute.start, false);
            let given = &html[attribute.start..attribute.end];
            let text = unescaped(given);
            let changed = self.value(&name, &attribute.name, &text, whole, is_refresh);
            match changed.filter(|changed| *changed != text) {
                Some(changed) => {
                    let changed = self
                        .links
                        .fill(&changed, &self.place, whole, &mut self.seen);
                    self.out.push_str(&escaped(&changed));
                    self.done = attribute.end;
                }
                None => self.text(attribute.end, whole),
            }
        }
        self.text(end, false);
        if RAW.contains(&name.as_str()) {
            let end = raw_end(html, end, &name);
            let is_data = name == "script"
                && value("type")
                    .is_some_and(|kind| kind.eq_ignore_ascii_case("application/ld+json"));
            if name == "style" {
                self.style(end);
            } else {
                self.text(end, is_data || matches!(&*name, "title" | "textarea"));
            }
        }
    }

    /// The new value of an attribute, if it holds addresses.
    fn value(
        &mut self,
        tag: &str,
        name: &str,
        text: &str,
        whole: bool,
        is_refresh: bool,
    ) -> Option<String> {
        let (links, seen) = (self.links, &mut self.seen);
        if tag == "base" && name == "href" {
            return links.set_base(text, &mut self.place);
        }
        let place = &self.place;
        if LINKS.contains(&name) {
            return Some(link_list(text, |link| links.link(link, place, whole, seen)));
        }
        // `data` is only one of an object, and `cite` and the others are rare.
        if LINK.contains(&name) && (name != "data" || tag == "object") {
            return links.link(text, place, whole, seen);
        }
        if MAYBE_LINK.contains(&name) {
            return links.link_if_known(text, place, false, seen);
        }
        if name == "style" {
            return Some(style_links(text, |link| {
                links.link(link, place, false, seen)
            }));
        }
        if tag == "meta" && name == "content" {
            if is_refresh {
                let at = text.to_ascii_lowercase().find("url=")? + 4;
                let (before, link) = text.split_at(at);
                let link = link.trim().trim_matches(['"', '\'']);
                return Some(before.to_owned() + &links.link(link, place, false, seen)?);
            }
            // It may be any text, which only looks like a link.
            let is_link = text.starts_with('/') || text.contains("//");
            return is_link.then(|| links.link_if_known(text, place, whole, seen))?;
        }
        None
    }

    fn style(&mut self, end: usize) {
        let text = &self.html[self.done..end];
        let (links, place, seen) = (self.links, &self.place, &mut self.seen);
        let text = style_links(text, |link| links.link(link, place, false, seen));
        let text = links.fill(&text, place, false, seen);
        self.out.push_str(&text);
        self.done = end;
    }
}

/// Whether others read this tag, such as search engines, who want a whole
/// address.
fn needs_whole(tag: &str, value: &impl Fn(&str) -> Option<String>) -> bool {
    if value("itemprop").is_some() && (tag == "meta" || tag == "link") {
        return true;
    }
    if tag == "link" {
        let rel = value("rel").unwrap_or_default().to_ascii_lowercase();
        return rel.split_whitespace().any(|rel| match rel {
            "canonical" | "shortlink" | "amphtml" | "image_src" => true,
            "alternate" => value("hreflang").is_some(),
            _ => false,
        });
    }
    let name = value("property")
        .or_else(|| value("name"))
        .unwrap_or_default();
    let name = name.to_ascii_lowercase();
    tag == "meta"
        && (["og:", "twitter:", "article:", "fb:"]
            .iter()
            .any(|start| name.starts_with(start))
            || name == "identifier-url")
}

/// The attributes of a tag from `at` on, and where the tag ends.
fn attributes(html: &str, mut at: usize) -> (Vec<Attribute>, usize) {
    let bytes = html.as_bytes();
    let mut found: Vec<Attribute> = Vec::new();
    let skip = |mut at: usize, what: fn(u8) -> bool| {
        while bytes.get(at).is_some_and(|b| what(*b)) {
            at += 1;
        }
        at
    };
    loop {
        at = skip(at, |b| b.is_ascii_whitespace() || b == b'/');
        match bytes.get(at) {
            None => return (found, at),
            Some(b'>') => return (found, at + 1),
            _ => {}
        }
        let name_start = at;
        // A `=` at the start is a part of the name.
        at = skip(at + 1, |b| !b.is_ascii_whitespace() && !b"/>=".contains(&b));
        let name = html[name_start..at].to_ascii_lowercase();
        let equals = skip(at, |b| b.is_ascii_whitespace());
        let (mut start, mut end) = (at, at);
        let has_value = bytes.get(equals) == Some(&b'=');
        if has_value {
            start = skip(equals + 1, |b| b.is_ascii_whitespace());
            match bytes.get(start) {
                Some(quote @ (b'"' | b'\'')) => {
                    start += 1;
                    let length = html[start..].find(*quote as char);
                    end = length.map_or(html.len(), |length| start + length);
                    at = (end + 1).min(html.len());
                }
                _ => {
                    end = skip(start, |b| !b.is_ascii_whitespace() && b != b'>');
                    at = end;
                }
            }
        }
        // Browsers take the first of two with the same name.
        if !found.iter().any(|other| other.name == name) {
            found.push(Attribute {
                name,
                start,
                end,
                has_value,
            });
        }
    }
}

/// Where the text of a tag like `script` ends.
fn raw_end(html: &str, from: usize, name: &str) -> usize {
    let mut at = from;
    while let Some(next) = html[at..].find("</") {
        at += next;
        let after = &html.as_bytes()[at + 2..];
        let is_it = after
            .get(..name.len())
            .is_some_and(|found| found.eq_ignore_ascii_case(name.as_bytes()))
            && after
                .get(name.len())
                .is_none_or(|b| b.is_ascii_whitespace() || b"/>".contains(b));
        if is_it {
            return at;
        }
        at += 2;
    }
    html.len()
}

/// Changes each address of a `srcset`.
fn link_list(text: &str, mut change: impl FnMut(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        let start = rest
            .find(|c: char| !c.is_whitespace() && c != ',')
            .unwrap_or(rest.len());
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        if rest.is_empty() {
            return out;
        }
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let link = rest[..end].trim_end_matches(',');
        out.push_str(&change(link).unwrap_or_else(|| link.to_owned()));
        // The size goes on up to the next comma.
        let next = match link.len() < end {
            true => end,
            false => rest[end..].find(',').map_or(rest.len(), |at| end + at),
        };
        out.push_str(&rest[link.len()..next]);
        rest = &rest[next..];
    }
}

/// Changes each `url(…)` in CSS.
fn style_links(text: &str, mut change: impl FnMut(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let lower = text.to_ascii_lowercase();
    let mut done = 0;
    while let Some(at) = lower[done..].find("url(") {
        let start = done + at + 4;
        out.push_str(&text[done..start]);
        done = start;
        let inner = text[start..].trim_start();
        let quote = inner.chars().next().filter(|c| "\"'".contains(*c));
        let link_start = text.len() - inner.len() + usize::from(quote.is_some());
        let end = match quote {
            Some(quote) => text[link_start..].find(quote),
            None => text[link_start..].find(')'),
        };
        let Some(end) = end.map(|length| link_start + length) else {
            break;
        };
        let link = text[link_start..end].trim_end();
        if let Some(changed) = change(link) {
            out.push_str(&text[done..link_start]);
            out.push_str(&changed);
            done = link_start + link.len();
        } else {
            out.push_str(&text[done..end]);
            done = end;
        }
    }
    out.push_str(&text[done..]);
    out
}

/// Every address in a style sheet, but not those in its comments.
pub(super) fn style_addresses(text: &str) -> Vec<String> {
    let mut parts = text.split("/*");
    let mut bare = parts.next().unwrap_or("").to_owned();
    for part in parts {
        bare.push(' ');
        bare.push_str(part.split_once("*/").map_or("", |(_, after)| after));
    }
    let mut found = Vec::new();
    style_links(&bare, |link| {
        found.push(link.to_owned());
        None
    });
    let lower = bare.to_ascii_lowercase();
    for (at, import) in lower.match_indices("@import") {
        let rest = bare[at + import.len()..].trim_start();
        let quote = rest.chars().next().filter(|c| "\"'".contains(*c));
        if let Some(quote) = quote
            && let Some((link, _)) = rest[1..].split_once(quote)
        {
            found.push(link.to_owned());
        }
    }
    found
}

/// Text for an attribute, whichever quotes it has.
pub(super) fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('\'', "&#039;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The text of an attribute. Only the entities that can be in an address are
/// known, and any other stays as it is.
fn unescaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let entity = rest
            .find(';')
            .filter(|end| *end <= 10)
            .map(|end| &rest[1..end]);
        let c = entity.and_then(|name| match name {
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "lt" => Some('<'),
            "gt" => Some('>'),
            _ => {
                let number = name.strip_prefix('#')?;
                let code = match number.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16),
                    None => number.parse(),
                };
                char::from_u32(code.ok()?)
            }
        });
        match (c, entity) {
            (Some(c), Some(name)) => {
                out.push(c);
                rest = &rest[name.len() + 2..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}
