//! `robots.txt`, `sitemap.xml` and the feed, for the server and for an export. They
//! have the addresses and the pages that Pico's plugins give them, but never a page
//! that visitors can't get. `stand_ins` says when they are there.
//!
//! Whether a page has an error only shows when it is made. An export makes all of
//! them anyway. The server does so when someone asks, and keeps what it finds for a
//! while.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::address;
use super::html;
use super::links::{Links, Seen, spelt};
use super::names::{Claim, Names};
use super::report::Report;
use crate::config::{is_truthy, url_path};
use crate::content::{Page, page_url};
use crate::date::{self, Zone};
use crate::htaccess::Access;
use crate::left_out::listed;
use crate::php::{self, float_text};
use crate::site::{PageResponse, Site, verdict};
use crate::stand_ins::{MadeFile, ROBOTS, XML_SITEMAP, toc};

/// What a sitemap can say about how often a page changes.
const FREQUENCIES: [&str; 7] = [
    "always", "hourly", "daily", "weekly", "monthly", "yearly", "never",
];

const XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";

/// How long the server uses the pages that it has found. Whether a page can be
/// made can change with the time, without a change to the site.
const LIFE: Duration = Duration::from_secs(60);

/// And how many times longer than it took to find them. So this takes a tenth of
/// the time of one thread at most, however large the site is.
const TIMES: u32 = 9;

/// The pages of a site that visitors can get, by their places.
#[derive(Debug, Default)]
pub(crate) struct Listing(Mutex<Option<Found>>);

#[derive(Debug)]
struct Found {
    pages: Arc<Vec<usize>>,
    until: Instant,
}

impl Listing {
    fn found(&self) -> MutexGuard<'_, Option<Found>> {
        // Nothing can fail while it is locked.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn fresh(&self) -> Option<Arc<Vec<usize>>> {
        let found = self.found();
        let found = found.as_ref().filter(|found| Instant::now() < found.until);
        found.map(|found| found.pages.clone())
    }

    /// The pages, which `find` gives if they aren't known. If it can't, those from
    /// before.
    fn get(
        &self,
        may_list: &dyn Fn() -> bool,
        find: impl FnOnce() -> Option<Vec<usize>>,
    ) -> Option<Arc<Vec<usize>>> {
        if let Some(pages) = self.fresh() {
            return Some(pages);
        }
        if may_list() {
            // Another one may just have ended.
            if let Some(pages) = self.fresh() {
                return Some(pages);
            }
            let start = Instant::now();
            if let Some(pages) = find() {
                let pages = Arc::new(pages);
                let end = Instant::now();
                *self.found() = Some(Found {
                    pages: pages.clone(),
                    until: end + life(end - start),
                });
                return Some(pages);
            }
        }
        self.found().as_ref().map(|found| found.pages.clone())
    }
}

/// How long pages count that took so long to find.
fn life(took: Duration) -> Duration {
    LIFE.max(took * TIMES)
}

/// What came of making a file.
#[derive(Default)]
struct Told {
    warnings: Vec<String>,
    seen: Seen,
}

/// Whether a page is for visitors, but for the rules of an `.htaccess`, and errors
/// that only show when it is made.
pub(super) fn can_be_seen(site: &Site, page: &Page) -> bool {
    // With an old theme, `HIDDEN` counts too, but only for the page itself.
    let is_hidden = page.hidden || page.meta.get("hidden").is_some_and(is_truthy);
    if is_hidden || page.error.is_some() {
        return false;
    }
    let top = site.cfg.base_url.as_deref().map_or("/", url_path);
    let url = page_url(&page.address, top, site.cfg.rewrite_url.unwrap_or(true));
    let (path, query) = match url.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (&*url, None),
    };
    let found = site.leads_to(path, query);
    found.is_some_and(|(id, _)| id == page.id)
}

fn has_date(page: &Page) -> bool {
    !page.is_filled("date") && page.meta.get("date").is_some_and(is_truthy)
}

