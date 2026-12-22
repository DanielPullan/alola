//! `robots.txt`, `sitemap.xml` and the feed, for the server and for an export. They
//! have the addresses and the pages that Pico's plugins give them, but never a page
//! that visitors can't get. `stand_ins` says when they are there.
//!
//! The text of a page is only in the feed if the page itself shows it, as a
//! template can keep it for some visitors. So each page has to be made first. An
//! export does that anyway. The server does it once, when someone asks.

use std::collections::HashSet;
use std::sync::Arc;

use serde_json::Value;

use super::address;
use super::html;
use super::links::{Links, Place, Seen};
use super::names::{Claim, Names};
use super::report::{Report, pages};
use crate::config::{is_truthy, url_path};
use crate::content::{Page, page_url};
use crate::date::{self, Zone};
use crate::htaccess::Access;
use crate::left_out::listed;
use crate::php::{self, float_text};
use crate::site::{Made, PageResponse, Site};
use crate::stand_ins::{MadeFile, ROBOTS, XML_SITEMAP};

/// What a sitemap can say about how often a page changes.
const FREQUENCIES: [&str; 7] = [
    "always", "hourly", "daily", "weekly", "monthly", "yearly", "never",
];

const XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";

/// A page that visitors can get.
#[derive(Debug)]
pub(crate) struct Listed {
    /// Its place among the pages of the site.
    at: usize,
    text: Text,
}

/// The text of a page, for the feed.
#[derive(Debug)]
enum Text {
    /// The feed doesn't have this page.
    Unused,
    /// The page doesn't show it as it is.
    Kept,
    Shown {
        html: Arc<str>,
        /// The page's own `<base>`, from where its links start.
        base: Option<String>,
    },
}

impl Listed {
    pub(super) fn place(&self) -> usize {
        self.at
    }
}

/// What came of making a file.
#[derive(Default)]
struct Told {
    warnings: Vec<String>,
    seen: Seen,
}

/// Looks at a page once it is made. `None` if visitors can't get it, or if it is
/// hidden. The rules of an `.htaccess` are left for later, as they count at once.
pub(super) fn look(site: &Site, at: usize, made: &Made) -> Option<Listed> {
    let body = made.body.as_ref().ok()?;
    let page = &site.pages[at];
    if !can_be_seen(site, page) {
        return None;
    }
    let text = match &made.content {
        _ if !site.stand_ins.makes(MadeFile::Feed) || !has_date(page) => Text::Unused,
        Some(html) if body.contains(html.trim()) => Text::Shown {
            html: html.clone(),
            base: html::base(body),
        },
        _ => Text::Kept,
    };
    Some(Listed { at, text })
}

/// Whether a page is for visitors, but for the rules of an `.htaccess`, and errors
/// that only show when it is made.
fn can_be_seen(site: &Site, page: &Page) -> bool {
    // With an old theme, `HIDDEN` counts too, but only for the page itself.
    let is_hidden = page.hidden || page.meta.get("hidden").is_some_and(is_truthy);
    if is_hidden || page.error.is_some() {
        return false;
    }
    let top = site.cfg.base_url.as_deref().map_or("/", url_path);
    let url = page_url(&page.id, top, site.cfg.rewrite_url.unwrap_or(true));
    let (path, query) = match url.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (&*url, None),
    };
    site.leads_to(path, query).map(|(id, _)| id) == Some(&page.id)
}

fn has_date(page: &Page) -> bool {
    !page.is_filled("date") && page.meta.get("date").is_some_and(is_truthy)
}

/// The answer of the server. `base_url` is the site's address for this visitor.
pub(crate) fn answer(site: &Site, file: MadeFile, base_url: &str) -> PageResponse {
    let listed = match file {
        MadeFile::Robots => Ok(Arc::default()),
        _ => site.listed(|| look_at_all(site)),
    };
    let listed = match listed {
        Ok(listed) => listed,
        Err(reason) => {
            return PageResponse {
                status: 503,
                content_type: "text/plain; charset=utf-8",
                body: "The server is too busy. Please try again soon.\n".into(),
                error: Some(reason),
                warnings: Vec::new(),
            };
        }
    };
    let files = HashSet::new();
    let links = Links::for_server(site, &files, address::HOSTS[0], base_url);
    let top = site.files.top();
    let is_open = |listed: &&Listed| {
        let id = &site.pages[listed.at].id;
        top.page(id).access != Access::Closed
    };
    let open: Vec<&Listed> = listed.iter().filter(is_open).collect();
    let (body, told) = text(site, file, &links, &open);
    PageResponse {
        status: 200,
        content_type: file.content_type(),
        body,
        error: None,
        warnings: told.warnings,
    }
}

