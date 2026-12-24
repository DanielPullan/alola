//! `alola check`: what a visitor of the site would find wrong. It makes all pages as
//! an export does, and writes none of them.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;
use std::path::Path;

use anyhow::{Result, anyhow};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use percent_encoding::percent_decode_str;

use super::html::{self, RAW, attributes, markup_end, name_at, raw_end, unescaped};
use super::links::{Links, Place, Seen, folder_of};
use super::notes::{AllSeen, draft, is_of_files, is_there};
use super::plan::Files;
use super::report::{Report, place_of};
use super::strict::{Blocked, Finder, Rules};
use super::{NOT_FOUND, Plan, address, load, look_in_files, read_all, without_host, without_root};
use crate::config::is_truthy;
use crate::content::Page;
use crate::date;
use crate::private_names::folded;
use crate::security::host_of;
use crate::site::{Instead, Site};
use crate::static_files::is_html;

/// Without an address, an export has no feed and no sitemap, and links to them would
/// lead nowhere. Nothing shows this one.
const ADDRESS: &str = "https://example.com/";

const PICTURES: [&str; 9] = [
    ".avif", ".bmp", ".gif", ".ico", ".jpeg", ".jpg", ".png", ".svg", ".webp",
];

/// The most of an address that a line shows. A whole picture can be in one.
const SHOWN: usize = 100;

/// What was found.
pub struct Checked {
    /// How many pages the site has.
    pages: usize,
    /// Each page, or file, with a line for each fault.
    groups: Vec<(String, Vec<String>)>,
    blocked: Vec<Blocked>,
}

impl Checked {
    /// How many pages the site has.
    pub fn pages(&self) -> usize {
        self.pages
    }

    /// Each page, or file, with a line for each fault.
    pub fn groups(&self) -> &[(String, Vec<String>)] {
        &self.groups
    }

    /// What browsers would refuse, which `groups` has too.
    pub fn blocked(&self) -> &[Blocked] {
        &self.blocked
    }

    pub fn is_clean(&self) -> bool {
        self.groups.is_empty()
    }
}

impl fmt::Display for Checked {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for (name, faults) in &self.groups {
            writeln!(f, "{}", printable(name))?;
            for fault in faults {
                writeln!(f, "  {}", printable(fault))?;
            }
            writeln!(f)?;
        }
        let count = |count: usize, what: &str| match count {
            1 => format!("1 {what}"),
            _ => format!("{count} {what}s"),
        };
        let pages = count(self.pages, "page");
        match self.groups.iter().map(|(_, faults)| faults.len()).sum() {
            0 => writeln!(f, "Nothing wrong found in {pages}."),
            faults => writeln!(f, "{} to look at in {pages}.", count(faults, "thing")),
        }
    }
}

/// On one line, and without what could change the terminal.
fn printable(text: &str) -> String {
    let text = text.replace(char::is_control, " ");
    text.trim_end().to_owned()
}

/// Looks over the site in `root`.
pub fn check(root: &Path) -> Result<Checked> {
    check_with(root, &Instead::default(), false)
}

/// The same as if `instead` were on the disk. With `strict`, also as if the site had chosen
/// the strict setting of `alola_security`: what that names is allowed.
pub fn check_with(root: &Path, instead: &Instead, strict: bool) -> Result<Checked> {
    let mut host = address::HOSTS[0];
    let checked = look_over(root, instead, strict, &mut host);
    let clean = |text: &str| without_host(&without_root(text, root), host);
    let mut checked = checked.map_err(|e| anyhow!(clean(&format!("{e:#}"))))?;
    for (name, faults) in &mut checked.groups {
        for text in faults.iter_mut().chain([name]) {
            *text = clean(text);
        }
    }
    for blocked in &mut checked.blocked {
        blocked.what = clean(&blocked.what);
    }
    Ok(checked)
}

/// A page that was looked at.
struct Looked {
    /// As visitors know it, such as `/about`.
    name: String,
    /// Its file, if it has one.
    file: Option<String>,
    faults: Vec<String>,
    /// The parts that it links to: the page, the part and the link.
    parts: Vec<(Option<String>, String, String)>,
}

