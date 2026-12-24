//! The plugins of Pico whose work Alola does itself. It does so where Pico would, or
//! where the site's own setting asks for it. Some make files, and
//! `export::made_files` has their texts. The others give templates more.
//!
//! The same setting switches on what only Alola has.

mod categories;
pub(crate) mod images;
pub(crate) mod menu;
mod old_menu;
pub(crate) mod pagination;
mod prefixes;
pub(crate) mod redirects;
mod related;
pub(crate) mod search;
pub(crate) mod tags;
pub(crate) mod toc;

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use serde_json::Value;

use crate::config::{Config, is_truthy};
use crate::content::Page;
use crate::left_out::{composer_plugins, installed, is_off};
use crate::php;
use categories::Categories;
use old_menu::OldMenu;
use pagination::Pagination;
use related::Related;
use search::Search;
use tags::Tags;
use toc::Toc;

/// Alola's own setting, with the names of plugins which needn't be there.
pub const SETTING: &str = "alola_plugins";

pub(crate) const ROBOTS: &str = "PicoRobots";
pub(crate) const XML_SITEMAP: &str = "PicoXMLSitemap";
pub(crate) const RSS: &str = "RssMaker";

const CATEGORIES: &str = "pico_categories_page";
const CONTENT: &str = "PicoParsePagesContent";
const EXCERPT: &str = "PicoExcerpt";
const FILE_PREFIXES: &str = "PicoFilePrefixes";
const OLD_MENU: &str = "at_navigation";
const PAGINATION: &str = "Pagination";
pub(crate) const PAGES_IMAGES: &str = "PicoPagesImages";
pub(crate) const PAGES_LIST: &str = "PicoPagesList";
pub(crate) const SEARCH: &str = "PicoSearch";
pub(crate) const TAGS: &str = "PicoTags";
pub(crate) const TOC: &str = "TableOfContents";

const ALL: [&str; 14] = [
    PAGINATION,
    OLD_MENU,
    CATEGORIES,
    EXCERPT,
    FILE_PREFIXES,
    PAGES_IMAGES,
    PAGES_LIST,
    CONTENT,
    ROBOTS,
    SEARCH,
    TAGS,
    TOC,
    XML_SITEMAP,
    RSS,
];

const READING_TIME: &str = "ReadingTime";
pub(crate) const REDIRECTS: &str = "Redirects";
const RELATED_POSTS: &str = "RelatedPosts";
pub(crate) const SCHEDULED_POSTS: &str = "ScheduledPosts";
pub(crate) const SMALLER_PICTURES: &str = "SmallerPictures";

/// What only Alola has. A plugin of Pico with such a name does something else.
const OWN: [&str; 5] = [
    REDIRECTS,
    SCHEDULED_POSTS,
    SMALLER_PICTURES,
    RELATED_POSTS,
    READING_TIME,
];

/// Those that are off if nothing is said.
const ASLEEP: [&str; 3] = [RSS, EXCERPT, CONTENT];

/// The setting with the number of words in an excerpt.
const EXCERPT_LENGTH: &str = "excerpt_length";

/// A file that no one has written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MadeFile {
    Robots,
    Sitemap,
    Feed,
    TocStyle,
}

impl MadeFile {
    const ALL: [MadeFile; 4] = [
        MadeFile::Robots,
        MadeFile::Sitemap,
        MadeFile::Feed,
        MadeFile::TocStyle,
    ];

    /// Where Pico has it.
    pub(crate) fn name(self) -> &'static str {
        match self {
            MadeFile::Robots => "robots.txt",
            MadeFile::Sitemap => "sitemap.xml",
            MadeFile::Feed => "feed",
            MadeFile::TocStyle => toc::STYLE,
        }
    }

    pub(crate) fn content_type(self) -> &'static str {
        match self {
            MadeFile::Robots => "text/plain; charset=utf-8",
            MadeFile::Sitemap => "application/xml; charset=utf-8",
            MadeFile::Feed => "application/rss+xml; charset=utf-8",
            MadeFile::TocStyle => "text/css; charset=utf-8",
        }
    }

    pub(crate) fn named(name: &str) -> Option<MadeFile> {
        MadeFile::ALL.into_iter().find(|file| file.name() == name)
    }
}

/// Why the work of a plugin is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Because {
    /// It is in `plugins/`, and Pico would run it.
    Folder,
    /// The setting `alola_plugins` names it.
    Setting,
}

/// All plugins whose work Alola can do, and why it does so on this site. `None` is off.
pub fn plugins(root: &Path, cfg: &Config) -> Vec<(&'static str, Option<Because>)> {
    let in_folder = StandIns::of_plugins(root, &cfg.raw);
    let all = StandIns::of(root, cfg, &mut Vec::new());
    let because = |name: &str| match (in_folder.has(name), all.has(name)) {
        (true, _) => Some(Because::Folder),
        (_, true) => Some(Because::Setting),
        _ => None,
    };
    let names = ALL.into_iter().chain(OWN);
    names.map(|name| (name, because(name))).collect()
}

