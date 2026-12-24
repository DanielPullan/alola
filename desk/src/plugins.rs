//! What each plugin whose work Alola does needs from the site before it can do anything.

use std::fs;
use std::path::Path;

use alola::content::Page;
use serde_json::{Map, Value};

/// How many templates are read, and how much of each.
const TEMPLATES: usize = 300;
const LARGEST: u64 = 1024 * 1024;

/// What a plugin needs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Wants {
    Nothing,
    /// A theme with one of these in its templates.
    Theme(&'static [&'static str]),
    DatedPages,
    /// The same, and a theme with one of these.
    DatedPagesAndTheme(&'static [&'static str]),
    SearchPage,
    Pictures,
    OldAddresses,
}

/// `None` for a plugin that nobody has described here. A test finds it.
pub fn wants(plugin: &str) -> Option<Wants> {
    use Wants::*;
    Some(match plugin {
        "PicoRobots" | "PicoXMLSitemap" | "PicoFilePrefixes" | "TableOfContents" => Nothing,
        "ScheduledPosts" | "SmallerPictures" => Nothing,
        "RssMaker" => DatedPages,
        "Pagination" => DatedPagesAndTheme(&[
            "paged_pages",
            "pagination_links",
            "next_page_url",
            "prev_page_url",
            "next_page_link",
            "prev_page_link",
        ]),
        "PicoTags" => Theme(&["apply_tag_filter", "get_all_tags", ".tags"]),
        "PicoExcerpt" => Theme(&[".excerpt"]),
        "PicoParsePagesContent" => Theme(&[".content"]),
        "PicoSearch" => SearchPage,
        "PicoPagesList" => Theme(&["nested_pages", "navigation", "|only", "|exclude"]),
        "at_navigation" => Theme(&["at_navigation"]),
        "pico_categories_page" => Theme(&["pico_categories_page"]),
        "PicoPagesImages" => Pictures,
        "RelatedPosts" => Theme(&["related_pages"]),
        "ReadingTime" => Theme(&["reading_time"]),
        "Redirects" => OldAddresses,
        _ => return None,
    })
}

/// What is there of all that.
pub struct Site<'a> {
    pub root: &'a Path,
    pub theme: &'a str,
    pub settings: &'a Value,
    pub pages: &'a [Page],
    templates: String,
}

/// The templates in the folder of a theme as one text, without its blanks, so that
/// `| only` is found as `|only`.
pub fn templates(theme: &Path) -> String {
    let mut templates = String::new();
    let mut folders = vec![theme.to_owned()];
    let mut left = TEMPLATES;
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let (path, Ok(kind)) = (entry.path(), entry.file_type()) else {
                continue;
            };
            let is_template = path
                .extension()
                .is_some_and(|ending| ending == "twig" || ending == "html");
            let is_small = entry.metadata().is_ok_and(|about| about.len() <= LARGEST);
            if kind.is_dir() {
                folders.push(path);
            } else if kind.is_file() && is_template && is_small && left > 0 {
                left -= 1;
                let text = fs::read(path).unwrap_or_default();
                templates.push_str(&String::from_utf8_lossy(&text).replace(' ', ""));
                templates.push('\n');
            }
        }
    }
    templates
}

impl<'a> Site<'a> {
    pub fn new(root: &'a Path, theme: &'a str, settings: &'a Value, pages: &'a [Page]) -> Site<'a> {
        Site {
            root,
            theme,
            settings,
            pages,
            templates: templates(&root.join("themes").join(theme)),
        }
    }

    /// Why this plugin can't do anything yet, in a plain sentence.
    pub fn lacks(&self, plugin: &str) -> Option<String> {
        let uses = |words: &[&str]| words.iter().any(|word| self.templates.contains(word));
        let theme = || format!("The theme {} doesn't show what it gives.", self.theme);
        let is_dated = self.pages.iter().any(|page| page.time.is_some());
        let dates = || "No page has a date yet.".to_owned();
        match wants(plugin)? {
            Wants::Nothing => None,
            Wants::Theme(words) => (!uses(words)).then(theme),
            Wants::DatedPages => (!is_dated).then(dates),
            Wants::DatedPagesAndTheme(words) => match uses(words) {
                true => (!is_dated).then(dates),
                false => Some(theme()),
            },
            Wants::SearchPage => {
                let is_search = |page: &&Page| page.id.rsplit('/').next() == Some("search");
                let Some(page) = self.pages.iter().find(is_search) else {
                    return Some("It needs a page search.md with the template search.".to_owned());
                };
                let template = page.meta["template"].as_str().unwrap_or_default();
                let has_template = !template.is_empty() && uses(&["apply_search"]);
                (!has_template).then(|| match template.is_empty() {
                    true => "The page search.md needs the line Template: search.".to_owned(),
                    false => theme(),
                })
            }
            Wants::Pictures => {
                let folder = self.settings["images_path"].as_str().unwrap_or("images");
                match uses(&["images"]) {
                    true => (!self.root.join(folder).is_dir())
                        .then(|| format!("There is no folder {folder} with pictures yet.")),
                    false => Some(theme()),
                }
            }
            Wants::OldAddresses => {
                let is_given = |value: &Value| match value {
                    Value::Null => false,
                    Value::Array(all) => !all.is_empty(),
                    Value::Object(all) => !all.is_empty(),
                    other => other != "",
                };
                let has_alias = |page: &Page| {
                    let given = |meta: &Map<String, Value>| {
                        let names = ["Aliases", "aliases"];
                        names
                            .iter()
                            .any(|name| meta.get(*name).is_some_and(is_given))
                    };
                    given(&page.meta)
                };
                let has_some =
                    is_given(&self.settings["Redirects"]) || self.pages.iter().any(has_alias);
                (!has_some).then(|| {
                    "No old address is named yet, with the line Aliases in a page or with \
                     Redirects in the settings."
                        .to_owned()
                })
            }
        }
    }
}