fn look_over(
    root: &Path,
    instead: &Instead,
    strict: bool,
    host: &mut &'static str,
) -> Result<Checked> {
    let site = load(root, instead, None, host)?;
    let mut report = Report::default();
    let plan = Plan::of(&site, Some(ADDRESS), &mut report)?;
    let links = Links::new(&site, &plan.known, host, Some(ADDRESS), plan.made);
    let addresses = plan.planned.iter().filter_map(|page| page.id.as_deref());
    let addresses = addresses.map(|id| folder_of(site.address_of(id)).to_owned());
    let known = plan.files.keys().cloned().chain(addresses);
    let lost = Lost {
        site: &site,
        alike: known.map(|name| (folded(&name), name)).collect(),
    };

    let own = site.own_address.as_deref().and_then(host_of);
    let rules = Rules {
        security: &site.cfg.security,
        strict: strict || site.cfg.security.strict,
        own: own.into_iter().chain([(*host).to_owned()]).collect(),
    };
    let mut finder = Finder::new(rules, site.theme_folder(), &site.cfg.theme);

    let mut pages: Vec<Looked> = Vec::new();
    // What is there to link to on each page, by its address.
    let mut targets: HashMap<Option<String>, HashSet<String>> = HashMap::new();
    let mut in_files = AllSeen::default();
    for planned in &plan.planned {
        let id = planned.id.as_deref();
        let (Some(page), Some(made)) = (site.page(id), site.make(id)) else {
            continue;
        };
        // Pico has one of its own for what isn't there.
        let has_file = id.is_some() || site.error_pages.iter().any(|own| own.id == page.id);
        let mut looked = Looked {
            name: match id {
                Some(id) => format!("/{}", folder_of(site.address_of(id))),
                None => "The page for what isn't there".to_owned(),
            },
            file: has_file.then(|| site.file_name(page)),
            faults: Vec::new(),
            parts: Vec::new(),
        };
        if page.error.is_none() {
            looked.faults.extend(date_fault(&site, page, root));
        }
        match made.body {
            Err(reason) => {
                let reason = looked.at_line(&without_root(&reason, root));
                looked.faults.push(format!("it can't be shown: {reason}"));
            }
            Ok(body) => {
                let address = id.map(|id| site.address_of(id));
                if html::is_html(&body) {
                    let source = looked.file.as_deref();
                    let source = source.map(|file| (file, &*page.raw_content));
                    finder.page(&looked.name, &body, source);
                    if has_file && !page.meta.get("title").is_some_and(is_truthy) {
                        let hint = "write one at the top of the file, as in Title: About us";
                        looked.faults.push(format!("it has no title: {hint}"));
                    }
                    let found = look_in_page(&links, Place::new(address), &body, &mut looked);
                    targets.insert(address.map(str::to_owned), found);
                }
                let (_, seen) = html::write(&links, Place::new(address), &body);
                looked.faults.extend(lost.of_page(&seen, id.is_none()));
                in_files.used.extend(seen.used);
            }
        }
        pages.push(looked);
    }
    for page in &mut pages {
        for (on, part, link) in std::mem::take(&mut page.parts) {
            // A page that can't be shown has a line of its own.
            if targets.get(&on).is_some_and(|there| !there.contains(&part)) {
                page.add(format!(
                    "the link to {link} finds no such place there: write {{#{part}}} after a \
                     heading of that page, or take #{part} off the link"
                ));
            }
        }
    }

    let count = pages.iter().filter(|page| page.file.is_some()).count();
    let theme = format!("themes/{}", site.cfg.theme);
    look_in_files(&links, &plan.files, &mut in_files);
    look_for_rules(&plan.files, &in_files.used, &mut finder);
    let blocked = finder.finish();
    // Those of one page are with its other faults.
    let mut stopped = Vec::new();
    for one in &blocked {
        let page = match &one.pages[..] {
            [name] => pages.iter_mut().find(|page| page.name == *name),
            _ => None,
        };
        match page.filter(|page| one.file.is_none() || one.file == page.file) {
            Some(page) => {
                let alone = Blocked {
                    pages: Vec::new(),
                    ..one.clone()
                };
                page.add(alone.line());
            }
            None => stopped.push((one.file.clone().unwrap_or(theme.clone()), one.line())),
        }
    }
    let mut groups = in_groups(pages);
    // Without an index, each page says so itself.
    if site.has_index() {
        let faults = site.lacked_warnings();
        if !faults.is_empty() {
            groups.push((theme, faults));
        }
    }
    groups.extend(never_shown(&site, &report, root));
    let mut files: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (file, line) in stopped {
        files.entry(file).or_default().push(line);
    }
    for (link, on) in in_files.lost() {
        if let Some(fault) = lost.link(&link) {
            for file in on {
                files.entry(file).or_default().push(fault.clone());
            }
        }
    }
    groups.extend(files);
    Ok(Checked {
        pages: count,
        groups,
        blocked,
    })
}

