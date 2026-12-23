//! The list of pages, as Pico's `readPages` and `sortPages` build it.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::{Map, Value};

use super::front_matter::{Counted, PAGE_LIMIT, parse_counted, split, unix_time};
use super::{ContentError, ContentTree, MetaOptions, PageFile};
use crate::config::{Config, is_truthy};
use crate::date::{self, Basis};
use crate::php;

/// What PHP's `rawurlencode` encodes.
pub(crate) const URL_ENCODED: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

/// A page of the site.
#[derive(Debug)]
pub struct Page {
    /// The path under the content folder without the extension.
    pub id: String,
    /// What its URL is made of. It is the `id`, unless a plugin gives it a shorter one.
    pub(crate) address: String,
    pub url: String,
    /// Empty if the page gives none. This, `hidden` and `time` are what other
    /// pages see. `filled` says where the page itself has more.
    pub title: String,
    /// If the page has an error, every known header is here but empty.
    pub meta: Map<String, Value>,
    /// The whole file, front matter included, as in Pico. Empty if the file
    /// could not be read as text.
    pub raw_content: String,
    pub hidden: bool,
    /// The page's date in Unix time, if it has one.
    pub time: Option<i64>,
    /// Why the page can't be shown. Other pages are not affected.
    pub error: Option<ContentError>,
    /// Things that are wrong but don't stop the page, each naming the file
    /// and line.
    pub warnings: Vec<String>,
    /// Keys of `meta` which are empty in Pico's list of pages, but for the page
    /// being shown. It is a flaw of Pico's plugin for old themes.
    pub(crate) filled: Vec<String>,
    /// Whether names are there in lower case as well.
    pub(crate) lower_names: bool,
    /// Whether the date moves with the clock.
    pub(crate) basis: Basis,
    pub(crate) counted: Counted,
    /// Where the text after the front matter starts in `raw_content`.
    body_start: usize,
}

impl Page {
    /// Whether nobody can get the page, as its name or that of a folder starts with `_`.
    pub(crate) fn is_draft(&self) -> bool {
        self.id.split('/').any(|name| name.starts_with('_'))
    }

    /// The page without its front matter. Empty if the page has an error.
    pub fn body(&self) -> &str {
        &self.raw_content[self.body_start..]
    }

    /// The front matter with the lines around it.
    pub(crate) fn header(&self) -> &str {
        &self.raw_content[..self.body_start]
    }

    /// The page's date in Unix time, by the clock of the site. Pico takes a date
    /// without quotes for UTC, whatever the site's time zone is. Never too early: where
    /// the header doesn't show how the date is written, it is the later of the two.
    /// `Err` if there is a date that can't be read.
    pub(crate) fn local_time(&self, zone: &TimeZone, now: Timestamp) -> Result<Option<i64>, ()> {
        let given = |name: &str| self.meta.get(name).filter(|value| is_truthy(value));
        let Some(time) = given("time").and_then(unix_time) else {
            let date = given("date").and_then(php::to_text);
            // Pico takes the time 0 for none.
            let found = date.and_then(|date| date::strtotime(&date, zone, now));
            return match (found, given("date").or(given("time"))) {
                (Some(found), _) => Ok(Some(found.seconds)),
                // To Pico, a day that the calendar doesn't have is no date at all.
                (None, None) => {
                    let is_lost = |warning: &String| warning.contains("cannot read the date");
                    let is_lost = self.warnings.iter().any(is_lost);
                    if is_lost { Err(()) } else { Ok(None) }
                }
                (None, Some(_)) => Err(()),
            };
        };
        if self.basis != Basis::Fixed {
            // The comma in `7 July, 2099` makes PHP take the year for a time of day.
            let date = given("date").and_then(php::to_text).unwrap_or_default();
            let meant = date::strtotime(&date.replace(',', " "), zone, now);
            let meant = meant.filter(|found| found.basis == Basis::Fixed);
            return Ok(Some(meant.map_or(time, |found| found.seconds.max(time))));
        }
        let read = |text: &str, zone: &TimeZone| Some(date::strtotime(text, zone, now)?.seconds);
        let block = split(&self.raw_content).0.unwrap_or("");
        // What is indented belongs to another header.
        let written = block.lines().filter_map(|line| {
            let (name, value) = line.split_once(':')?;
            let is_date = ["date", "time"]
                .iter()
                .any(|own| name.eq_ignore_ascii_case(own));
            let value = value.split(" #").next()?.trim();
            if !is_date {
                None
            } else if date::is_yaml_timestamp(value) {
                let is_it = read(value, &TimeZone::UTC) == Some(time);
                read(value, zone).filter(|_| is_it)
            } else {
                let text = value.trim_matches(['"', '\'']);
                let is_it = text.parse() == Ok(time) || read(text, zone) == Some(time);
                is_it.then_some(time)
            }
        });
        let unclear = || {
            let clock = Timestamp::from_second(time).ok()?;
            let local = zone.to_timestamp(TimeZone::UTC.to_datetime(clock)).ok()?;
            Some(time.max(local.as_second()))
        };
        Ok(Some(written.max().or_else(unclear).unwrap_or(time)))
    }

