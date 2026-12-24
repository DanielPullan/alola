//! What the helpers need to know about the site and the request.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use minijinja::Error;
use minijinja::value::{Value, ValueKind};
use serde_json::{Map, Value as Json};

use super::filter_var;
use super::page_tree::PageTree;
use super::pico_api::{PICO_VERSION, PageObject, Pages, REQUEST, RequestObject};
use super::twig_api::value::{array, check_length, from_json, text_key};
use crate::config::{Config, is_truthy};
use crate::content::{
    Converter, Doubt, Html, MarkdownOptions, Page, PlaceholderCtx, Refused, page_url, substitute,
};
use crate::htaccess::{Access, Top};
use crate::php::to_text;
use crate::real_path::shown;
use crate::site::verdict;
use crate::stand_ins::search::Wanted;
use crate::stand_ins::{Extras, tags};

/// In the warning about a list or map which a template prints.
pub(crate) const PRINTS_ARRAY: &str = "is printed here, which shows the word `Array`";

/// Where a folder is on the web.
#[derive(Debug)]
enum Place {
    Fixed(String),
    /// Under the base URL.
    Under(String),
}

impl Place {
    /// `setting` is one of Pico's `…_url` settings.
    fn new(setting: &Json, folder: String) -> Place {
        let url = match to_text(setting) {
            Some(url) if is_truthy(setting) => url,
            _ => return Place::Under(folder),
        };
        let scheme = url.split_once("://").map_or("", |(scheme, _)| scheme);
        let has_scheme = scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
        let url = format!("{}/", url.trim_end_matches('/'));
        if url.starts_with('/') || has_scheme {
            Place::Fixed(url)
        } else {
            Place::Under(url)
        }
    }

    fn url(&self, base_url: &str) -> String {
        match self {
            Place::Fixed(url) => url.clone(),
            Place::Under(folder) => format!("{base_url}{folder}"),
        }
    }
}

/// What the helpers need to know about a site. It is the same for every
/// request.
#[derive(Debug)]
pub(crate) struct SiteData {
    pub(crate) pages: Arc<Vec<Page>>,
    /// The front matter of each page as a template value.
    pub(super) metas: Vec<Value>,
    /// The whole text of each page, once a theme has asked for it.
    pub(super) raw_contents: Vec<OnceLock<Value>>,
    by_id: HashMap<String, usize>,
    /// The page before and after each page.
    siblings: Vec<(Option<usize>, Option<usize>)>,
    pub(super) tree: PageTree,
    config: Json,
    config_items: Vec<(Value, Value)>,
    markdown: MarkdownOptions,
    /// The ids of pages with a warning for their Markdown when the site was read.
    doubtful: HashSet<String>,
    /// The content folder as it is named in messages, with a `/`.
    content_name: String,
    content_dir: PathBuf,
    content_ext: String,
    site_title: String,
    theme: String,
    timezone: String,
    plugins: Place,
    themes: Place,
    assets: Place,
    pub(super) rewrite: bool,
    pub(crate) extras: Extras,
}

impl SiteData {
    pub(crate) fn new(
        cfg: &Config,
        pages: Arc<Vec<Page>>,
        content_name: String,
        assets_folder: String,
        doubtful: HashSet<String>,
        extras: Extras,
    ) -> SiteData {
        let config_items = match &cfg.raw {
            Json::Object(map) => map
                .iter()
                .map(|(name, value)| (text_key(name), from_json(value)))
                .collect(),
            _ => Vec::new(),
        };
        let place = |name: &str, folder| Place::new(&cfg.raw[name], folder);
        SiteData {
            metas: pages.iter().map(meta_value).collect(),
            raw_contents: pages.iter().map(|_| OnceLock::new()).collect(),
            by_id: pages
                .iter()
                .enumerate()
                .map(|(at, page)| (page.id.clone(), at))
                .collect(),
            siblings: siblings(&pages, &cfg.raw),
            tree: PageTree::new(pages.iter().map(|page| page.id.as_str())),
            config: cfg.raw.clone(),
            config_items,
            markdown: MarkdownOptions::from_config(cfg),
            doubtful,
            content_name,
            content_dir: cfg.content_dir.clone(),
            content_ext: cfg.content_ext.clone(),
            site_title: cfg.site_title.clone(),
            theme: cfg.theme.clone(),
            timezone: cfg.timezone.clone(),
            plugins: place("plugins_url", "plugins/".into()),
            themes: place("themes_url", "themes/".into()),
            assets: place("assets_url", assets_folder),
            rewrite: cfg.rewrite_url.unwrap_or(true),
            extras,
            pages,
        }
    }

    pub(crate) fn find(&self, id: &str) -> Option<usize> {
        self.by_id.get(id).copied()
    }