/// Looks for what browsers refuse in the style sheets that something uses, and in the owner's
/// HTML files, which are sent as they are.
fn look_for_rules(files: &Files, used: &BTreeSet<String>, finder: &mut Finder) {
    for (name, wanted) in files {
        let is_style = name.to_ascii_lowercase().ends_with(".css");
        let is_wanted = match used.contains(name) {
            true => is_style || is_html(name),
            // A theme can have pages to try it, which nobody visits.
            false => is_html(name) && !name.starts_with("themes/"),
        };
        if is_wanted && let Some(text) = read_all(wanted) {
            finder.file(name, &text, is_style);
        }
    }
}

impl Looked {
    fn add(&mut self, fault: String) {
        if !self.faults.contains(&fault) {
            self.faults.push(fault);
        }
    }

    /// A message without the name of the page's own file, which is above it anyway.
    fn at_line(&self, message: &str) -> String {
        match place_of(message) {
            (Some(file), line, text) if Some(&file) == self.file.as_ref() => match line {
                Some(line) => format!("line {line}: {text}"),
                None => text,
            },
            _ => message.to_owned(),
        }
    }
}

/// The faults by page. One that several pages have comes first and once, as it is most
/// likely in the theme.
fn in_groups(pages: Vec<Looked>) -> Vec<(String, Vec<String>)> {
    let mut on: HashMap<&str, Vec<&str>> = HashMap::new();
    for page in &pages {
        for fault in &page.faults {
            on.entry(fault).or_default().push(&page.name);
        }
    }
    let mut shared = Vec::new();
    let mut groups = Vec::new();
    let mut said = HashSet::new();
    for page in &pages {
        let mut own = Vec::new();
        for fault in &page.faults {
            match &*on[&**fault] {
                [_] => own.push(fault.clone()),
                _ if !said.insert(fault) => {}
                [one, other] => shared.push(format!("{fault} (on {one} and {other})")),
                all => {
                    // The front page is often unlike the others, and so is the 404 page.
                    let some = all
                        .iter()
                        .find(|name| name.len() > 1 && name.starts_with('/'));
                    let some = some.unwrap_or(&all[0]);
                    shared.push(format!("{fault} (on {} pages, such as {some})", all.len()));
                }
            }
        }
        if !own.is_empty() {
            let file = page.file.as_ref();
            let file = file.map_or(String::new(), |file| format!(" ({file})"));
            groups.push((format!("{}{file}", page.name), own));
        }
    }
    if !shared.is_empty() {
        groups.insert(0, ("On several pages".to_owned(), shared));
    }
    groups
}

/// Pages that no visitor gets, though they aren't drafts.
fn never_shown(site: &Site, report: &Report, root: &Path) -> Vec<(String, Vec<String>)> {
    let hidden = report
        .skipped
        .iter()
        .filter(|page| page.why == "no-address");
    let hidden = hidden.map(|page| {
        let file = page.file.clone().unwrap_or_else(|| page.what.clone());
        (file, vec![format!("{}: rename one of the two", page.text)])
    });
    // Those that wait for their date, and have none that can be read.
    let undated = site.warnings.iter().filter_map(|warning| {
        let (file, _, text) = place_of(&without_root(warning, root));
        let is_it = text.starts_with("left out, as") && text.contains("when it is due");
        Some((file?, vec![text])).filter(|_| is_it)
    });
    hidden.chain(undated).collect()
}

