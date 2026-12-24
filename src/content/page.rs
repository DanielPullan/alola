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

    /// A date without quotes as it is in the header. Pico writes it by the clock of the
    /// site, which can make another day of it.
    pub(crate) fn written_date(&self) -> Option<&str> {
        let mut lines = split(&self.raw_content).0?.lines();
        lines.find_map(|line| {
            let (name, value) = line.split_once(':')?;
            let value = value.split(" #").next()?.trim();
            (name.eq_ignore_ascii_case("date") && date::is_yaml_timestamp(value)).then_some(value)
        })
    }

    /// The page's date in Unix time, by the clock of the site. Pico takes a date
    /// without quotes for UTC, whatever the site's time zone is. Never too early: where
    /// the header doesn't show how the date is written, it is the later of the two.
    /// `Err` says why nobody can tell what the date is.
    pub(crate) fn local_time(
        &self,
        zone: &TimeZone,
        now: Timestamp,
    ) -> Result<Option<i64>, String> {
        let given = |name: &str| self.meta.get(name).filter(|value| is_truthy(value));
        let lost = || Err("its date can't be read".to_owned());
        let number = |text: &str| Err(format!("its date is only a number ({text})"));
        let date = given("date").and_then(php::to_text);
        let Some(time) = given("time").and_then(unix_time) else {
            // Pico takes the time 0 for none.
            let found = date.and_then(|date| date::strtotime(&date, zone, now));
            if let Some(found) = found {
                return Ok(Some(found.seconds));
            }
            if given("date").or(given("time")).is_some() {
                return lost();
            }
            // To Pico, a day that the calendar doesn't have is no date at all.
            let is_lost = |warning: &String| warning.contains("cannot read the date");
            if self.warnings.iter().any(is_lost) {
                return lost();
            }
            let mut others = self.meta.iter().filter(|(_, value)| is_truthy(value));
            return match others.find(|(name, _)| name.eq_ignore_ascii_case("date")) {
                Some((name, _)) => Err(format!(
                    "its header has `{name}`, and only `Date` counts as its date"
                )),
                None => Ok(None),
            };
        };
        if self.basis != Basis::Fixed {
            let date = date.unwrap_or_default();
            if date.trim().bytes().all(|byte| byte.is_ascii_digit()) {
                return number(date.trim());
            }
            // The comma in `7 July, 2099` makes PHP take the year for a time of day.
            let meant = date::strtotime(&date.replace(',', " "), zone, now);
            let meant = meant.filter(|found| found.basis == Basis::Fixed);
            return Ok(Some(meant.map_or(time, |found| found.seconds.max(time))));
        }
        let read = |text: &str, zone: &TimeZone| Some(date::strtotime(text, zone, now)?.seconds);
        // The time that a value stands for, if it is the one that was read. A bare
        // number isn't, as Pico takes it for seconds.
        let meant = |value: &str| {
            let value = value.split(" #").next()?.trim();
            if date::is_yaml_timestamp(value) {
                let is_it = read(value, &TimeZone::UTC) == Some(time);
                return read(value, zone).filter(|_| is_it);
            }
            (read(value.trim_matches(['"', '\'']), zone) == Some(time)).then_some(time)
        };
        let block = split(&self.raw_content).0.unwrap_or("");
        let mut found = None;
        let mut is_date = false;
        for line in block.lines() {
            let (name, value) = line.split_once(':').unwrap_or(("", line));
            // What is indented belongs to another header.
            if name.eq_ignore_ascii_case("date") {
                found = found.max(meant(value));
            } else if name.eq_ignore_ascii_case("time") && value.trim().parse() == Ok(time) {
                found = found.max(Some(time));
            }
            is_date |= meant(value).or_else(|| meant(line)).is_some();
        }
        if found.is_some() {
            return Ok(found);
        }
        if !is_date {
            return number(&time.to_string());
        }
        let clock = Timestamp::from_second(time).ok();
        let local = clock.and_then(|clock| {
            let clock = TimeZone::UTC.to_datetime(clock);
            zone.to_timestamp(clock).ok()
        });
        Ok(Some(
            local.map_or(time, |local| time.max(local.as_second())),
        ))
    }

    /// Whether a site with scheduled posts doesn't show the page yet. `Err` says why nobody
    /// can tell, and then it isn't shown either.
    pub fn is_to_come(&self, timezone: &str) -> Result<bool, String> {
        let now = Timestamp::now();
        let zone = date::time_zone(timezone).unwrap_or(TimeZone::UTC);
        let time = self.local_time(&zone, now)?;
        Ok(time.is_some_and(|time| time > now.as_second()))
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

    pub fn read(file: &PageFile, url: String, opts: &MetaOptions) -> Page {
        let mut page = Page::empty(&file.id, url);
        page.lower_names = opts.lower_names;
        let parsed = read_text(file).and_then(|raw| {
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

fn read_text(file: &PageFile) -> Result<String, ContentError> {
    let path = &*file.path;
    let cannot_read = |source| ContentError::Read {
        file: path.into(),
        source,
    };
    let too_large = |size| ContentError::TooLarge {
        file: path.into(),
        size,
    };
    if let Some(text) = &file.text {
        return match text.len() as u64 {
            size if size > PAGE_LIMIT => Err(too_large(size)),
            _ => Ok(text.to_string()),
        };
    }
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

/// By one meta value, whether hidden or not. Pages without it come last. As in
/// Pico 3, `author.info` is the value `info` in `author`.
fn by_meta(a: &Page, b: &Page, name: &str) -> Ordering {
    fn value<'a>(page: &'a Page, name: &str) -> Option<&'a Value> {
        let in_it = || {
            let (first, others) = name.split_once('.')?;
            others
                .split('.')
                .try_fold(page.meta.get(first)?, |value, key| match value {
                    Value::Object(map) => map.get(key),
                    Value::Array(list) => list.get(key.parse::<usize>().ok()?),
                    _ => None,
                })
        };
        let value = page.meta.get(name).or_else(in_it);
        value.filter(|value| !value.is_null())
    }
    let order = match (value(a, name), value(b, name)) {
        (Some(a), Some(b)) => php::compare(a, b),
        (a, b) => a.is_none().cmp(&b.is_none()),
    };
    order.then_with(|| by_name(a, b))
}