    /// The front matter of a page, for that page itself.
    pub(crate) fn shown_meta(&self, at: usize) -> Value {
        match self.extras.tags {
            Some(_) => self.meta_of(&self.pages[at]),
            None => self.metas[at].clone(),
        }
    }

    /// The same for one that may not be among the pages.
    pub(crate) fn meta_of(&self, page: &Page) -> Value {
        match self.extras.tags {
            Some(_) => with_error(page, &tags::shown(&page.meta)),
            None => meta_value(page),
        }
    }

    pub(crate) fn siblings(&self, at: usize) -> (Option<usize>, Option<usize>) {
        self.siblings[at]
    }

    /// The URLs of the theme's folder and of the assets. Those under the base
    /// URL are given without it.
    pub(crate) fn static_urls(&self) -> (String, String) {
        let theme = format!("{}{}", self.themes.url(""), self.theme);
        (theme, self.assets.url(""))
    }

    /// The file of a page as messages name it.
    pub(crate) fn file_name(&self, id: &str) -> String {
        format!("{}{id}{}", self.content_name, self.content_ext)
    }

    /// Why a page is broken, without the path to the site.
    pub(crate) fn error_text(&self, page: &Page) -> Option<String> {
        let error = page.error.as_ref()?.to_string();
        let file = self
            .content_dir
            .join(format!("{}{}", page.id, self.content_ext));
        Some(match error.strip_prefix(&*shown(&file)) {
            Some(rest) => format!("{}{rest}", self.file_name(&page.id)),
            None => error,
        })
    }
}

/// Front matter as Pico gives it to themes.
fn meta_value(page: &Page) -> Value {
    with_error(page, &page.meta)
}

/// The same for this front matter of the page.
fn with_error(page: &Page, meta: &Map<String, Json>) -> Value {
    let error = page.error.as_ref().map(|error| {
        let error = error.to_string();
        // Only what follows the path, which visitors needn't know.
        let after = error.split_once(": ").map_or("", |(_, msg)| msg);
        let name = "YAML_ParseError";
        let lower = page.lower_names.then(|| name.to_lowercase());
        let names = [Some(name.to_owned()), lower].into_iter().flatten();
        names.map(move |name| (name.into(), after.into())).collect()
    });
    let error: Vec<(Value, Value)> = error.unwrap_or_default();
    let items = meta
        .iter()
        .map(|(name, value)| (text_key(name), from_json(value)));
    array(items.chain(error).collect())
}

/// Hidden pages have no neighbours. Pico looks at `order_by` and `order`
/// here, which aren't its own settings `pages_order_by` and `pages_order`.
fn siblings(pages: &[Page], config: &Json) -> Vec<(Option<usize>, Option<usize>)> {
    let mut siblings = vec![(None, None); pages.len()];
    let mut before: Option<usize> = None;
    for (at, _) in pages.iter().enumerate().filter(|(_, page)| !page.hidden) {
        if let Some(before) = before {
            siblings[at].0 = Some(before);
            siblings[before].1 = Some(at);
        }
        before = Some(at);
    }
    if config["order_by"] == "date" && config["order"] == "desc" {
        for (before, after) in &mut siblings {
            std::mem::swap(before, after);
        }
    }
    siblings
}