/// The answer of the server. `base_url` is the site's address for this visitor.
/// `may_list` is asked before each page that has to be made for it.
pub(crate) fn answer(
    site: &Site,
    file: MadeFile,
    base_url: &str,
    may_list: &dyn Fn() -> bool,
) -> PageResponse {
    let listed = match file {
        MadeFile::Robots | MadeFile::TocStyle => Some(Arc::default()),
        _ => site.listing.get(may_list, || list(site, may_list)),
    };
    let Some(listed) = listed else {
        return PageResponse {
            status: 503,
            content_type: "text/plain; charset=utf-8",
            body: "This is being made. Please try again soon.\n".into(),
            location: None,
            error: Some("the pages for it are still being made, or the site has changed".into()),
            warnings: Vec::new(),
        };
    };
    let files = HashSet::new();
    let links = Links::for_server(site, &files, address::HOSTS[0], base_url);
    let top = site.files.top();
    let listed = listed.iter().map(|at| &site.pages[*at]);
    let open: Vec<&Page> = listed
        .filter(|page| verdict(&top, page).access != Access::Closed)
        .collect();
    let (body, told) = text(site, file, &links, &open);
    PageResponse {
        status: 200,
        content_type: file.content_type(),
        body,
        location: None,
        error: None,
        warnings: told.warnings,
    }
}

/// Makes every page to see whether it can be made. `None` if this has to stop.
fn list(site: &Site, may_list: &dyn Fn() -> bool) -> Option<Vec<usize>> {
    let mut listed = Vec::new();
    for (at, page) in site.pages.iter().enumerate() {
        if !can_be_seen(site, page) {
            continue;
        }
        if !may_list() {
            return None;
        }
        if site.can_show(Some(&page.id))? {
            listed.push(at);
        }
    }
    Some(listed)
}

/// The file of an export.
pub(super) fn file_of(file: MadeFile) -> &'static str {
    match file {
        // As for a page, so that `/feed` works on any host.
        MadeFile::Feed => "feed/index.html",
        file => file.name(),
    }
}

/// Which of these files an export has. The others are noted.
pub(super) fn plan(
    site: &Site,
    address: Option<&str>,
    names: &mut Names,
    report: &mut Report,
) -> Vec<MadeFile> {
    let mut planned = Vec::new();
    let mut homeless = Vec::new();
    for file in site.stand_ins.files() {
        let name = file.name();
        if site.has_own(file) {
            continue;
        }
        if address.is_none() && file != MadeFile::TocStyle {
            homeless.push(name.to_owned());
        } else if let Claim::Taken(other) = names.claim(file_of(file)) {
            let text = format!("its file would have the same name as {other}");
            report.skip(name, "clash", &text);
        } else {
            planned.push(file);
        }
    }
    if !homeless.is_empty() {
        report.note(
            "other",
            format!(
                "{}: left out, as they need whole addresses, and the address of the new site isn't \
                 known (hint: give it with --address)",
                listed(&homeless)
            ),
        );
    }
    let is_below = address.is_some_and(|address| url_path(address) != "/");
    if is_below && planned.contains(&MadeFile::Robots) {
        report.note(
            "other",
            "robots.txt only counts in the top folder of a host, and the address of the new site is \
             a folder below. Search engines don't look for it there",
        );
    }
    planned
}

/// The text of a file for an export, and the files that it links to.
pub(super) fn write(
    site: &Site,
    file: MadeFile,
    links: &Links,
    listed: &[&Page],
    report: &mut Report,
) -> (String, Seen) {
    let (text, told) = text(site, file, links, listed);
    for warning in told.warnings {
        report.note("other", warning);
    }
    if file == MadeFile::Sitemap && !text.contains("<url>") {
        report.note(
            "other",
            "the sitemap has no pages, as each page asks to be left out or can't be shown. Search \
             engines may take an empty sitemap for a fault",
        );
    }
    (text, told.seen)
}

