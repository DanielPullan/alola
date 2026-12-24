//! Changes the links in the HTML of a page. Everything else stays as it is,
//! to the last byte.

use std::collections::HashSet;

use super::links::{Links, Place, Seen, is_elsewhere};

/// Attributes that hold one address.
const LINK: [&str; 11] = [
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
pub(crate) const RAW: [&str; 8] = [
    "iframe", "noembed", "noframes", "script", "style", "textarea", "title", "xmp",
];

/// An attribute, as places in the text.
pub(crate) struct Attribute {
    pub(crate) name: String,
    /// Without the quotes.
    pub(crate) start: usize,
    pub(crate) end: usize,
    has_value: bool,
}

struct PageWriter<'a, 'l> {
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
    let mut writer = PageWriter {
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
        writer.data(html.len());
    }
    let PageWriter {
        out,
        place,
        mut seen,
        ..
    } = writer;
    (links.clean(out, &place, &mut seen), seen)
}

/// Whether this isn't a feed, a site map or JSON.
pub(super) fn is_html(text: &str) -> bool {
    let mut text = text.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    // A feed can start with comments, and with style sheets of its own.
    let mut is_xml = false;
    loop {
        is_xml |= text
            .get(..5)
            .is_some_and(|start| start.eq_ignore_ascii_case("<?xml"));
        let end = match text {
            text if text.starts_with("<!--") => "-->",
            text if text.starts_with("<?") => "?>",
            _ => break,
        };
        let Some((_, rest)) = text.split_once(end) else {
            break;
        };
        text = rest.trim_start();
    }
    let starts = |start: &str| {
        text.get(..start.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(start))
    };
    if starts("{") || starts("[") {
        return serde_json::from_str::<serde_json::Value>(text).is_err();
    }
    let feeds = ["<rss", "<feed", "<rdf:rdf", "<urlset", "<sitemapindex"];
    if feeds.iter().any(|start| starts(start)) {
        return false;
    }
    // Old pages in XHTML start with `<?xml` too.
    let head: String = text.chars().take(1000).collect();
    !is_xml || head.to_ascii_lowercase().contains("<html")
}

/// What a page gets if it doesn't say that it is in UTF-8.
const UTF_8: &str = "<meta charset=\"utf-8\">";

/// How far browsers look for it, in bytes.
const LOOKED_AT: usize = 1024;

/// A page that says that it is in UTF-8, as many web hosts don't. The tag goes in
/// front of what is in `<head>`, as the first one counts. A part of a page or
/// something for a script would break with a tag, so it gets a byte order mark.
pub(super) fn in_utf_8(mut html: String) -> String {
    if html.trim().is_empty() || !is_html(&html) || says_utf_8(&html) {
        return html;
    }
    match head_start(&html) {
        Some((at, true)) => html.insert_str(at, UTF_8),
        Some((_, false)) => html.insert(0, '\u{feff}'),
        None => {}
    }
    html
}

/// A page with rules for browsers in front of all that is in its `<head>`, as they only count
/// for what comes after them. A part of a page stays as it is, as in `in_utf_8`.
pub(super) fn with_policy(mut html: String, policy: &str) -> String {
    if is_html(&html)
        && let Some((at, true)) = head_start(&html)
    {
        // Nothing in a policy means anything to HTML.
        let tag = format!("<meta http-equiv=\"Content-Security-Policy\" content=\"{policy}\">");
        html.insert_str(at, &tag);
    }
    html
}

/// Whether a browser finds out that a page is in UTF-8. If in doubt, it doesn't.
pub(super) fn says_utf_8(html: &str) -> bool {
    if html.starts_with('\u{feff}') {
        return true;
    }
    let mut at = 0;
    while let Some(next) = html[at..].find('<') {
        at += next;
        if at >= LOOKED_AT {
            return false;
        }
        if let Some(end) = markup_end(html, at) {
            at = end;
            continue;
        }
        let is_end = html[at..].starts_with("</");
        let start = if is_end { at + 1 } else { at };
        let Some(name) = name_at(html, start + 1) else {
            // Browsers take `</ ` for a comment.
            at = match html[at..].find('>') {
                Some(end) if is_end => at + end + 1,
                None if is_end => return false,
                _ => at + 1,
            };
            continue;
        };
        let (attributes, end) = attributes(html, start + 1 + name.len());
        // A tag without its end is none.
        if name == "plaintext" && !is_end || !html[..end].ends_with('>') {
            return false;
        }
        if is_end {
            at = end;
            continue;
        }
        if name == "meta"
            && let Some(encoding) = named_encoding(html, &attributes)
        {
            return matches!(&*encoding, "utf-8" | "utf8") && end <= LOOKED_AT;
        }
        at = end;
        // Some browsers look into this one, and others don't.
        if RAW.contains(&&*name) || name == "noscript" {
            at = raw_end(html, end, &name);
        }
    }
    false
}

/// The encoding that a `<meta>` names, in lower case.
fn named_encoding(html: &str, attributes: &[Attribute]) -> Option<String> {
    let value = |wanted: &str| {
        let mut all = attributes.iter();
        let found = all.find(|attribute| attribute.name == wanted)?;
        Some(html[found.start..found.end].to_ascii_lowercase())
    };
    let trimmed = |text: &str| {
        text.trim_matches(|c: char| c.is_ascii_whitespace())
            .to_owned()
    };
    if let Some(encoding) = value("charset") {
        return Some(trimmed(&encoding));
    }
    value("http-equiv").filter(|name| name == "content-type")?;
    let content = value("content")?;
    let mut words = content.split("charset").skip(1);
    // The first with a `=` counts.
    let given = words.find_map(|after| after.trim_ascii_start().strip_prefix('='))?;
    let given = given.trim_ascii_start();
    match given.chars().next() {
        Some(quote @ ('"' | '\'')) => {
            let (inside, _) = given[1..].split_once(quote)?;
            Some(trimmed(inside))
        }
        _ => {
            let end = |c: char| c.is_ascii_whitespace() || c == ';';
            given.split(end).next().map(str::to_owned)
        }
    }
}

/// Where the contents of the head start, also if the page has no tag for it. A
/// doctype stays in front, as browsers show the page in another way without one.
/// `None` if the page ends before. Also whether this is a whole page, with a
/// doctype, `<html>`, `<head>` or `<body>` at its start.
fn head_start(html: &str) -> Option<(usize, bool)> {
    let mut at = 0;
    let mut is_whole = false;
    loop {
        let rest = html[at..].trim_start_matches(|c: char| c.is_ascii_whitespace());
        let start = html.len() - rest.len();
        if let Some(end) = markup_end(html, start) {
            // Nothing after it is seen.
            if !html[start..end].ends_with('>') {
                return None;
            }
            let mut words = html[start..end].split(|c: char| c.is_ascii_whitespace() || c == '>');
            let mut is_next = |wanted: &str| {
                let word = words.find(|word| !word.is_empty());
                word.is_some_and(|word| word.eq_ignore_ascii_case(wanted))
            };
            // An SVG can have one of its own.
            is_whole |= is_next("<!doctype") && is_next("html");
            at = end;
            continue;
        }
        let name = match rest.starts_with('<') {
            true => name_at(html, start + 1).unwrap_or_default(),
            false => String::new(),
        };
        is_whole |= ["html", "head", "body"].contains(&&*name);
        if name != "html" && name != "head" {
            return Some((start, is_whole));
        }
        at = attributes(html, start + 1 + name.len()).1;
        if name == "head" {
            return Some((at, true));
        }
    }
}

/// The end of a comment, a doctype or something of XML that starts at `at`.
pub(crate) fn markup_end(html: &str, at: usize) -> Option<usize> {
    let rest = &html[at..];
    if !rest.starts_with("<!--") {
        let is_it = rest.starts_with("<!") || rest.starts_with("<?");
        return is_it.then(|| rest.find('>').map_or(html.len(), |end| at + end + 1));
    }
    if rest[4..].starts_with('>') || rest[4..].starts_with("->") {
        return rest.find('>').map(|end| at + end + 1);
    }
    let mut from = at + 4;
    while let Some(next) = html[from..].find("--") {
        from += next;
        for end in ["-->", "--!>"] {
            if html[from..].starts_with(end) {
                return Some(from + end.len());
            }
        }
        from += 1;
    }
    Some(html.len())
}

/// The name of a tag that starts at `at`, in lower case.
pub(crate) fn name_at(html: &str, at: usize) -> Option<String> {
    let rest = &html[at..];
    if !rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return None;
    }
    let is_end = |c: char| c.is_ascii_whitespace() || c == '/' || c == '>';
    let end = rest.find(is_end).unwrap_or(rest.len());
    Some(rest[..end].to_ascii_lowercase())
}