/// Where a text of Markdown comes from.
pub(super) enum Source<'a> {
    Page(&'a Page),
    /// What messages call it.
    Filter(&'a str),
}

/// What the helpers need to know about one request.
#[derive(Debug)]
pub(crate) struct Request {
    pub(crate) site: Arc<SiteData>,
    /// Ends with `/`, like the other three.
    pub(crate) base_url: String,
    plugins_url: String,
    themes_url: String,
    assets_url: String,
    theme_url: String,
    /// The settings with this request's URLs. Only few pages need them.
    config: OnceLock<Json>,
    /// Parameters of the URL. Lists have no value here.
    pub(crate) query: HashMap<String, Option<String>>,
    /// The page being shown.
    pub(super) current: Option<usize>,
    /// What the visitor looks for with the plugin PicoSearch.
    pub(crate) wanted: Option<Wanted>,
    /// The site's `.htaccess`, if a search has to leave out what it closes.
    pub(crate) rules: Option<Arc<Top>>,
    /// The HTML of each page that was asked for.
    pub(super) contents: Vec<OnceLock<Arc<str>>>,
    /// It goes on from one text to the next, as in Pico: the page's own text comes
    /// first, and then those of the filters.
    converter: Mutex<Converter>,
    warnings: Mutex<Vec<String>>,
    /// Whether a template asked for a parameter of the URL.
    reads_query: AtomicBool,
}

impl Request {
    pub(crate) fn new(
        site: Arc<SiteData>,
        base_url: String,
        query: &str,
        current: Option<usize>,
    ) -> Request {
        let themes_url = site.themes.url(&base_url);
        Request {
            plugins_url: site.plugins.url(&base_url),
            assets_url: site.assets.url(&base_url),
            theme_url: format!("{themes_url}{}", site.theme),
            themes_url,
            config: OnceLock::new(),
            query: filter_var::parse_query(query),
            current,
            wanted: None,
            rules: None,
            contents: site.pages.iter().map(|_| OnceLock::new()).collect(),
            converter: Mutex::new(Converter::new(&site.markdown)),
            warnings: Mutex::default(),
            reads_query: AtomicBool::new(false),
            base_url,
            site,
        }
    }

    /// How well a page fits what the visitor looks for. 0 if it doesn't, or if visitors
    /// can't have it.
    pub(super) fn search_rank(&self, page: &Page) -> f64 {
        let (Some(search), Some(wanted)) = (&self.site.extras.search, &self.wanted) else {
            return 0.0;
        };
        if !search.may_find(page, wanted) {
            return 0.0;
        }
        let rank = search.rank(page, wanted);
        // Last, as it reads the `.htaccess` of each folder on the way.
        let is_closed =
            |rules: &Arc<Top>| rank > 0.0 && verdict(rules, page).access == Access::Closed;
        match self.rules.as_ref().is_some_and(is_closed) {
            true => 0.0,
            false => rank,
        }
    }

    pub(crate) fn timezone(&self) -> &str {
        &self.site.timezone
    }

    fn warnings(&self) -> MutexGuard<'_, Vec<String>> {
        self.warnings.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Says once that a template prints a list or map, as it is seldom meant.
    pub(crate) fn warn_of_array(&self, template: &str, value: &Value) {
        let names: Vec<_> = match value.kind() {
            ValueKind::Map => value.try_iter().into_iter().flatten().take(4).collect(),
            _ => Vec::new(),
        };
        let names: Vec<_> = names.iter().filter_map(Value::as_str).collect();
        let what = match names.as_slice() {
            [] => "a list".to_owned(),
            names => format!("a map (with {})", names.join(", ")),
        };
        let warning = format!(
            "{template}: {what} {PRINTS_ARRAY}, as in Pico; print one of its values, or use `join`"
        );
        let mut warnings = self.warnings();
        if !warnings.contains(&warning) {
            warnings.push(warning);
        }
    }

    pub(crate) fn warn(&self, warning: String) {
        self.warnings().push(warning);
    }

    pub(crate) fn take_warnings(&self) -> Vec<String> {
        std::mem::take(&mut self.warnings())
    }

    pub(super) fn note_query(&self) {
        self.reads_query.store(true, Ordering::Relaxed);
    }

    pub(crate) fn reads_query(&self) -> bool {
        self.reads_query.load(Ordering::Relaxed)
    }

    /// The settings which Pico works out for each request.
    fn worked_out(&self) -> [(&'static str, &str); 4] {
        [
            ("base_url", &self.base_url),
            ("plugins_url", &self.plugins_url),
            ("themes_url", &self.themes_url),
            ("assets_url", &self.assets_url),
        ]
    }

    fn config_json(&self) -> &Json {
        self.config.get_or_init(|| {
            let mut config = self.site.config.clone();
            for (name, url) in self.worked_out() {
                config[name] = url.into();
            }
            config
        })
    }

    /// How many names are looked for in `body` to replace placeholders. Values
    /// can hold placeholders for settings too.
    pub(super) fn names_in(&self, body: &str, meta: &Map<String, Json>) -> usize {
        let has_meta = body.contains("%meta.");
        let settings = if has_meta || body.contains("%config.") || body.contains("%site_title%") {
            self.site.config_items.len()
        } else {
            0
        };
        settings + if has_meta { meta.len() } else { 0 }
    }

    /// Replaces placeholders, those of `page_id` too if the text is of a page.
    /// `name` says where, for the warnings.
    pub(crate) fn fill(
        &self,
        body: &str,
        meta: &Map<String, Json>,
        page_id: Option<&str>,
        name: &str,
    ) -> String {
        // Working out the settings takes time, and few pages use them.
        let config = if body.contains('%') {
            self.config_json()
        } else {
            &Json::Null
        };
        let (text, warning) = substitute(
            body,
            &PlaceholderCtx {
                base_url: &self.base_url,
                rewrite: self.site.rewrite,
                plugins_url: &self.plugins_url,
                themes_url: &self.themes_url,
                theme_url: &self.theme_url,
                assets_url: &self.assets_url,
                site_title: &self.site.site_title,
                page_id,
                meta,
                config,
                version: PICO_VERSION,
            },
        );
        if let Some(warning) = warning {
            self.warnings().push(format!("{name}: {warning}"));
        }
        text
    }

    /// The HTML of a page of the site.
    pub(crate) fn content(&self, at: usize) -> Result<Arc<str>, String> {
        let page = &self.site.pages[at];
        if let Some(html) = self.contents[at].get() {
            return Ok(html.clone());
        }
        let Some(body) = page.text() else {
            return Err(self.site.error_text(page).unwrap_or_default());
        };
        let html = self.html(body, page)?;
        Ok(self.keep_content(at, html))
    }

    /// Makes this the HTML of a page, unless it already has one.
    pub(super) fn keep_content(&self, at: usize, html: Arc<str>) -> Arc<str> {
        self.contents[at].get_or_init(|| html).clone()
    }

    /// The HTML for `body`, a text of `page`.
    pub(crate) fn html(&self, body: &str, page: &Page) -> Result<Arc<str>, String> {
        let text = self.fill(
            body,
            &page.meta,
            Some(&page.id),
            &self.site.file_name(&page.id),
        );
        Ok(self.convert(&text, &Source::Page(page), false)?.html.into())
    }

    /// The HTML for a text without placeholders, or the reason with its place.
    pub(super) fn convert(
        &self,
        text: &str,
        source: &Source,
        single_line: bool,
    ) -> Result<Html, String> {
        let place = |line: usize| match source {
            Source::Page(page) => {
                let line = page.lines_before_text() + line;
                format!("{}:{line}", self.site.file_name(&page.id))
            }
            Source::Filter(name) => format!("{name}: line {line}"),
        };
        let mut converter = self
            .converter
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let html = converter.html(text, single_line);
        let html = html.map_err(|Refused { line, reason }| format!("{}: {reason}", place(line)))?;
        let is_known = match source {
            Source::Page(page) => self.site.doubtful.contains(&page.id),
            Source::Filter(_) => false,
        };
        if let Some(Doubt { line, reason }) = html.doubt.filter(|_| !is_known) {
            // A loop in a template can bring the same again.
            let warning = format!("{}: {reason}", place(line));
            let mut warnings = self.warnings();
            if !warnings.contains(&warning) {
                warnings.push(warning);
            }
        }
        Ok(html)
    }

    pub(crate) fn page_url(&self, id: &str) -> String {
        page_url(id, &self.base_url, self.site.rewrite)
    }

    /// Pico's `substituteUrl`.
    pub(crate) fn fill_url(&self, url: &str) -> Result<String, Error> {
        let trim = |url: &str| url.trim_end_matches('/').to_owned();
        let query = if self.site.rewrite { "" } else { "?" };
        let mut url = url.to_owned();
        for (name, value) in [
            ("%base_url%?", format!("{}{query}", self.base_url)),
            ("%base_url%", trim(&self.base_url)),
            ("%plugins_url%", trim(&self.plugins_url)),
            ("%themes_url%", trim(&self.themes_url)),
            ("%assets_url%", trim(&self.assets_url)),
            ("%theme_url%", self.theme_url.clone()),
        ] {
            let count = url.matches(name).count();
            if count > 0 {
                check_length(url.len() + count * value.len())?;
                url = url.replace(name, &value);
            }
        }
        Ok(url)
    }

    /// Pico's variables that don't depend on the page.
    pub(crate) fn variables(self: &Arc<Self>) -> Vec<(&'static str, Value)> {
        let urls = self.worked_out();
        let config = self.site.config_items.iter().map(|(name, value)| {
            let url = urls
                .iter()
                .find(|(known, _)| name.as_str() == Some(known))
                .map(|(_, url)| Value::from(*url));
            (name.clone(), url.unwrap_or_else(|| value.clone()))
        });
        let trim = |url: &str| Value::from(url.trim_end_matches('/'));
        vec![
            ("config", array(config.collect())),
            ("base_url", trim(&self.base_url)),
            ("plugins_url", trim(&self.plugins_url)),
            ("themes_url", trim(&self.themes_url)),
            ("assets_url", trim(&self.assets_url)),
            ("theme_url", self.theme_url.as_str().into()),
            ("site_title", from_json(&self.site.config["site_title"])),
            ("pages", self.pages(None)),
            ("version", PICO_VERSION.into()),
            (REQUEST, Value::from_object(RequestObject(self.clone()))),
        ]
    }

    pub(crate) fn pages(self: &Arc<Self>, some: Option<Vec<usize>>) -> Value {
        Value::from_object(Pages {
            request: self.clone(),
            some: some.map(|places| (places.iter().copied().collect(), places)),
        })
    }

    /// A page as a template value, or null.
    pub(crate) fn page(self: &Arc<Self>, at: Option<usize>) -> Value {
        match at {
            Some(at) => Value::from_object(PageObject {
                request: self.clone(),
                at,
            }),
            None => Value::from(()),
        }
    }
}