    /// How many lines of the file come before `text`.
    pub(crate) fn lines_before_text(&self) -> usize {
        let start = self.raw_content.len() - self.text().map_or(0, str::len);
        self.raw_content[..start].matches('\n').count()
    }

    /// The text after the front matter, also if that can't be read. Pico shows
    /// it in other pages. `None` if the file itself can't be read.
    pub(crate) fn text(&self) -> Option<&str> {
        match self.error {
            Some(
                ContentError::Read { .. }
                | ContentError::TooLarge { .. }
                | ContentError::NotUtf8 { .. },
            ) => None,
            Some(_) => Some(split(&self.raw_content).1),
            None => Some(self.body()),
        }
    }

    fn empty(id: &str, url: String) -> Page {
        Page {
            id: id.to_owned(),
            address: id.to_owned(),
            url,
            title: String::new(),
            meta: Map::new(),
            raw_content: String::new(),
            hidden: false,
            time: None,
            error: None,
            warnings: Vec::new(),
            filled: Vec::new(),
            lower_names: false,
            basis: Basis::Fixed,
            counted: Counted::default(),
            body_start: 0,
        }
    }

    /// A page which isn't a file.
    pub(crate) fn built_in(id: &str, raw: &str, opts: &MetaOptions) -> Result<Page, ContentError> {
        let mut page = Page::empty(id, String::new());
        let parsed = parse_counted(raw, Path::new(id), opts, &mut page.counted)?;
        page.raw_content = raw.to_owned();
        page.body_start = raw.len() - parsed.body.len();
        page.meta = parsed.meta;
        Ok(page)
    }

    pub(crate) fn read(file: &PageFile, url: String, opts: &MetaOptions) -> Page {
        let mut page = Page::empty(&file.id, url);
        page.lower_names = opts.lower_names;
        let parsed = read_text(&file.path).and_then(|raw| {
            page.raw_content = raw;
            parse_counted(&page.raw_content, &file.path, opts, &mut page.counted)
        });
        match parsed {
            Ok(parsed) => {
                // The body is always the end of the file.
                page.body_start = page.raw_content.len() - parsed.body.len();
                page.meta = parsed.meta;
                page.filled = parsed.filled;
                page.warnings = parsed.warnings;
                page.basis = parsed.basis;
            }
            Err(error) => {
                page.body_start = page.raw_content.len();
                let headers = opts.headers.iter();
                page.meta = headers.map(|(_, key)| (key.clone(), "".into())).collect();
                page.error = Some(error);
            }
        }
        let title = page.listed("title").and_then(php::to_text);
        let hidden = page.listed("hidden").is_some_and(is_truthy)
            || page.id.split('/').any(|name| name.starts_with('_'));
        // As in PHP, a time of 0 counts as none.
        let time = page.listed("time").and_then(unix_time);
        page.title = title.unwrap_or_default();
        page.hidden = hidden;
        page.time = time.filter(|&time| time != 0);
        page
    }

    /// What Pico's list of pages has for a header, unless the page itself is
    /// being shown.
    fn listed(&self, key: &str) -> Option<&Value> {
        self.meta.get(key).filter(|_| !self.is_filled(key))
    }

    pub(crate) fn is_filled(&self, key: &str) -> bool {
        self.filled.iter().any(|filled| filled == key)
    }
}

fn read_text(path: &Path) -> Result<String, ContentError> {
    let cannot_read = |source| ContentError::Read {
        file: path.into(),
        source,
    };
    let too_large = |size| ContentError::TooLarge {
        file: path.into(),
        size,
    };
    // Opening a named pipe would never end.
    if !path.metadata().map_err(cannot_read)?.is_file() {
        return Err(cannot_read(io::Error::other("this is not a file")));
    }
    let file = File::open(path).map_err(cannot_read)?;
    let size = file.metadata().map_err(cannot_read)?.len();
    if size > PAGE_LIMIT {
        return Err(too_large(size));
    }
    // The file may be growing, so the limit counts here as well.
    let mut bytes = Vec::with_capacity(size as usize);
    let read = file.take(PAGE_LIMIT + 1).read_to_end(&mut bytes);
    read.map_err(cannot_read)?;
    if bytes.len() as u64 > PAGE_LIMIT {
        return Err(too_large(bytes.len() as u64));
    }
    String::from_utf8(bytes).map_err(|e| {
        let good = &e.as_bytes()[..e.utf8_error().valid_up_to()];
        ContentError::NotUtf8 {
            file: path.into(),
            line: good.iter().filter(|&&b| b == b'\n').count() + 1,
        }
    })
}