/// Makes every page. If the server is too busy, the reason.
fn look_at_all(site: &Site) -> Result<Vec<Listed>, String> {
    let mut listed = Vec::new();
    for (at, page) in site.pages.iter().enumerate() {
        if !can_be_seen(site, page) {
            continue;
        }
        let Some(made) = site.make_at(Some(&page.id), address::base(address::HOSTS[0])) else {
            continue;
        };
        match &made.body {
            Ok(_) => listed.extend(look(site, at, &made)),
            Err(reason) if made.is_busy => return Err(reason.clone()),
            Err(_) => {}
        }
    }
    Ok(listed)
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
        if !site.offers(file) {
            report.skip(name, "closed", "the site's .htaccess closes this address");
        } else if address.is_none() {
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
    listed: &[&Listed],
    report: &mut Report,
) -> (String, Seen) {
    let (text, told) = text(site, file, links, listed);
    for warning in told.warnings {
        report.note("other", warning);
    }
    (text, told.seen)
}

fn text(site: &Site, file: MadeFile, links: &Links, listed: &[&Listed]) -> (String, Told) {
    let mut told = Told::default();
    let text = match file {
        MadeFile::Robots => robots(site, links),
        MadeFile::Sitemap => sitemap(site, links, listed, &mut told),
        MadeFile::Feed => feed(site, links, listed, &mut told),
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

fn robots(site: &Site, links: &Links) -> String {
    let mut out = String::new();
    if links.made().contains(&MadeFile::Sitemap) || site.has_own(MadeFile::Sitemap) {
        out += &format!("Sitemap: {}sitemap.xml\n", links.front_address());
    }
    for rule in all(&site.cfg.raw[ROBOTS]["robots"]) {
        let texts = |name: &str| -> Vec<String> {
            let texts = all(&rule[name]).into_iter().filter_map(php::to_text);
            // A line of its own could be another rule.
            let one_line = |text: String| text.replace(char::is_control, " ");
            texts.map(one_line).collect()
        };
        let (mut agents, mut closed, open) =
            (texts("user_agents"), texts("disallow"), texts("allow"));
        if agents.is_empty() {
            agents.push("*".into());
        }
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
            }
        }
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

fn sitemap(site: &Site, links: &Links, listed: &[&Listed], told: &mut Told) -> String {
    let zone = Zone::new(&site.cfg.timezone);
    let mut out = format!("{XML}<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n");
    let shown = listed.iter().map(|listed| &site.pages[listed.at]);
    // With both plugins, this one answers first.
    if site.stand_ins.has(XML_SITEMAP) {
        for page in shown {
            let time = page.time.filter(|_| has_date(page));
            entry(
                &mut out,
                &links.page_address(&page.id),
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
            &links.page_address(&page.id),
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

fn feed(site: &Site, links: &Links, listed: &[&Listed], told: &mut Told) -> String {
    let zone = Zone::new(&site.cfg.timezone);
    let title = xml(&site.cfg.site_title);
    let front = xml(links.front_address());
    let mut out = format!(
        "{XML}<rss version=\"2.0\" xmlns:atom=\"http://www.w3.org/2005/Atom\" \
         xmlns:content=\"http://purl.org/rss/1.0/modules/content/\">\n<channel>\n    \
         <title>{title}</title>\n    <link>{front}</link>\n    <description>{title}</description>\n    \
         <atom:link href=\"{}\" rel=\"self\" type=\"application/rss+xml\"/>\n",
        xml(&links.feed_address())
    );
    let mut kept = Vec::new();
    for Listed { at, text } in listed.iter().rev() {
        let page = &site.pages[*at];
        let html = match text {
            Text::Unused => continue,
            Text::Kept => {
                kept.push(page.id.clone());
                None
            }
            Text::Shown { html, base } => {
                let mut place = Place::whole(&page.id);
                if let Some(base) = base {
                    links.set_base(base, &mut place);
                }
                // Its links are those of the page, which are looked at there.
                Some(html::write(links, place, html).0)
            }
        };
        let url = xml(&links.page_address(&page.id));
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
        if let Some(html) = html {
            out += &format!(
                "        <content:encoded>{}</content:encoded>\n",
                xml(&html)
            );
        }
        out += "    </item>\n";
    }
    if !kept.is_empty() {
        told.warnings.push(format!(
            "the feed has no text for {}, as the page itself doesn't show it, or not as it is \
             written",
            pages(&kept)
        ));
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