fn text(site: &Site, file: MadeFile, links: &Links, listed: &[&Page]) -> (String, Told) {
    let mut told = Told::default();
    let text = match file {
        MadeFile::Robots => robots(site, links, &mut told),
        MadeFile::Sitemap => sitemap(site, links, listed, &mut told),
        MadeFile::Feed => feed(site, links, listed),
        MadeFile::TocStyle => toc::STYLE_TEXT.into(),
    };
    (text, told)
}

/// The values of a list or map, or the value itself, as PHP's `(array)` gives them.
fn all(value: &Value) -> Vec<&Value> {
    match value {
        value if !is_truthy(value) => Vec::new(),
        Value::Array(list) => list.iter().collect(),
        Value::Object(map) => map.values().collect(),
        value => vec![value],
    }
}

/// The lines that a rule for robots.txt has of this kind.
fn texts(rule: &Value, name: &str) -> Vec<String> {
    let texts = all(&rule[name]).into_iter().filter_map(php::to_text);
    // A line of its own could be another rule.
    let one_line = |text: String| text.replace(char::is_control, " ");
    texts.map(one_line).collect()
}

/// The search engines that a rule is for.
fn agents(rule: &Value) -> Vec<String> {
    let agents = texts(rule, "user_agents");
    match agents.is_empty() {
        true => vec!["*".into()],
        false => agents,
    }
}

/// A warning if a rule closes the whole site only because it says nothing. The
/// plugin does the same.
pub(crate) fn closed_unasked(settings: &Value) -> Option<String> {
    let mut rules = all(&settings[ROBOTS]["robots"]).into_iter();
    let is_closed = rules.any(|rule| {
        ["disallow", "allow"]
            .iter()
            .all(|name| texts(rule, name).is_empty())
            && agents(rule).iter().any(|agent| agent == "*")
    });
    is_closed.then(|| {
        format!(
            "setting \"{ROBOTS}\": robots.txt keeps all search engines from the whole site, as a rule \
             for all of them has neither `disallow` nor `allow` (hint: write \"allow: /\" to let them \
             in, or \"disallow: /\" if you mean it)"
        )
    })
}

fn robots(site: &Site, links: &Links, told: &mut Told) -> String {
    let mut out = String::new();
    // As the owner wrote it.
    let folder = site.own_address.as_deref().map_or("/", url_path);
    let old = &*spelt(folder);
    let front = links.front_address();
    let new = url_path(&front);
    let is_old = |rule: &str| {
        let rule = &*spelt(rule);
        let is_below = rule.starts_with(old) || rule == old.trim_end_matches('/');
        let still_counts = new.starts_with(rule) || new.starts_with(old) && rule.starts_with(new);
        old != "/" && is_below && !still_counts
    };
    let mut lost = Vec::new();
    if links.made().contains(&MadeFile::Sitemap) || site.has_own(MadeFile::Sitemap) {
        out += &format!("Sitemap: {}sitemap.xml\n", front);
    }
    for rule in all(&site.cfg.raw[ROBOTS]["robots"]) {
        let (agents, mut closed, open) =
            (agents(rule), texts(rule, "disallow"), texts(rule, "allow"));
        if closed.is_empty() && open.is_empty() {
            closed.push("/".into());
        }
        if !out.is_empty() {
            out.push('\n');
        }
        for (name, values) in [
            ("User-agent", agents),
            ("Disallow", closed),
            ("Allow", open),
        ] {
            for value in values {
                out += &format!("{name}: {value}\n");
                if name != "User-agent" && is_old(&value) {
                    lost.push(value);
                }
            }
        }
    }
    if !lost.is_empty() {
        told.warnings.push(format!(
            "some rules of robots.txt start with the site's old folder {folder}, and do nothing at the \
             new address (hint: change them in the setting \"{ROBOTS}\"): {}",
            lost.join(", ")
        ));
    }
    out
}