/// The plugins that the site has and whose work Alola doesn't do, also those which are
/// switched off. Without PicoDeprecated, as old themes work without it.
pub fn unknown_plugins(root: &Path) -> Vec<String> {
    let mut names = installed(root);
    names.extend(composer_plugins(root));
    names.retain(|name| !is_known(name) && name != "PicoDeprecated");
    names.sort();
    names.dedup();
    names
}

/// Whether Alola knows what this plugin does, and does it.
pub(crate) fn is_known(plugin: &str) -> bool {
    ALL.contains(&plugin)
}

/// Whether this is the name of one, or a setting that one has under another name.
pub(crate) fn has_setting(name: &str) -> bool {
    let plugin = name.strip_suffix(".enabled").unwrap_or(name);
    is_known(plugin)
        || OWN.contains(&plugin)
        || name.starts_with(pagination::PREFIX)
        || [
            search::EXCLUDES,
            EXCERPT_LENGTH,
            images::FOLDER,
            toc::HEADER.0,
        ]
        .contains(&name)
}

/// What the plugins that a site has give to its pages and templates.
#[derive(Debug, Default)]
pub(crate) struct Extras {
    pub(crate) categories: Option<Categories>,
    /// How many words the excerpt of a page has.
    pub(crate) excerpt: Option<usize>,
    /// Whether each page has its HTML.
    pub(crate) has_contents: bool,
    pub(crate) pagination: Option<Pagination>,
    /// How many minutes it takes to read each page.
    pub(crate) minutes: Option<Vec<usize>>,
    pub(crate) nested: Option<Arc<menu::List>>,
    pub(crate) old_menu: Option<OldMenu>,
    pub(crate) related: Option<Related>,
    pub(crate) search: Option<Search>,
    pub(crate) tags: Option<Tags>,
    pub(crate) toc: Option<Toc>,
    /// The places of pages by the addresses that PicoFilePrefixes gives them.
    pub(crate) short: HashMap<String, usize>,
}

/// How many words people read in a minute.
const WORDS_A_MINUTE: usize = 200;

/// How long it takes to read a page, from the words of its file.
fn minutes(page: &Page) -> usize {
    let words = page.text().unwrap_or("").split_whitespace();
    // Signs of Markdown such as `#` are none.
    let words = words.filter(|word| word.contains(char::is_alphanumeric));
    words.count().div_ceil(WORDS_A_MINUTE).max(1)
}

/// The plugins that a site has or asks for.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct StandIns(Vec<&'static str>);

impl StandIns {
    /// Those in `plugins/` which Pico would run.
    pub(crate) fn of_plugins(root: &Path, settings: &Value) -> StandIns {
        // All of them are for older versions, and this one runs those.
        if is_off("PicoDeprecated", settings) {
            return StandIns::default();
        }
        let mut there = installed(root);
        there.extend(composer_plugins(root));
        let is_on = |name: &&str| {
            let is_enabled = is_truthy(&settings[format!("{name}.enabled")])
                || is_truthy(&settings[name]["enabled"]);
            !is_off(name, settings) && (!ASLEEP.contains(name) || is_enabled)
        };
        let there = ALL
            .into_iter()
            .filter(|name| there.iter().any(|t| t == name));
        StandIns(there.filter(is_on).collect())
    }

    /// These, and those that the setting names.
    pub(crate) fn of(root: &Path, cfg: &Config, warnings: &mut Vec<String>) -> StandIns {
        let mut found = StandIns::of_plugins(root, &cfg.raw);
        let asked = match &cfg.alola_plugins {
            Value::Null => Vec::new(),
            Value::Array(names) => names.iter().map(php::to_text).collect(),
            name => vec![php::to_text(name)],
        };
        for name in asked {
            let Some(name) = name else {
                warnings.push(format!(
                    "setting \"{SETTING}\": it must be a list of names, such as [{ROBOTS}, {RSS}]"
                ));
                continue;
            };
            match ALL.into_iter().chain(OWN).find(|known| *known == name) {
                Some(known) if is_off(known, &cfg.raw) => {}
                Some(known) if found.has(known) => {}
                Some(known) => found.0.push(known),
                None => warnings.push(format!(
                    "setting \"{SETTING}\": Alola has no plugin \"{name}\" (hint: it can be {})",
                    [&ALL[..], &OWN].concat().join(", ")
                )),
            }
        }
        for name in OWN {
            let is_set =
                is_truthy(&cfg.raw[name]) || is_truthy(&cfg.raw[format!("{name}.enabled")]);
            if is_set && !found.has(name) && !is_off(name, &cfg.raw) {
                warnings.push(format!(
                    "setting \"{name}\" has no effect (hint: `{SETTING}: [{name}]` switches it on)"
                ));
            }
        }
        let there = installed(root);
        for name in ALL {
            let is_set = is_truthy(&cfg.raw[format!("{name}.enabled")])
                || is_truthy(&cfg.raw[name]) && !is_off(name, &cfg.raw);
            if is_set && !found.has(name) && !there.iter().any(|there| there == name) {
                warnings.push(format!(
                    "setting \"{name}\" has no effect, as this plugin isn't in plugins/ (hint: with \
                     `{SETTING}: [{name}]`, Alola does what the plugin does)"
                ));
            }
        }
        found.0.sort_unstable();
        found
    }

