//! The search of the plugin PicoSearch in an export. Each search page gets a list of
//! the pages that it can find, and a script that looks through it in the visitor's
//! browser.

use std::collections::BTreeMap;

use anyhow::Result;
use serde_json::{Value, json};

use super::folder::{OutFolder, Written};
use super::html::{RAW, attributes, escaped, is_html, markup_end, name_at, raw_end, unescaped};
use super::links::{Links, Place, folder_of};
use super::names::{Claim, Names};
use super::plan::PlannedPage;
use super::report::Report;
use crate::config::{is_truthy, url_path};
use crate::content::{Page, page_url};
use crate::php;
use crate::site::Site;
use crate::stand_ins::search::{Search, Wanted};

const SCRIPT: &str = "alola-search.js";
const SCRIPT_TEXT: &str = include_str!("search.js");

/// In the folder of the search page.
const LIST: &str = "alola-search.json";

/// The `id` of the element for what was found.
const BOX: &str = "alola-search";

/// A list with more bytes than this gets a note.
const LARGE: usize = 1_000_000;

/// The headers that a list has, as themes show them. Others may be for nobody.
const HEADERS: [&str; 6] = ["title", "description", "author", "date", "tags", "category"];

/// A longer word without any accent is a picture that is written as text.
const LONGEST: usize = 1000;

/// The pages of an export with a search.
#[derive(Default)]
pub(super) struct SearchPages {
    /// Their folders.
    folders: Vec<String>,
}

impl SearchPages {
    pub(super) fn plan(
        site: &Site,
        planned: &[PlannedPage],
        names: &mut Names,
        report: &mut Report,
    ) -> SearchPages {
        let addresses = planned.iter().filter_map(|page| page.id.as_deref());
        let addresses = addresses.map(|id| site.address_of(id));
        let search = addresses.filter(|address| site.is_search(address));
        let folders: Vec<String> = search
            .map(|address| folder_of(address).to_owned())
            .collect();
        if folders.is_empty() {
            return SearchPages::default();
        }
        let lists = folders.iter().map(|folder| format!("{folder}/{LIST}"));
        for file in lists.chain([SCRIPT.to_owned()]) {
            if let Claim::Taken(other) = names.claim(&file) {
                let text = format!("no search, as its file would have the same name as {other}");
                report.skip(&file, "clash", &text);
                return SearchPages::default();
            }
        }
        SearchPages { folders }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.folders.is_empty()
    }

    /// Adds the script to a search page, and to the one for what isn't there.
    /// `address` is that of the page.
    pub(super) fn add(&self, links: &Links, address: Option<&str>, html: String) -> String {
        if self.is_empty() || !is_html(&html) {
            return html;
        }
        let Some(address) = address else {
            return self.add_to_not_found(links, html);
        };
        if !self
            .folders
            .iter()
            .any(|folder| folder == folder_of(address))
        {
            return html;
        }
        let (at, has_box) = end_of_text(&html);
        let mut new = String::new();
        if !has_box {
            new += &format!(
                "<div id=\"{BOX}\"><p class=\"search-status\" role=\"status\"></p></div>\n"
            );
        }
        new += &format!(
            "<noscript><p class=\"search-status\">The search needs JavaScript.</p></noscript>\n\
             <script src=\"{}{SCRIPT}\" defer></script>\n",
            Place::new(Some(address)).front()
        );
        format!("{}{new}{}", &html[..at], &html[at..])
    }

    /// Hosts show this page at any address, so the script needs a whole path.
    fn add_to_not_found(&self, links: &Links, html: String) -> String {
        if links.address.is_none() {
            return html;
        }
        let front = links.front_address();
        let folders: Vec<String> = self.folders.iter().map(|f| page_url(f, "", true)).collect();
        let new = format!(
            "<script src=\"{}{SCRIPT}\" data-search=\"{}\" defer></script>\n",
            escaped(url_path(&front)),
            escaped(&folders.join(" "))
        );
        let at = end_of_text(&html).0;
        format!("{}{new}{}", &html[..at], &html[at..])
    }