impl PageWriter<'_, '_> {
    /// Copies up to `end`, and changes only the addresses that Alola made.
    fn text(&mut self, end: usize, whole: bool) {
        let text = &self.html[self.done..end];
        if text.contains(self.links.host) {
            let text = self.links.fill(text, &self.place, whole, &mut self.seen);
            self.out.push_str(&text);
        } else {
            self.out.push_str(text);
        }
        self.done = end;
    }

    /// The same for a feed or JSON, where a link can also start with `/`.
    fn data(&mut self, end: usize) {
        let (links, place, seen) = (self.links, &self.place, &mut self.seen);
        let text = data_links(&self.html[self.done..end], |link| {
            links.link_if_known(link, place, true, seen)
        });
        let text = links.fill(&text, place, true, seen);
        self.out.push_str(&text);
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
            let is_post = value("method").is_some_and(|how| how.eq_ignore_ascii_case("post"));
            self.seen.has_form |= !is_dialog
                && self.links.is_own_form(action.as_deref(), &self.place)
                && (is_post || !self.links.is_search_form(action.as_deref(), &self.place));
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
            // With a `srcset`, the owner has smaller ones already.
            let is_picture = name == "img" && attribute.name == "src" && value("srcset").is_none();
            let smaller = is_picture
                .then(|| self.links.smaller(&text, &self.place, &mut self.seen))
                .flatten();
            let changed =
                smaller.or_else(|| self.value(&name, &attribute.name, &text, whole, is_refresh));
            match changed.filter(|changed| *changed != text) {
                Some(changed) => {
                    let changed = self
                        .links
                        .fill(&changed, &self.place, whole, &mut self.seen);
                    self.out.push_str(&with_change(given, &text, &changed));
                    self.done = attribute.end;
                }
                // The page's own address can be a part of a link for sharing.
                None => {
                    let is_link =
                        LINK.contains(&&*attribute.name) || MAYBE_LINK.contains(&&*attribute.name);
                    let whole = whole || is_link && is_elsewhere(&text);
                    self.text(attribute.end, whole);
                }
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
            } else if is_data {
                self.data(end);
            } else {
                self.text(end, matches!(&*name, "title" | "textarea"));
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
        // What a template has left of the address `https://…`.
        if LINK.contains(&name) && matches!(text, "http" | "https" | "https:" | "https:/") {
            seen.has_changed = true;
            return Some(place.front().to_owned());
        }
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
pub(crate) fn attributes(html: &str, mut at: usize) -> (Vec<Attribute>, usize) {
    let bytes = html.as_bytes();
    let mut found: Vec<Attribute> = Vec::new();
    let mut names = HashSet::new();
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
        if names.insert(name.clone()) {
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
pub(crate) fn raw_end(html: &str, from: usize, name: &str) -> usize {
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

/// Changes each link in a feed or JSON that starts with a single `/`.
fn data_links(text: &str, mut change: impl FnMut(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    for (at, _) in text.match_indices(['"', '\'', '>']) {
        let start = at + 1;
        let rest = &text[start..];
        let is_script = rest.starts_with(r"\/");
        let is_link = is_script && !rest[2..].starts_with(r"\/")
            || rest.starts_with('/') && !rest[1..].starts_with(['/', '>']);
        if at < done || !is_link {
            continue;
        }
        let end = match text.as_bytes()[at] {
            // Up to the next `>` or space, so that no part is read twice.
            b'>' => rest
                .find(|c: char| "<>".contains(c) || c.is_whitespace())
                .filter(|end| rest[*end..].starts_with('<')),
            quote => rest.find(quote as char),
        };
        let Some(given) = end.map(|end| &rest[..end]) else {
            continue;
        };
        // JSON has none of these entities, and XML no `\/`.
        let link = match is_script {
            true => given.replace(r"\/", "/"),
            false => unescaped(given),
        };
        if link.contains(char::is_whitespace) {
            continue;
        }
        if let Some(changed) = change(&link) {
            out.push_str(&text[done..start]);
            match is_script {
                true => out.push_str(&changed.replace('/', r"\/")),
                false => out.push_str(&with_change(given, &link, &changed)),
            }
            done = start + given.len();
        }
    }
    out.push_str(&text[done..]);
    out
}

/// Finds the addresses in CSS, from the first to the last. It remembers where the
/// next of each kind is, as a text can have many of one and none of the other.
struct StyleLinks<'t> {
    /// In lower case.
    text: &'t str,
    url: Option<usize>,
    import: Option<usize>,
}

impl<'t> StyleLinks<'t> {
    fn new(text: &'t str) -> StyleLinks<'t> {
        let mut links = StyleLinks {
            text,
            url: None,
            import: None,
        };
        links.url = links.next_url(0);
        links.import = links.next_import(0);
        links
    }

    fn next_url(&self, from: usize) -> Option<usize> {
        self.text[from..].find("url(").map(|at| from + at + 4)
    }

    fn next_import(&self, from: usize) -> Option<usize> {
        let mut imports = self.text[from..]
            .match_indices("@import")
            .map(|(at, import)| {
                let after = from + at + import.len();
                self.text.len() - self.text[after..].trim_start().len()
            });
        imports.find(|at| self.text[*at..].starts_with(['"', '\'']))
    }

    /// Where the first address after a `url(` or `@import` from `from` on starts,
    /// with its quotes.
    fn next(&mut self, from: usize) -> Option<usize> {
        if self.url.is_some_and(|at| at < from + 4) {
            self.url = self.next_url(from);
        }
        if self.import.is_some_and(|at| at < from + 7) {
            self.import = self.next_import(from);
        }
        self.url.into_iter().chain(self.import).min()
    }
}

/// Changes each address in CSS.
fn style_links(text: &str, mut change: impl FnMut(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let lower = text.to_ascii_lowercase();
    let mut done = 0;
    let mut links = StyleLinks::new(&lower);
    while let Some(start) = links.next(done) {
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
    found
}

/// Text for an attribute, whichever quotes it has.
pub(crate) fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('\'', "&#039;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The value `given` of an attribute, which means `text`, after a change to
/// `changed`. What is the same at both ends stays as it is written.
fn with_change(given: &str, text: &str, changed: &str) -> String {
    let same = |pair: &(char, char)| pair.0 == pair.1;
    let start: usize = text
        .chars()
        .zip(changed.chars())
        .take_while(same)
        .map(|(c, _)| c.len_utf8())
        .sum();
    let (rest, changed) = (&text[start..], &changed[start..]);
    let end: usize = rest
        .chars()
        .rev()
        .zip(changed.chars().rev())
        .take_while(same)
        .map(|(c, _)| c.len_utf8())
        .sum();
    // Where these places are in `given`.
    let place = |wanted: usize| {
        let (mut at, mut decoded) = (0, 0);
        while decoded < wanted
            && let Some((c, length)) = next_char(&given[at..])
        {
            at += length;
            decoded += c.len_utf8();
        }
        at
    };
    let middle = escaped(&changed[..changed.len() - end]);
    given[..place(start)].to_owned() + &middle + &given[place(text.len() - end)..]
}

/// The first character that the text of an attribute means, and its length as
/// it is written. Only the entities that can be in an address are known, and
/// any other stays as it is.
fn next_char(text: &str) -> Option<(char, usize)> {
    let first = text.chars().next()?;
    let entity = || {
        let end = text.find(';').filter(|end| *end <= 10)?;
        let c = match &text[1..end] {
            "amp" => '&',
            "quot" => '"',
            "apos" => '\'',
            "lt" => '<',
            "gt" => '>',
            name => {
                let number = name.strip_prefix('#')?;
                let code = match number.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16),
                    None => number.parse(),
                };
                char::from_u32(code.ok()?)?
            }
        };
        Some((c, end + 1))
    };
    let found = if first == '&' { entity() } else { None };
    Some(found.unwrap_or((first, first.len_utf8())))
}

/// The text of an attribute.
pub(crate) fn unescaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((c, length)) = next_char(rest) {
        out.push(c);
        rest = &rest[length..];
    }
    out
}
