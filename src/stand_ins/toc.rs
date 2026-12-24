//! What the plugin TableOfContents does: it lists the headings of a page.

use serde_json::{Map, Value};
use unicode_normalization::UnicodeNormalization;

use crate::export::html::{RAW, attributes, escaped, markup_end, name_at, raw_end, unescaped};
use crate::php;

/// The setting, and the header of a page.
pub(crate) const HEADER: (&str, &str) = ("TOC", "toc");

/// Its style sheet, below the site's address.
pub(crate) const STYLE: &str = "plugins/TableOfContents/style.css";

/// What is in it. It is Alola's own, for the classes that the plugin gives.
pub(crate) const STYLE_TEXT: &str = include_str!("toc.css");

const STYLES: [&str; 4] = ["numbers", "bullets", "none", "default"];

#[derive(Debug)]
pub(crate) struct Toc(Value);

/// A tag, or something else in `<>`, which has no name.
struct Tag {
    name: String,
    is_end: bool,
    start: usize,
    end: usize,
    id: String,
}

struct Heading {
    level: u8,
    id: String,
    /// In HTML, without tags.
    text: String,
}

impl Toc {
    pub(crate) fn new(settings: &Value) -> Toc {
        Toc(settings[HEADER.0].clone())
    }

    /// The HTML of a page with its list, and the list itself.
    pub(crate) fn add(
        &self,
        html: &str,
        meta: &Map<String, Value>,
    ) -> Result<(String, String), String> {
        let get = |name: &str| {
            let own = meta.get(HEADER.1).map_or(&Value::Null, |own| &own[name]);
            let value = if own.is_null() { &self.0[name] } else { own };
            php::to_text(value).filter(|_| !value.is_null())
        };
        let choice = |name: &str, all: &[&str], usual: &str| {
            let value = get(name).unwrap_or_else(|| usual.to_owned());
            match all.contains(&&*value) {
                true => Ok(value),
                false => Err(format!(
                    "`{}` has no {name} \"{value}\" (hint: it can be {})",
                    HEADER.0,
                    all.join(", ")
                )),
            }
        };
        let number = |name: &str, usual: usize| {
            let value = get(name).and_then(|value| value.trim().parse().ok());
            value.unwrap_or(usual)
        };
        let tag = choice("tag", &["ol", "ul"], "ol")?;
        let style = choice("style", &STYLES, "none")?;
        let (min, max) = (number("min_level", 1), number("max_level", 5));

        let tags = tags(html);
        let mut headings = Vec::new();
        // Where each has its name, to put the `id` behind it.
        let mut places = Vec::new();
        for (at, tag) in tags.iter().enumerate() {
            if let Some(rank) = level(tag).filter(|_| !tag.is_end)
                && (min..=max).contains(&usize::from(rank))
            {
                let text = text(html, &tags[at..], |next| level(next).is_some());
                let id = match tag.id.is_empty() {
                    true => slug(&unescaped(&text)),
                    false => tag.id.clone(),
                };
                places.push((tag.start + 1 + tag.name.len(), tag.id.is_empty()));
                headings.push(Heading {
                    level: rank,
                    id,
                    text,
                });
            }
        }
        if html.trim().is_empty() || min > max || headings.len() < number("min_headers", 2) {
            return Ok((html.to_owned(), String::new()));
        }

        let mut list = String::from("<div id=\"toc\">");
        if let Some(heading) = get("heading") {
            let heading = escaped(&unescaped(&heading));
            list += &format!("<div class=\"toc-heading\">{heading}</div>");
        }
        let start = match &*style {
            "default" => format!("<{tag}>"),
            style => format!("<{tag} class=\"toc-{style}\">"),
        };
        let mut done = 0;
        write(&headings, &mut done, (&start, &tag), &mut list);
        list += "</div>";

        // Those behind the end of the list get no `id`, as with the plugin.
        let mut changes = Vec::new();
        for ((place, is_new), heading) in places.into_iter().zip(&headings).take(done + 1) {
            if is_new {
                changes.push((place, place, format!(" id=\"{}\"", heading.id)));
            }
        }
        let marker = tags.iter().enumerate().find_map(|(at, tag)| {
            let is_start = tag.name == "p" && !tag.is_end;
            let is_it =
                is_start && text(html, &tags[at..], |next| next.name == "p").trim() == "[toc]";
            let end = is_it.then(|| tags[at + 1..].iter().find(|tag| tag.name == "p"))??;
            Some((tag.start, end.end, list.clone()))
        });
        changes.extend(marker);
        changes.sort_by_key(|(start, ..)| *start);
        let mut out = String::with_capacity(html.len() + list.len());
        let mut from = 0;
        for (start, end, new) in changes {
            out += &html[from..start];
            out += &new;
            from = end;
        }
        Ok((out + &html[from..], list))
    }
}

