//! What Alola says of a finished site, in the words of the app. Its own words are for the
//! terminal, and name files and addresses where people know titles.

use std::collections::HashMap;

use alola::export::Report;
use serde_json::Value;

/// How a note of Alola's goes in the app. The first part is what tells it from others. In the
/// second, `{before}` and `{after}` are what the note has around that part. If it is empty,
/// nobody has to know.
const NOTES: [(&str, &str); 13] = [
    // Every site with a feed would have this, and nobody can do anything about it.
    (
        "this is no HTML, but web hosts send an index.html as HTML",
        "",
    ),
    (
        "a form needs a server that takes what visitors send, unless a script on the page does: ",
        "A form does nothing by itself on finished pages, unless a script or another service takes \
         what readers send: {after}",
    ),
    (
        "as it is without: ",
        "A search or a list in several parts that the theme makes always shows its first part on \
         finished pages: {after}",
    ),
    (
        "address of the new site isn't known: ",
        "Search engines and feeds need the whole address of your site. Put it into Settings. These \
         pages want it: {after}",
    ),
    (
        "web hosts show 404.html at any address",
        "The page for what isn't there needs the address of your site to look right everywhere. Put \
         it into Settings.",
    ),
    (
        ": left out, as they need whole addresses",
        "Not made, as this needs the address of your site: {before}. Put it into Settings.",
    ),
    (
        "plugins aren't run, so what they add to the site is missing: ",
        "Plugins of Pico don't run here, so what they add is missing: {after}",
    ),
    (
        " isn't in the export, but its title may show, with a dead link, on: ",
        "{before} isn't published, but its title may show, with a dead link, on: {after}",
    ),
    (
        " isn't in the export, as it gave an error, but its title may show, with a dead link, on: ",
        "{before} couldn't be made, but its title may show, with a dead link, on: {after}",
    ),
    (
        " isn't there, but it is linked from ",
        "A link leads to {before}, which isn't there. It is on: {after}",
    ),
    (
        " is a folder without an index.html, but it is linked from ",
        "A link leads to the folder {before}, which has no page of its own. It is on: {after}",
    ),
    (
        "PHP files aren't in the export, and what they do is lost:",
        "PHP doesn't work on finished pages, so these files stay here: {after}",
    ),
    ("these pictures are only a little wider", ""),
];

/// The titles of the pages, by all that Alola calls them.
pub struct Titles(HashMap<String, String>);

impl Titles {
    /// `pages` is the list that the app shows.
    pub fn of(pages: &Value) -> Titles {
        let mut titles = HashMap::new();
        for page in pages.as_array().into_iter().flatten() {
            let Some(file) = page["file"].as_str() else {
                continue;
            };
            let Some(title) = page["title"].as_str().filter(|title| !title.is_empty()) else {
                continue;
            };
            let id = file.rsplit_once('.').map_or(file, |(id, _)| id);
            let address = match id.strip_suffix("index") {
                Some("") => "/",
                Some(folder) if folder.ends_with('/') => folder.trim_end_matches('/'),
                _ => id,
            };
            for name in [file, &format!("content/{file}"), address] {
                titles.insert(name.to_owned(), format!("“{title}”"));
            }
        }
        Titles(titles)
    }

    fn name(&self, name: &str) -> String {
        self.0.get(name).cloned().unwrap_or_else(|| name.to_owned())
    }

    /// The same for a list such as `pages about, blog/one and 3 more`.
    fn names(&self, list: &str) -> String {
        let list = list.trim();
        let list = list.strip_prefix("pages ").unwrap_or(list);
        let list = list.strip_prefix("page ").unwrap_or(list);
        let is_more = |more: &str| {
            let count = more.strip_suffix(" more");
            count.is_some_and(|count| count.bytes().all(|byte| byte.is_ascii_digit()))
        };
        let (list, more) = match list.rsplit_once(" and ") {
            Some((list, more)) if is_more(more) => (list, format!(" and {more}")),
            _ => (list, String::new()),
        };
        let names: Vec<String> = list
            .split([',', '\n'])
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(|name| self.name(name))
            .collect();
        names.join(", ") + &more
    }
}