/// One entry of a sitemap. `about` is what the page or the settings say of it.
fn entry(out: &mut String, url: &str, time: Option<i64>, about: &Value, zone: Option<&Zone>) {
    *out += &format!("    <url>\n        <loc>{}</loc>\n", xml(url));
    if let Some(date) = time.and_then(|time| written(time, "c", zone)) {
        *out += &format!("        <lastmod>{date}</lastmod>\n");
    }
    if let Some(often) = about["changefreq"]
        .as_str()
        .filter(|o| FREQUENCIES.contains(o))
    {
        *out += &format!("        <changefreq>{often}</changefreq>\n");
    }
    if !about["priority"].is_null() {
        let given = php::to_text(&about["priority"]).and_then(|text| php::numeric(&text));
        let given = given.map_or(0.0, php::Num::float).clamp(0.0, 1.0);
        let priority = float_text((given * 10.0).round() / 10.0);
        *out += &format!("        <priority>{priority}</priority>\n");
    }
    *out += "    </url>\n";
}

/// The time that `lastmod` gives.
fn last_change(site: &Site, given: &Value) -> Option<i64> {
    if !is_truthy(given) {
        return None;
    }
    given.as_i64().or_else(|| {
        let zone = date::time_zone(&site.cfg.timezone)?;
        let found = date::strtotime(&php::to_text(given)?, &zone, jiff::Timestamp::now())?;
        Some(found.seconds).filter(|seconds| *seconds != 0)
    })
}

fn sitemap(site: &Site, links: &Links, listed: &[&Page], told: &mut Told) -> String {
    let zone = Zone::new(&site.cfg.timezone);
    let mut out = format!("{XML}<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n");
    let shown = listed.iter().copied();
    // With both plugins, this one answers first.
    if site.stand_ins.has(XML_SITEMAP) {
        for page in shown {
            let time = page.time.filter(|_| has_date(page));
            entry(
                &mut out,
                &links.page_address(&page.address),
                time,
                &Value::Null,
                zone.as_ref(),
            );
        }
        return out + "</urlset>\n";
    }
    for page in shown.clone() {
        let about = page.meta.get("sitemap").unwrap_or(&Value::Null);
        if !is_truthy(about) && (*about == false || is_kept_from_search(page)) {
            continue;
        }
        let time = last_change(site, &about["lastmod"]);
        entry(
            &mut out,
            &links.page_address(&page.address),
            time,
            about,
            zone.as_ref(),
        );
    }
    let ids: HashSet<&str> = shown.map(|page| &*page.id).collect();
    let mut lost = Vec::new();
    for record in all(&site.cfg.raw[ROBOTS]["sitemap"]) {
        let url = &record["url"];
        let Some(given) = php::to_text(url).filter(|_| is_truthy(url)) else {
            continue;
        };
        let filled = site.fill_url(&given, address::base(links.host));
        let found = filled
            .and_then(|url| links.address_for_all(&url, |id| ids.contains(id), &mut told.seen));
        match found {
            Some(url) => {
                let time = last_change(site, &record["lastmod"]);
                entry(&mut out, &url, time, record, zone.as_ref());
            }
            None => lost.push(given),
        }
    }
    if !lost.is_empty() {
        told.warnings.push(format!(
            "the sitemap leaves out {}, which the setting \"{ROBOTS}\" names, as visitors can't get \
             it here",
            lost.join(", ")
        ));
    }
    out + "</urlset>\n"
}

fn is_kept_from_search(page: &Page) -> bool {
    let robots = page.meta.get("robots").and_then(php::to_text);
    let robots = robots.unwrap_or_default().to_ascii_lowercase();
    robots.split(',').any(|word| word.trim() == "noindex")
}