/// What is wrong with the date of a page.
fn date_fault(site: &Site, page: &Page, root: &Path) -> Option<String> {
    const HINT: &str = "write it like 2027-01-05";
    let mut warnings = page.warnings.iter();
    if let Some(warning) = warnings.find(|warning| warning.contains(" the date \"")) {
        let (_, line, text) = place_of(&without_root(warning, root));
        let line = line.map_or(String::new(), |line| format!("line {line}: "));
        let hint = match text.contains("(hint: ") {
            true => String::new(),
            false => format!(" (hint: {HINT})"),
        };
        return Some(format!("{line}{text}{hint}"));
    }
    let zone = date::time_zone(&site.cfg.timezone).unwrap_or(TimeZone::UTC);
    let why = page.local_time(&zone, Timestamp::now()).err()?;
    Some(format!("{why} (hint: {HINT})"))
}

/// Looks for pictures without a description and for links to a part of a page. Returns
/// what others can link to on this one.
fn look_in_page(
    links: &Links,
    mut place: Place,
    html: &str,
    looked: &mut Looked,
) -> HashSet<String> {
    let mut targets = HashSet::new();
    let mut at = 0;
    while let Some(next) = html[at..].find('<') {
        let start = at + next;
        if let Some(end) = markup_end(html, start) {
            at = end;
            continue;
        }
        let Some(tag) = name_at(html, start + 1) else {
            at = start + 1;
            continue;
        };
        let (attributes, end) = attributes(html, start + 1 + tag.len());
        at = match RAW.contains(&&*tag) {
            true => raw_end(html, end, &tag),
            false => end,
        };
        let has = |wanted: &str| attributes.iter().any(|one| one.name == wanted);
        let value = |wanted: &str| {
            let found = attributes.iter().find(|one| one.name == wanted)?;
            Some(unescaped(&html[found.start..found.end]))
        };
        targets.extend(value("id"));
        let link = match &*tag {
            "a" | "area" => value("href"),
            "img" => value("src"),
            _ => None,
        };
        if tag == "a" {
            targets.extend(value("name"));
        } else if tag == "base" {
            links.set_base(&value("href").unwrap_or_default(), &mut place);
        } else if tag == "img" && !has("alt") {
            let name = link
                .as_deref()
                .map_or(String::new(), |link| shown(links, link));
            looked.add(format!(
                "the picture {name} has no description: say in alt=\"…\" what is in it, or write \
                 alt=\"\" if it is only decoration"
            ));
        }
        let Some(link) = link else { continue };
        // Such as `%asset_url%` for `%assets_url%`.
        if let Some((before, _)) = link.split_once("_url%")
            && let Some((_, name)) = before.rsplit_once('%')
        {
            let hint = match name {
                // Pages have these filled in, and what a template prints hasn't.
                "base" | "assets" | "theme" => "the template needs the filter `url` there",
                _ => "write %base_url%, %assets_url% or %theme_url%",
            };
            looked.add(format!(
                "nothing fills in %{name}_url% in the address {link}: {hint}"
            ));
        }
        // Scripts have links that lead to nothing until they are clicked.
        let is_for_script = has("onclick")
            || has("role")
            || attributes.iter().any(|one| one.name.starts_with("data-"));
        if tag != "img"
            && !is_for_script
            && let Some((page, part)) = links.part(&link, &place)
        {
            let part = percent_decode_str(&part).decode_utf8_lossy().into_owned();
            let is_name = |c: char| c.is_alphanumeric() || "-_.:".contains(c);
            // Browsers know `#top`, and `#:~:text=` is for them too.
            let is_plain = part.chars().all(is_name) && !part.starts_with(':');
            if is_plain && !part.is_empty() && !part.eq_ignore_ascii_case("top") {
                let link = shown(links, &link);
                looked.parts.push((page, part, link));
            }
        }
    }
    targets
}