/// Reads every page and puts them in the order the site asks for.
///
/// Leaves out `404` pages, and `x` if there is an `x/index`, because its URL
/// leads to the index. `opts` should have the site's date settings.
pub fn build_pages(
    tree: &ContentTree,
    cfg: &Config,
    base_url: &str,
    opts: &MetaOptions,
) -> Vec<Page> {
    let rewrite = cfg.rewrite_url.unwrap_or(true);
    let ids: HashSet<&str> = tree.files.iter().map(|file| file.id.as_str()).collect();
    let is_listed = |id: &str| {
        id.rsplit('/').next() != Some("404") && !ids.contains(format!("{id}/index").as_str())
    };
    let mut pages: Vec<Page> = tree
        .files
        .iter()
        .filter(|file| is_listed(&file.id))
        .map(|file| Page::read(file, page_url(&file.id, base_url, rewrite), opts))
        .collect();
    sort_pages(&mut pages, cfg);
    pages
}

/// The URL of the page called `id`. `base_url` ends with `/`.
///
/// Without `rewrite` the page is named in the query, as in `/?sub%2Fpage`.
pub fn page_url(id: &str, base_url: &str, rewrite: bool) -> String {
    let id = without_index(id);
    // Pico tests this with PHP's idea of true, so a page called `0` gets the
    // URL of the home page.
    if id.is_empty() || id == "0" {
        return base_url.to_owned();
    }
    encoded_url(id, base_url, rewrite)
}

/// The URL for `id` just as it is.
pub(crate) fn encoded_url(id: &str, base_url: &str, rewrite: bool) -> String {
    if !rewrite {
        return format!("{base_url}?{}", utf8_percent_encode(id, URL_ENCODED));
    }
    let segments: Vec<String> = id
        .split('/')
        .map(|name| utf8_percent_encode(name, URL_ENCODED).to_string())
        .collect();
    format!("{base_url}{}", segments.join("/"))
}

/// The folder an index page stands for, empty for the root. Other ids are
/// returned as they are.
pub(crate) fn without_index(id: &str) -> &str {
    match id.strip_suffix("index") {
        Some("") => "",
        Some(folder) => folder.strip_suffix('/').unwrap_or(id),
        None => id,
    }
}

/// Any other `pages_order_by` than these three leaves the pages as found.
fn sort_pages(pages: &mut [Page], cfg: &Config) {
    let compare: &dyn Fn(&Page, &Page) -> Ordering =
        match cfg.pages_order_by.to_lowercase().as_str() {
            "alpha" => &by_name,
            "date" => &by_date,
            "meta" => &|a, b| by_meta(a, b, cfg.pages_order_by_meta.as_deref().unwrap_or("")),
            _ => return,
        };
    let descending = cfg.pages_order.eq_ignore_ascii_case("desc");
    pages.sort_by(|a, b| {
        let order = compare(a, b);
        if descending { order.reverse() } else { order }
    });
}

/// Hidden pages last, then by id. An index sorts as its folder.
fn by_name(a: &Page, b: &Page) -> Ordering {
    fn key(page: &Page) -> (bool, &str) {
        let name = match without_index(&page.id) {
            "" => ".",
            name => name,
        };
        (page.hidden, name)
    }
    key(a).cmp(&key(b))
}

/// Hidden pages last. Of the others, those without a date come first.
fn by_date(a: &Page, b: &Page) -> Ordering {
    let key = |page: &Page| (page.hidden, page.time);
    key(a).cmp(&key(b)).then_with(|| by_name(a, b))
}

/// By one meta value, whether hidden or not. Pages without it come last.
fn by_meta(a: &Page, b: &Page, name: &str) -> Ordering {
    let value = |meta| Map::get(meta, name).filter(|v| !v.is_null());
    let order = match (value(&a.meta), value(&b.meta)) {
        (Some(a), Some(b)) => php::compare(a, b),
        (a, b) => a.is_none().cmp(&b.is_none()),
    };
    order.then_with(|| by_name(a, b))
}