/// All that the person should know. Not what the app's page shows by itself: the drafts, and
/// the pages that wait for their date, which `waits` tells by their files.
pub fn remarks(report: &Report, titles: &Titles, waits: impl Fn(&str) -> bool) -> Vec<String> {
    let mut all = Vec::new();
    for page in &report.skipped {
        let file = page.file.as_deref().unwrap_or(&page.what);
        if page.why == "hidden-name" || waits(file.strip_prefix("content/").unwrap_or(file)) {
            continue;
        }
        let name = titles.name(file);
        all.push(match page.why {
            "no-address" => format!(
                "{name} isn't published, as another page, a file or a folder has the same address. \
                 Give it another one."
            ),
            "error-page" => format!(
                "{name} isn't published, as a finished site has only one page for what isn't there."
            ),
            "error" => sentence(&format!("{name} couldn't be made: {}", page.text)),
            _ => sentence(&format!("{name} isn't published: {}", page.text)),
        });
    }
    for note in &report.notes {
        // The page of the app has a list of what waits, with the dates.
        if note.text.contains("date is still to come") {
            continue;
        }
        let text = in_words(&note.text, titles);
        if text.is_empty() {
            continue;
        }
        all.push(match (&note.file, note.line) {
            (Some(file), Some(line)) => format!("{}, line {line}: {text}", titles.name(file)),
            (Some(file), None) => format!("{}: {text}", titles.name(file)),
            _ => text,
        });
    }
    all
}

fn in_words(note: &str, titles: &Titles) -> String {
    for (part, words) in NOTES {
        let Some((before, after)) = note.split_once(part) else {
            continue;
        };
        let before = before.strip_prefix("The draft ").unwrap_or(before);
        let before = before.strip_prefix("The page ").unwrap_or(before);
        // A hint of the terminal would end up in the last name.
        let after = after.split(" (hint: ").next().unwrap_or(after);
        let after = after.split(". A web server").next().unwrap_or(after);
        let text = words
            .replace("{before}", &titles.names(before))
            .replace("{after}", &titles.names(after));
        return sentence(&text);
    }
    let note = note
        .replace("the export", "the finished site")
        .replace("An export", "A finished site");
    match note
        .strip_suffix(')')
        .and_then(|note| note.rsplit_once(" (hint: "))
    {
        Some((text, hint)) => format!("{} {}", sentence(text), sentence(hint)),
        None => sentence(&note),
    }
}

/// With a large letter at the start and a full stop at the end.
fn sentence(text: &str) -> String {
    let text = text.trim();
    let mut letters = text.chars();
    let Some(first) = letters.next() else {
        return String::new();
    };
    // The name of a file stays as it is.
    let word = text.split(' ').next().unwrap_or(text);
    let mut all = match word.contains(['.', '/', '_']) {
        true => text.to_owned(),
        false => first.to_uppercase().chain(letters).collect(),
    };
    if !all.ends_with(['.', '?', ':']) {
        all.push('.');
    }
    all
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn notes_are_in_the_words_of_the_app() {
        let titles = Titles::of(&json!([
            { "file": "index.md", "title": "Home" },
            { "file": "blog/index.md", "title": "Blog" },
            { "file": "blog/one.md", "title": "One" },
            { "file": "bare.md", "title": "" },
        ]));
        for (note, words) in [
            (
                "a form needs a server that takes what visitors send, unless a script on the page \
                 does: pages /, blog, bare and 3 more",
                "A form does nothing by itself on finished pages, unless a script or another service \
                 takes what readers send: “Home”, “Blog”, bare and 3 more.",
            ),
            (
                "assets/a.pdf isn't there, but it is linked from blog/one",
                "A link leads to assets/a.pdf, which isn't there. It is on: “One”.",
            ),
            (
                "The draft content/_new.md isn't in the export, but its title may show, with a dead \
                 link, on: /",
                "content/_new.md isn't published, but its title may show, with a dead link, on: \
                 “Home”.",
            ),
            (
                "sitemap.xml, feed.xml: left out, as they need whole addresses, and the address of \
                 the new site isn't known (hint: give it with --address)",
                "Not made, as this needs the address of your site: sitemap.xml, feed.xml. Put it into \
                 Settings.",
            ),
            (
                "no redirect from /old, as the export has something else there",
                "No redirect from /old, as the finished site has something else there.",
            ),
            (
                "something odd (hint: change it)",
                "Something odd. Change it.",
            ),
        ] {
            assert_eq!(in_words(note, &titles), words);
        }
    }
}