/// An address in a page for people: without the made-up host, and not too long.
fn shown(links: &Links, link: &str) -> String {
    let link = link.trim();
    let own = link.strip_prefix(&address::base(links.host));
    let link = own.map_or(link.to_owned(), |own| format!("/{own}"));
    let link = percent_decode_str(&link).decode_utf8_lossy().into_owned();
    match link.char_indices().nth(SHOWN) {
        Some((end, _)) => format!("{}…", &link[..end]),
        None => link,
    }
}

/// Says why links lead nowhere, and what to do.
struct Lost<'a> {
    site: &'a Site,
    /// What there is, by its name in small letters.
    alike: HashMap<String, String>,
}

impl Lost<'_> {
    fn of_page(&self, seen: &Seen, is_not_found: bool) -> Vec<String> {
        let all = [&seen.missing, &seen.scripts, &seen.folders, &seen.names];
        let all: BTreeSet<&str> = all
            .into_iter()
            .flatten()
            .map(|link| link.trim_end_matches('/'))
            // The page for what isn't there can name its own address.
            .filter(|link| !(is_not_found && ["404", NOT_FOUND].contains(link)))
            .collect();
        all.into_iter().filter_map(|link| self.link(link)).collect()
    }

    /// `None` if the link is right after all.
    fn link(&self, link: &str) -> Option<String> {
        let path = link.trim_matches('/');
        let ext = &*self.site.cfg.content_ext;
        let has_page = |id: &str| self.site.tree.files.iter().any(|file| file.id == id);
        let script = format!("{path}/index.php");
        let lower = path.to_lowercase();
        if lower.ends_with(".php") || lower.contains(".php/") || is_there(self.site, &script) {
            return Some(format!(
                "the link to /{path} can't work: Alola doesn't run PHP, so take the link out or \
                 change it"
            ));
        }
        let is_picture = PICTURES.iter().any(|ending| lower.ends_with(ending));
        let start = match is_picture {
            true => format!("the picture /{path} isn't there"),
            false => format!("the link to /{path} leads nowhere"),
        };
        let why = if let Some(real) = self.alike.get(&folded(path)) {
            format!(", but /{real} is there: write it with the same capitals and accents")
        } else if let Some(id) = draft(self.site, path) {
            let file = self.site.id_file_name(&id);
            format!(": {file} is a draft, so take the _ off its name when it is ready")
        } else if path.strip_suffix(ext).is_some_and(has_page) {
            format!(": take off the {ext} at its end")
        } else if self.waits(path) {
            ": that page waits for its date".to_owned()
        } else if is_there(self.site, path) && self.is_folder(path) {
            if is_of_files(self.site, path) {
                return None;
            }
            ": that folder has no page of its own, so link to something in it".to_owned()
        } else if is_there(self.site, path) {
            ": that file is there, but visitors don't get it. Put it in assets/ under a plain name"
                .to_owned()
        } else if is_picture {
            ": put the file there, or change the address".to_owned()
        } else if path
            .rsplit('/')
            .next()
            .is_some_and(|name| name.contains('.'))
        {
            ": change it, or put the file there".to_owned()
        } else {
            let is_folder = self.site.cfg.content_dir.join(path).is_dir();
            let name = if is_folder { "/index" } else { "" };
            let file = self.site.id_file_name(&format!("{path}{name}"));
            format!(": change it, or make the page {file}")
        };
        Some(start + &why)
    }

    fn is_folder(&self, path: &str) -> bool {
        self.site.root.join(path).is_dir()
    }

    /// Whether a page is there, but not shown before its date.
    fn waits(&self, path: &str) -> bool {
        let file = format!("{path}{}", self.site.cfg.content_ext);
        self.site.scheduled.is_some()
            && path.split('/').all(|name| name != "..")
            && self.site.cfg.content_dir.join(file).is_file()
    }
}