    pub(crate) fn has(&self, plugin: &str) -> bool {
        self.0.contains(&plugin)
    }

    /// The headers of pages that belong to them, and what templates call them.
    pub(crate) fn headers(&self) -> Vec<(&'static str, &'static str)> {
        let mut headers = Vec::new();
        if self.has(ROBOTS) {
            headers.push(("Sitemap", "sitemap"));
        }
        if self.has(TAGS) {
            headers.extend(tags::HEADERS);
        } else if self.has(RELATED_POSTS) {
            headers.push(tags::HEADERS[0]);
        }
        if self.has(CATEGORIES) {
            headers.extend(categories::HEADERS);
        }
        if self.has(TOC) {
            headers.push(toc::HEADER);
        }
        if self.has(REDIRECTS) {
            headers.push(redirects::HEADER);
        }
        headers
    }

    /// Gives pages other addresses.
    pub(crate) fn change_addresses(&self, cfg: &Config, pages: &mut [Page]) {
        if self.has(FILE_PREFIXES) {
            prefixes::shorten(pages, &cfg.raw[FILE_PREFIXES]);
        }
    }

    pub(crate) fn extras(&self, cfg: &Config, pages: &[Page]) -> Extras {
        let length = php::to_text(&cfg.raw[EXCERPT_LENGTH]);
        let length = length.and_then(|length| length.trim().parse().ok());
        Extras {
            categories: self.has(CATEGORIES).then(|| categories::of_pages(pages)),
            excerpt: self.has(EXCERPT).then_some(length.unwrap_or(50)),
            // The other one needs it.
            has_contents: self.has(CONTENT) || self.has(EXCERPT),
            pagination: self
                .has(PAGINATION)
                .then(|| Pagination::new(&cfg.raw, pages)),
            minutes: self
                .has(READING_TIME)
                .then(|| pages.iter().map(minutes).collect()),
            nested: self
                .has(PAGES_LIST)
                .then(|| Arc::new(menu::nested(pages, |_| true))),
            old_menu: self
                .has(OLD_MENU)
                .then(|| OldMenu::new(&cfg.raw[OLD_MENU], pages)),
            related: self
                .has(RELATED_POSTS)
                .then(|| Related::new(&cfg.raw[RELATED_POSTS], pages)),
            search: self
                .has(SEARCH)
                .then(|| Search::new(&cfg.raw, &cfg.raw[SEARCH])),
            tags: self.has(TAGS).then(|| Tags::new(pages)),
            toc: self.has(TOC).then(|| Toc::new(&cfg.raw)),
            short: prefixes::places(pages),
        }
    }

    pub(crate) fn names(&self) -> Vec<String> {
        self.0.iter().map(ToString::to_string).collect()
    }

    pub(crate) fn makes(&self, file: MadeFile) -> bool {
        match file {
            MadeFile::Robots => self.has(ROBOTS),
            MadeFile::Sitemap => self.has(ROBOTS) || self.has(XML_SITEMAP),
            MadeFile::Feed => self.has(RSS),
            MadeFile::TocStyle => self.has(TOC),
        }
    }

    pub(crate) fn files(&self) -> impl Iterator<Item = MadeFile> {
        let all = MadeFile::ALL.into_iter();
        all.filter(|file| self.makes(*file))
    }

    /// About templates of the theme that would take the place of the plugin's.
    pub(crate) fn unused_templates(
        &self,
        theme: &str,
        is_there: impl Fn(&str) -> bool,
    ) -> Vec<String> {
        // The other sitemap comes first, and has no template.
        let names = [
            ("robots.twig", true),
            ("sitemap.twig", !self.has(XML_SITEMAP)),
        ];
        let names = names
            .into_iter()
            .filter(|(name, counts)| *counts && self.has(ROBOTS) && is_there(name));
        names
            .map(|(name, _)| {
                format!(
                    "themes/{theme}/{name}: Alola doesn't use this for {}, and Pico's plugin \
                     {ROBOTS} does. So what it adds is missing",
                    match name {
                        "robots.twig" => "robots.txt",
                        _ => "sitemap.xml",
                    }
                )
            })
            .collect()
    }
}