    /// Writes the script and the lists. `listed` are the pages that visitors can find.
    pub(super) fn write(
        &self,
        site: &Site,
        listed: &[&Page],
        folder: &mut OutFolder,
        report: &mut Report,
    ) -> Result<()> {
        let Some(search) = site.search() else {
            return Ok(());
        };
        let is_made = |name: &&String| report.pages.iter().any(|page| page.url == **name);
        let made: Vec<&String> = self.folders.iter().filter(is_made).collect();
        if made.is_empty() {
            return Ok(());
        }
        let mut files = vec![(SCRIPT.to_owned(), SCRIPT_TEXT.to_owned())];
        for name in made {
            let file = format!("{name}/{LIST}");
            let text = list(search, name, listed);
            if text.len() > LARGE {
                let size = text.len() as f64 / 1_000_000.0;
                report.note(
                    "other",
                    format!(
                        "the list for the search, {file}, has {size:.1} MB. A visitor's browser \
                         loads it for the first search. Most web hosts send it compressed, which \
                         is about a third of that (hint: the setting \"search_excludes\" keeps \
                         pages out of it)"
                    ),
                );
            }
            files.push((file, text));
        }
        for (file, text) in files {
            match folder.write(&file, &mut text.as_bytes())? {
                Written::Yes => {
                    report.assets += 1;
                    report.made.push(file);
                }
                Written::Taken => report.skip(
                    &file,
                    "clash",
                    "this system takes its name for that of another file, so it is left out",
                ),
            }
        }
        Ok(())
    }
}

/// Where the text of a page ends, and whether the theme has a place for what was
/// found.
fn end_of_text(html: &str) -> (usize, bool) {
    let (mut main, mut body, mut has_box) = (None, None, false);
    let mut at = 0;
    while let Some(next) = html[at..].find('<') {
        let start = at + next;
        at = start + 1;
        if let Some(end) = markup_end(html, start) {
            at = end;
        } else if let Some(name) = name_at(html, start + 1) {
            let (all, end) = attributes(html, start + 1 + name.len());
            let is_box = |a: &super::html::Attribute| {
                a.name == "id" && unescaped(&html[a.start..a.end]) == BOX
            };
            has_box |= all.iter().any(is_box);
            at = match RAW.contains(&&*name) {
                true => raw_end(html, end, &name),
                false => end,
            };
        } else if html[at..].starts_with('/') {
            match name_at(html, start + 2).as_deref() {
                Some("main") => main = Some(start),
                Some("body") => body = Some(start),
                _ => {}
            }
        }
    }
    (main.or(body).unwrap_or(html.len()), has_box)
}

/// The list for the search page in `folder`: for each page its address from there, its
/// title and its words.
fn list(search: &Search, folder: &str, listed: &[&Page]) -> String {
    let wanted = Wanted::in_area_of(folder);
    let up = Place::new(Some(folder));
    let found = listed.iter().filter(|page| search.may_find(page, &wanted));
    let pages: Vec<_> = found
        .map(|page| {
            let url = page_url(&page.address, up.front(), true);
            let end = if url.ends_with('/') { "" } else { "/" };
            json!([url + end, page.title, words(page)])
        })
        .collect();
    json!({ "low": search.low(), "pages": pages }).to_string()
}

/// The words of a page in order of the alphabet, each as often as the search counts
/// it. As it looks for words without spaces, it finds the same in them as in the text.
fn words(page: &Page) -> String {
    let text = format!("{}\n{}", shown_headers(page), page.body()).to_lowercase();
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for word in text.split_whitespace() {
        if word.len() <= LONGEST || !word.is_ascii() {
            *counts.entry(word).or_default() += 1;
        }
    }
    let words = counts.into_iter().flat_map(|(word, count)| {
        std::iter::repeat_n(word, count.min(crate::stand_ins::search::MOST))
    });
    words.collect::<Vec<_>>().join(" ")
}

/// The headers of `HEADERS` that the page has, without comments. A list is in a line.
fn shown_headers(page: &Page) -> String {
    let texts = |value: &Value| match value {
        Value::Array(list) => list.iter().filter_map(php::to_text).collect(),
        value => Vec::from_iter(php::to_text(value)),
    };
    let mut shown = String::new();
    for (name, value) in &page.meta {
        let lower = name.to_lowercase();
        if HEADERS.contains(&&*lower) && !page.is_filled(name) && is_truthy(value) {
            let texts = match page.written_date().filter(|_| lower == "date") {
                Some(date) => vec![date.to_owned()],
                None => texts(value),
            };
            shown += &format!("{name}: {}\n", texts.join(" "));
        }
    }
    shown
}