/// Writes the list from the heading `at` on. It ends as the plugin's does: where
/// the next heading is above the one before. `at` is the last one in it then.
fn write(headings: &[Heading], at: &mut usize, tags: (&str, &str), out: &mut String) {
    let (start, name) = tags;
    *out += start;
    while let Some(heading) = headings.get(*at) {
        *out += &format!("<li><a href=\"#{}\">{}</a>", heading.id, heading.text);
        let is_next = |at: usize, test: fn(&u8, &u8) -> bool| {
            let next = headings.get(at + 1);
            next.is_some_and(|next| test(&next.level, &heading.level))
        };
        if is_next(*at, u8::gt) {
            *at += 1;
            write(headings, at, tags, out);
        }
        *out += "</li>";
        if is_next(*at, u8::lt) {
            break;
        }
        *at += 1;
    }
    *out += &format!("</{name}>");
}

fn level(tag: &Tag) -> Option<u8> {
    match tag.name.as_bytes() {
        [b'h', level @ b'1'..=b'6'] => Some(level - b'0'),
        _ => None,
    }
}

/// The text behind the first of these tags, up to one that ends it.
fn text(html: &str, tags: &[Tag], is_end: impl Fn(&Tag) -> bool) -> String {
    let mut out = String::new();
    for pair in tags.windows(2) {
        out += &html[pair[0].end..pair[1].start];
        if is_end(&pair[1]) {
            break;
        }
    }
    out
}

fn tags(html: &str) -> Vec<Tag> {
    let mut tags = Vec::new();
    let mut at = 0;
    while let Some(next) = html[at..].find('<') {
        let start = at + next;
        let is_end = html[start..].starts_with("</");
        let name_start = start + 1 + usize::from(is_end);
        let mut tag = Tag {
            name: String::new(),
            is_end,
            start,
            end: start + 1,
            id: String::new(),
        };
        if let Some(end) = markup_end(html, start) {
            tag.end = end;
        } else if let Some(name) = name_at(html, name_start) {
            let (attributes, end) = attributes(html, name_start + name.len());
            let id = attributes.iter().find(|attribute| attribute.name == "id");
            tag.id = id.map_or("", |id| &html[id.start..id.end]).to_owned();
            tag.end = match !is_end && RAW.contains(&&*name) {
                true => raw_end(html, end, &name),
                false => end,
            };
            tag.name = name;
        } else {
            at = start + 1;
            continue;
        }
        at = tag.end;
        tags.push(tag);
    }
    tags
}

/// Letters that Unicode takes for ones of their own, and people for these.
pub(crate) fn plain_letters(c: char) -> Option<&'static str> {
    Some(match c {
        'ß' => "ss",
        'æ' | 'Æ' => "ae",
        'œ' | 'Œ' => "oe",
        'ø' | 'Ø' => "o",
        'ł' | 'Ł' => "l",
        _ => return None,
    })
}

/// The plugin's `slugify`: letters without their accents, and digits.
fn slug(text: &str) -> String {
    let mut slug = String::new();
    for c in text.nfc() {
        if !c.is_alphabetic() && !c.is_ascii_digit() {
            if !slug.is_empty() && !slug.ends_with('-') {
                slug.push('-');
            }
            continue;
        }
        match plain_letters(c) {
            Some(letters) => slug += letters,
            None => slug.extend(c.nfkd().filter(char::is_ascii_alphanumeric)),
        }
    }
    let slug = slug.trim_end_matches('-').to_ascii_lowercase();
    match &*slug {
        // To PHP `0` is nothing.
        "" | "0" => "n-a".into(),
        _ => slug,
    }
}