/// Without the text of the pages, as with the plugin: a template can show only a
/// part of it, or ask for a password.
fn feed(site: &Site, links: &Links, listed: &[&Page]) -> String {
    let zone = Zone::new(&site.cfg.timezone);
    let title = xml(&site.cfg.site_title);
    let front = xml(&links.front_address());
    let mut out = format!(
        "{XML}<rss version=\"2.0\" xmlns:atom=\"http://www.w3.org/2005/Atom\">\n<channel>\n    \
         <title>{title}</title>\n    <link>{front}</link>\n    <description>{title}</description>\n    \
         <atom:link href=\"{}\" rel=\"self\" type=\"application/rss+xml\"/>\n",
        xml(&links.feed_address())
    );
    for page in listed.iter().rev().filter(|page| has_date(page)) {
        let url = xml(&links.page_address(&page.address));
        let summary = page
            .meta
            .get("description")
            .filter(|_| !page.is_filled("description"));
        let summary = summary.and_then(php::to_text).unwrap_or_default();
        out += &format!(
            "    <item>\n        <title>{}</title>\n        <link>{url}</link>\n        \
             <guid>{url}</guid>\n",
            xml(&page.title)
        );
        // Readers take it for HTML, but it is plain text.
        out += &format!(
            "        <description>{}</description>\n",
            xml(&html::escaped(&summary))
        );
        if let Some(date) = page.time.and_then(|time| written(time, "r", zone.as_ref())) {
            out += &format!("        <pubDate>{date}</pubDate>\n");
        }
        out += "    </item>\n";
    }
    out + "</channel>\n</rss>\n"
}

/// A time as PHP's `date` writes it. `None` for a year that these files can't have.
fn written(time: i64, format: &str, zone: Option<&Zone>) -> Option<String> {
    let year: i32 = date::php_format("Y", time, zone?).ok()?.parse().ok()?;
    let text = date::php_format(format, time, zone?).ok()?;
    (0..=9999).contains(&year).then_some(text)
}

/// Text for XML. It can't have some characters, not even escaped.
fn xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            '\t' | '\n' | '\r' => out.push(c),
            '\0'..='\x1f' | '\u{fffe}' | '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::fs;

    use super::*;

    fn site(files: &[(&str, &str)]) -> Site {
        let root = tempfile::tempdir().unwrap();
        let base = [
            ("config/a.yml", "alola_plugins: PicoRobots"),
            ("themes/default/index.twig", "{{ content }}"),
            ("themes/default/pico-theme.yml", "api_version: 3"),
            ("content/index.md", "x"),
        ];
        for (name, text) in base.iter().chain(files) {
            let path = root.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        Site::load(root.path()).unwrap()
    }

    fn count(site: &Site, may_list: &dyn Fn() -> bool) -> Option<usize> {
        let page = answer(site, MadeFile::Sitemap, "http://x/", may_list);
        (page.status == 200).then(|| page.body.matches("<loc>").count())
    }

    fn end_life(site: &Site) {
        site.listing.found().as_mut().unwrap().until = Instant::now();
    }

    #[test]
    fn a_page_that_starts_to_work_is_found_after_a_while() {
        let start = jiff::Timestamp::now().as_second() + 2;
        let late = format!("{{% if 'now'|date('U') < {start} %}}{{{{ 1 % 0 }}}}{{% endif %}}");
        let site = site(&[
            ("content/late.md", "---\nTemplate: late\n---\nx"),
            ("themes/default/late.twig", &late),
        ]);
        assert_eq!(count(&site, &|| true), Some(1));
        std::thread::sleep(Duration::from_secs(3));
        assert_eq!(count(&site, &|| true), Some(1));
        end_life(&site);
        // While another one is at it, the old answer will do.
        assert_eq!(count(&site, &|| false), Some(1));
        assert_eq!(count(&site, &|| true), Some(2));
    }

    #[test]
    fn it_stops_in_between() {
        let site = site(&[("content/a.md", "x"), ("content/b.md", "x")]);
        let left = Cell::new(3);
        let few = || left.replace(left.get() - 1) > 0;
        assert_eq!(count(&site, &few), None);
        assert_eq!(left.get(), -1);
        assert_eq!(count(&site, &|| true), Some(3));
    }

    #[test]
    fn what_took_long_is_kept_for_long() {
        assert_eq!(life(Duration::from_millis(5)), Duration::from_secs(60));
        assert_eq!(life(Duration::from_secs(45)), Duration::from_secs(405));
    }
}
