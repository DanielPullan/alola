//! `alola build`: a site as plain files, which any web host can send.
//!
//! The rules for what visitors may get are those of `alola serve`. Pages are
//! made with an address that no site has. Then each address in them becomes a
//! path that starts at the page, so that the export works in any folder.

mod address;
mod html;
mod links;
mod names;
mod report;

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};

use crate::content::{Page, page_url};
use crate::left_out::{self, listed};
use crate::real_path::real_path;
use crate::site::Site;
use crate::static_files::Wanted;
use links::{Links, Place, folder_of};
use names::{Claim, Names, fits_windows};
use report::pages;
pub use report::{MadePage, Note, Report, Skipped};

/// The page for what isn't there.
const NOT_FOUND: &str = "404.html";

const NO_ADDRESS: &str =
    "another page or a folder has the address of this page, so visitors can't see it";

/// Writes the site in `root` into the folder `out`, which must be empty or not
/// there yet. `address` is where the export is going to be, if that is known.
///
/// If the report has an error, nothing was made.
pub fn build(root: &Path, out: &Path, address: Option<&str>) -> Report {
    let mut report = Report::default();
    if let Err(e) = build_into(root, out, address, &mut report) {
        report.error = Some(without_root(&format!("{e:#}"), root));
        report.pages.clear();
        report.assets = 0;
    }
    report.join_notes();
    for text in report
        .notes
        .iter_mut()
        .map(|note| &mut note.text)
        .chain(report.skipped.iter_mut().map(|page| &mut page.text))
    {
        *text = without_root(text, root);
    }
    report
}

fn build_into(root: &Path, out: &Path, address: Option<&str>, report: &mut Report) -> Result<()> {
    let address = address.map(whole_address).transpose()?;
    let site = Site::load_for_export(root, address::BASE)?;
    report.title = Some(site.cfg.site_title.clone());
    report.theme = Some(site.cfg.theme.clone());
    let out_real = check_out(root, out, &site)?;
    note_warnings(&site, report);

    let mut names = Names::default();
    let planned = plan_pages(&site, &mut names, report);
    let mut files = plan_files(&site, &out_real, &mut names, report)?;

    let known: HashSet<String> = files.keys().cloned().collect();
    // Taken from the site's own folder, but with a name that hides a page.
    let optional: HashSet<String> = files
        .iter()
        .filter(|(name, file)| file.is_taken && name.split('/').any(|name| name.starts_with('_')))
        .map(|(name, _)| name.clone())
        .collect();
    let links = Links {
        site: &site,
        files: &known,
        optional: &optional,
        address: address.as_deref(),
    };
    let mut writer = Writer::new(out)?;
    let result = write_all(&site, &links, &planned, &mut files, &mut writer, report);
    if result.is_err() {
        writer.undo();
    }
    result
}

fn write_all(
    site: &Site,
    links: &Links,
    planned: &[Planned],
    files: &mut BTreeMap<String, PlannedFile>,
    writer: &mut Writer,
    report: &mut Report,
) -> Result<()> {
    let mut seen = AllSeen::default();
    for page in planned {
        write_page(site, links, page, writer, &mut seen, report)?;
    }
    if !report.pages.iter().any(|page| page.file != NOT_FOUND) {
        let first = report.skipped.iter().find(|page| page.why == "error");
        let reason = first.map_or("there are none".into(), |page| {
            let place = match (&page.file, page.line) {
                (Some(file), Some(line)) => format!("{file}:{line}: "),
                (Some(file), None) => format!("{file}: "),
                _ => String::new(),
            };
            format!("the first says: {place}{}", page.text)
        });
        bail!("no page could be made; {reason}");
    }
    look_in_styles(site, links, files, &mut seen);
    let is_left = |name: &String| links.optional.contains(name) && !seen.used.contains(name);
    let left: Vec<String> = files.keys().filter(|name| is_left(name)).cloned().collect();
    files.retain(|name, _| !is_left(name));
    if !left.is_empty() {
        report.note(
            "left-out",
            format!(
                "left out from the site's own folder, as their names start with `_` and nothing \
                 links to them: {}",
                listed(&left)
            ),
        );
    }
    note_taken(files, report);
    note_names(planned, files, report);
    for (name, file) in &*files {
        let opened = site.files.open(&file.wanted);
        let mut file = match opened {
            Ok(Some(found)) => found.file,
            Ok(None) => {
                report.note("other", format!("{name} is left out, as it can't be sent"));
                continue;
            }
            Err(e) => {
                report.note(
                    "other",
                    format!("{name} is left out, as it can't be read: {e}"),
                );
                continue;
            }
        };
        match writer.write(name, &mut file)? {
            Written::Yes => report.assets += 1,
            Written::Taken => report.skip(
                name,
                "clash",
                "this system takes its name for that of another file, so it is left out",
            ),
        }
    }
    seen.report(site, links, report);
    Ok(())
}

/// Looks at the links in the style sheets that are in the export. Those can
/// bring in others.
fn look_in_styles(
    site: &Site,
    links: &Links,
    files: &BTreeMap<String, PlannedFile>,
    seen: &mut AllSeen,
) {
    let mut done = HashSet::new();
    loop {
        let is_next = |name: &&String| {
            name.to_ascii_lowercase().ends_with(".css")
                && !done.contains(*name)
                && (!links.optional.contains(*name) || seen.used.contains(*name))
        };
        let next: Vec<&String> = files.keys().filter(is_next).collect();
        if next.is_empty() {
            return;
        }
        for name in next {
            done.insert(name.clone());
            let mut text = Vec::new();
            // If it can't be read, writing it says so.
            if let Ok(Some(mut found)) = site.files.open(&files[name].wanted)
                && found.file.read_to_end(&mut text).is_ok()
            {
                let style = links.look_in_style(name, &String::from_utf8_lossy(&text));
                if style.needs_top {
                    seen.styles.push(name.clone());
                }
                seen.add(name, style.seen, false);
            }
        }
    }
}

/// A file that goes with the pages.
struct PlannedFile {
    wanted: Wanted,
    /// Whether `alola serve` doesn't send it, but Pico's web server does.
    is_taken: bool,
}

/// Names what comes from the site's own folder.
fn note_taken(files: &BTreeMap<String, PlannedFile>, report: &mut Report) {
    let taken = files.iter().filter(|(_, file)| file.is_taken);
    let mut tops: Vec<String> = taken
        .map(|(name, _)| match name.split_once('/') {
            Some((top, _)) => format!("{top}/"),
            None => name.clone(),
        })
        .collect();
    tops.dedup();
    if !tops.is_empty() {
        report.note(
            "left-out",
            format!(
                "taken from the site's own folder: {}: check that they may be public",
                listed(&tops)
            ),
        );
    }
}

/// A page to make.
struct Planned {
    /// `None` for the page for what isn't there.
    id: Option<String>,
    /// As messages name it.
    name: String,
    file: String,
}

/// The pages that visitors can get. Any other page is noted.
fn plan_pages(site: &Site, names: &mut Names, report: &mut Report) -> Vec<Planned> {
    let mut planned = Vec::new();
    for page in site.pages.iter() {
        let id = &*page.id;
        let file_name = site.file_name(page);
        if id.split('/').any(|name| name.starts_with('_')) {
            let text = "its name, or that of its folder, starts with `_`, so Pico doesn't show it";
            report.skip(id, "hidden-name", &format!("{file_name}: {text}"));
            continue;
        }
        let url = page_url(id, "/", true);
        if site.leads_to(&url, None).map(|(found, _)| found) != Some(id) {
            report.skip(id, "no-address", &format!("{file_name}: {NO_ADDRESS}"));
            continue;
        }
        let folder = folder_of(id);
        let file = match folder {
            "" => "index.html".to_owned(),
            folder => format!("{folder}/index.html"),
        };
        planned.push(Planned {
            id: Some(id.to_owned()),
            name: match folder {
                "" => "/".to_owned(),
                folder => folder.to_owned(),
            },
            file,
        });
    }
    for file in &site.tree.files {
        let is_shown = |page: &Page| page.id == file.id;
        if !site.pages.iter().chain(&site.error_pages).any(is_shown) {
            let name = site.id_file_name(&file.id);
            report.skip(&file.id, "no-address", &format!("{name}: {NO_ADDRESS}"));
        }
    }
    planned.push(Planned {
        id: None,
        name: "404".into(),
        file: NOT_FOUND.into(),
    });
    let at_root = site.page(None).map(|page| page.id.clone());
    for page in &site.error_pages {
        if Some(&page.id) != at_root.as_ref() {
            let text = "only the 404 page of the whole site is in the export, as web hosts know no \
                        other";
            report.skip(
                &page.id,
                "error-page",
                &format!("{}: {text}", site.file_name(page)),
            );
        }
    }
    let is_front = |page: &Planned| page.file == "index.html";
    if !planned.iter().any(is_front) {
        report.note(
            "other",
            "the site has no front page (index.md), so the export has no index.html at the top",
        );
    }
    // Web hosts look for these two, so no other page may take their names.
    planned.sort_by_key(|page| !is_front(page) && page.file != NOT_FOUND);
    planned.retain(|page| match names.claim(&page.file) {
        Claim::Free => true,
        Claim::Alike(other) => {
            note_alike(&page.file, &other, report);
            true
        }
        Claim::Taken(other) => {
            let text = format!("its file {} would have the same name as {other}", page.file);
            report.skip(&page.name, "clash", &text);
            false
        }
    });
    planned
}

fn note_alike(file: &str, other: &str, report: &mut Report) {
    report.note(
        "other",
        format!(
            "{file} and {other} differ only by capitals or accents; Windows, macOS and some web \
             hosts take them for the same"
        ),
    );
}

/// The files that go with the pages, by their address: those that `alola serve`
/// sends, and those that Pico's web server sends besides.
fn plan_files(
    site: &Site,
    out: &Path,
    names: &mut Names,
    report: &mut Report,
) -> Result<BTreeMap<String, PlannedFile>> {
    let served = site.files.all().context("cannot read the site's files")?;
    let mut taken = Vec::new();
    let mut scripts = Vec::new();
    let root = real_path(&site.root)?;
    for (name, is_folder) in top_names(site, &root, out) {
        if !is_folder && name.ends_with(".php") {
            scripts.push(name);
            continue;
        }
        match site.files.taken(&root, std::slice::from_ref(&name)) {
            Ok(found) => taken.extend(found),
            Err(e) => report.note(
                "other",
                format!("{name} is left out, as it can't be read: {e}"),
            ),
        }
    }
    if !scripts.is_empty() {
        report.note(
            "php",
            format!(
                "PHP files can't work on a static site, so they are left out: {}",
                listed(&scripts)
            ),
        );
    }
    let mut files = BTreeMap::new();
    let served = served
        .into_iter()
        .map(|(name, wanted)| (name, wanted, false));
    let taken = taken.into_iter().map(|(name, wanted)| (name, wanted, true));
    for (name, wanted, is_taken) in served.chain(taken) {
        if files.contains_key(&name) {
            continue;
        }
        match names.claim(&name) {
            Claim::Free => {}
            Claim::Alike(other) => note_alike(&name, &other, report),
            Claim::Taken(_) => {
                report.note(
                    "left-out",
                    format!("the file {name} is left out, as a page has the same address"),
                );
                continue;
            }
        }
        files.insert(name, PlannedFile { wanted, is_taken });
    }
    Ok(files)
}

/// What to take from the site's own folder, each with whether it is a folder.
/// Pico's web server sends nothing from the content folder, so that isn't here.
fn top_names(site: &Site, root: &Path, out: &Path) -> Vec<(String, bool)> {
    let holds_pages = real_path(&site.cfg.content_dir).is_ok_and(|dir| dir == root);
    let mut tops = if holds_pages {
        left_out::names_in(root)
    } else {
        left_out::names_in_root(root, &site.cfg)
    };
    // An export inside the site isn't a part of it.
    tops.retain(|(name, _)| !left_out::is_own(name) && !out.starts_with(root.join(name)));
    tops
}

/// Names that Windows can't have.
fn note_names(planned: &[Planned], files: &BTreeMap<String, PlannedFile>, report: &mut Report) {
    let all = planned.iter().map(|page| &page.file).chain(files.keys());
    let odd: Vec<String> = all.filter(|name| !fits_windows(name)).cloned().collect();
    if !odd.is_empty() {
        report.note(
            "other",
            format!(
                "Windows can't have files with these names: {}",
                listed(&odd)
            ),
        );
    }
}

/// What was wrong when the site was read.
fn note_warnings(site: &Site, report: &mut Report) {
    let plugins = left_out::plugins_on(&site.root, &site.cfg.raw);
    if !plugins.is_empty() {
        report.note(
            "plugin",
            format!(
                "plugins aren't run, so what they add to the site is missing: {}",
                listed(&plugins)
            ),
        );
    }
    for warning in &site.warnings {
        let kind = match site.markdown_warnings.contains(warning) {
            true => "markdown",
            false => "other",
        };
        report.note_at(kind, &without_root(warning, &site.root));
    }
}

fn write_page(
    site: &Site,
    links: &Links,
    page: &Planned,
    writer: &mut Writer,
    all: &mut AllSeen,
    report: &mut Report,
) -> Result<()> {
    let id = page.id.as_deref();
    let Some(made) = site.make(id) else {
        return Ok(());
    };
    for warning in made.warnings {
        let warning = without_root(&warning, &site.root);
        if all.warnings.insert(warning.clone()) {
            report.note_at("markdown", &warning);
        }
    }
    let body = match made.body {
        Ok(body) => body,
        Err(reason) => {
            report.skip(&page.name, "error", &without_root(&reason, &site.root));
            if let Some(skipped) = report.skipped.last_mut() {
                skipped.id = page.id.clone();
            }
            return Ok(());
        }
    };
    let (body, seen) = html::write(links, Place::new(id), &body);
    if !html::is_html(&body) {
        all.feeds.push(page.name.clone());
    }
    if address::is_in(&body) {
        all.leftovers.push(page.name.clone());
    }
    all.add(&page.name, seen, made.reads_query);
    match writer.write(&page.file, &mut body.as_bytes())? {
        Written::Yes => report.pages.push(MadePage {
            url: id.map_or("404", folder_of).to_owned(),
            file: page.file.clone(),
        }),
        Written::Taken => report.skip(
            &page.name,
            "clash",
            "this system takes the name of its file for that of another page",
        ),
    }
    Ok(())
}

/// What was seen in all pages. Most of it is the same on many of them, as it
/// comes from the theme.
#[derive(Default)]
struct AllSeen {
    warnings: BTreeSet<String>,
    forms: Vec<String>,
    readers: Vec<String>,
    whole: Vec<String>,
    feeds: Vec<String>,
    leftovers: Vec<String>,
    /// Each link, with the pages that have it.
    queries: BTreeMap<String, Vec<String>>,
    scripts: BTreeMap<String, Vec<String>>,
    missing: BTreeMap<String, Vec<String>>,
    used: BTreeSet<String>,
    /// Each linked page, with the first of the pages that link to it, and how
    /// many there are. A large site has very many of these links.
    linked: BTreeMap<String, (Vec<String>, usize)>,
    /// Style sheets with links that start at the host's top folder.
    styles: Vec<String>,
}

impl AllSeen {
    fn add(&mut self, page: &str, seen: links::Seen, reads_query: bool) {
        for (list, is_it) in [
            (&mut self.forms, seen.has_form),
            (&mut self.readers, reads_query),
            (&mut self.whole, seen.wants_address),
        ] {
            if is_it {
                list.push(page.to_owned());
            }
        }
        self.used.extend(seen.used);
        for id in seen.pages {
            let (first, count) = self.linked.entry(id).or_default();
            *count += 1;
            if first.len() < LISTED {
                first.push(page.to_owned());
            }
        }
        for (map, links) in [
            (&mut self.queries, seen.queries),
            (&mut self.scripts, seen.scripts),
            (&mut self.missing, seen.missing),
        ] {
            for link in links {
                map.entry(link).or_default().push(page.to_owned());
            }
        }
    }

    fn report(self, site: &Site, links: &Links, report: &mut Report) {
        if !self.forms.is_empty() {
            report.note(
                "form",
                format!(
                    "a form needs a server that takes what visitors send, unless a script on the \
                     page does: {}",
                    pages(&self.forms)
                ),
            );
        }
        if !self.readers.is_empty() {
            report.note(
                "query",
                format!(
                    "a template looks at what follows a `?` in the address, such as a search or \
                     the next part of a list. A static site always shows the page as it is \
                     without: {}",
                    pages(&self.readers)
                ),
            );
        }
        for (link, on) in few(&self.queries) {
            report.note(
                "query",
                format!(
                    "the link {link} leads to the page, but the part after the `?` does nothing: on \
                     {}",
                    pages(on)
                ),
            );
        }
        for (link, on) in few(&self.scripts) {
            report.note(
                "php",
                format!(
                    "{link} can't work on a static site, as it is PHP, but it is linked from {}",
                    listed(on)
                ),
            );
        }
        self.note_missing(site, report);
        for (count, what) in [
            (self.queries.len(), "links with a `?`"),
            (self.scripts.len(), "links to PHP files"),
        ] {
            if count > NAMED {
                report.note("other", format!("{} more {what}", count - NAMED));
            }
        }
        if links.address.is_none() {
            if !self.whole.is_empty() {
                report.note(
                    "other",
                    format!(
                        "search engines, feeds and links for sharing want whole addresses. These \
                         start at the page, as the address of the new site isn't known: {}",
                        pages(&self.whole)
                    ),
                );
            }
            if report.pages.iter().any(|page| page.file == NOT_FOUND) {
                report.note(
                    "other",
                    "web hosts show 404.html at any address. Without the address of the new site, \
                     its links and styles only work for addresses in the top folder",
                );
            }
        }
        if !self.feeds.is_empty() {
            report.note(
                "other",
                format!(
                    "this is no HTML, but web hosts send an index.html as HTML. Many readers of \
                     feeds take it all the same: {}",
                    pages(&self.feeds)
                ),
            );
        }
        if !self.leftovers.is_empty() {
            report.note(
                "other",
                format!(
                    "a template changes the site's address in a way that Alola doesn't know, so \
                     some links may be wrong: {}",
                    pages(&self.leftovers)
                ),
            );
        }
        if !self.styles.is_empty() {
            report.note(
                "other",
                format!(
                    "style sheets with addresses that start with `/` only work if the site is in \
                     the top folder of its host: {}",
                    listed(&self.styles)
                ),
            );
        }
    }
}

impl AllSeen {
    /// Links to files that the export lacks. Those that the site has come first
    /// of all notes, as the owner can do something about them.
    fn note_missing(&self, site: &Site, report: &mut Report) {
        let mut first = Vec::new();
        for page in report.skipped.iter().filter(|page| page.why == "error") {
            let id = page.id.as_deref().unwrap_or("");
            if let Some((on, count)) = self.linked.get(id) {
                let more = match count - on.len() {
                    0 => String::new(),
                    more => format!(" and {more} more"),
                };
                first.push(format!(
                    "The page {} isn't in the export, as it gave an error, but its title may show, \
                     with a dead link, on: {}{more}",
                    site.id_file_name(id),
                    on.join(", ")
                ));
            }
        }
        let is_draft = |link: &str| {
            let id = link.trim_matches('/');
            let has_file = |id: &str| site.tree.files.iter().any(|file| file.id == id);
            [id.to_owned(), format!("{id}/index")]
                .into_iter()
                .find(|id| has_file(id))
        };
        for (link, on) in &self.missing {
            if let Some(id) = is_draft(link) {
                first.push(format!(
                    "The draft {} isn't in the export, but its title may show, with a dead link, \
                     on: {}",
                    site.id_file_name(&id),
                    listed(on)
                ));
            }
        }
        let missing = self
            .missing
            .iter()
            .filter(|(link, _)| is_draft(link).is_none());
        for (link, on) in missing.take(NAMED) {
            let path = link.trim_matches('/');
            let is_there = |dir: &Path| {
                !path.is_empty()
                    && path.split('/').all(|name| name != "..")
                    && dir.join(path).symlink_metadata().is_ok()
            };
            let content = &site.cfg.content_dir;
            let is_content = is_there(content)
                || is_there(&site.root) && site.root.join(path).starts_with(content);
            let from = format!("linked from {}", listed(on));
            if is_content {
                first.push(format!(
                    "{path} is left out, but it is {from}. It is in the content folder, which \
                     Pico's web server keeps private (hint: move it to assets/, and change the link)"
                ));
            } else if is_there(&site.root) {
                first.push(format!(
                    "{path} is left out, but it is {from}. Files with such a name or place stay \
                     private (hint: if it may be public, move it to assets/ under another name, \
                     and change the link)"
                ));
            } else {
                report.note("other", format!("{link} isn't there, but it is {from}"));
            }
        }
        let count = self
            .missing
            .keys()
            .filter(|link| is_draft(link).is_none())
            .count();
        if count > NAMED {
            let more = count - NAMED;
            report.note(
                "other",
                format!("{more} more links to what isn't in the export"),
            );
        }
        let first = first.into_iter().map(|text| Note {
            kind: "left-out",
            text,
            file: None,
            line: None,
        });
        report.notes.splice(0..0, first);
    }
}

/// How many links of a kind have a note of their own.
const NAMED: usize = 25;

/// How many pages a note about a dead link names.
const LISTED: usize = 10;

fn few(links: &BTreeMap<String, Vec<String>>) -> impl Iterator<Item = (&String, &Vec<String>)> {
    links.iter().take(NAMED)
}

/// Checks the address of the new site, and ends it with a `/`.
fn whole_address(address: &str) -> Result<String> {
    let rest = ["https://", "http://"].iter().find_map(|scheme| {
        let (head, rest) = address.split_at_checked(scheme.len())?;
        head.eq_ignore_ascii_case(scheme).then_some(rest)
    });
    let is_good = rest.is_some_and(|rest| {
        !rest.starts_with('/')
            && !rest.is_empty()
            && !rest.contains(|c: char| {
                c.is_whitespace() || c.is_control() || "\"'<>?#\\`{}|^".contains(c)
            })
    });
    if !is_good {
        bail!(
            "\"{address}\" is not the address of a site (hint: it starts with https:// and has no \
             `?` or `#`, such as https://example.com/notes/)"
        );
    }
    Ok(format!("{}/", address.trim_end_matches('/')))
}

/// Refuses a folder for the export that isn't empty, or that would become a part
/// of the site. Returns its real place.
fn check_out(root: &Path, out: &Path, site: &Site) -> Result<PathBuf> {
    match fs::read_dir(out) {
        Ok(mut entries) => {
            if entries.next().is_some() {
                bail!(
                    "{} is not empty (hint: --out needs a new folder)",
                    out.display()
                );
            }
        }
        Err(e) if e.kind() == ErrorKind::NotFound && !out.is_symlink() => {}
        Err(e) => return Err(e).with_context(|| format!("cannot use {}", out.display())),
    }
    let real = place_to_be(out).with_context(|| format!("cannot use {}", out.display()))?;
    let assets = Path::new(site.cfg.raw["assets_dir"].as_str().unwrap_or("assets"));
    let themes = root.join("themes");
    for (what, dir) in [
        ("content", &*site.cfg.content_dir),
        ("themes", &themes),
        ("assets", assets),
    ] {
        if real_path(dir).is_ok_and(|dir| real.starts_with(dir)) {
            bail!(
                "{} is in the {what} folder of the site (hint: --out needs a folder outside)",
                out.display()
            );
        }
    }
    Ok(real)
}

/// The real place of a folder that may not be there yet.
fn place_to_be(path: &Path) -> Result<PathBuf> {
    let mut missing = Vec::new();
    let mut there = match path.as_os_str().is_empty() {
        true => Path::new("."),
        false => path,
    };
    loop {
        match real_path(there) {
            Ok(real) => {
                return Ok(missing
                    .iter()
                    .rev()
                    .fold(real, |path, name| path.join(name)));
            }
            Err(e) if e.kind() != ErrorKind::NotFound || there.is_symlink() => return Err(e.into()),
            Err(_) => {}
        }
        let Some(Component::Normal(name)) = there.components().next_back() else {
            bail!("there is no such folder");
        };
        missing.push(name.to_owned());
        there = match there.parent() {
            Some(parent) if parent.as_os_str().is_empty() => Path::new("."),
            Some(parent) => parent,
            None => bail!("there is no such folder"),
        };
    }
}

/// Messages name files from the site's folder, as its place is nobody's
/// business.
fn without_root(text: &str, root: &Path) -> String {
    let mut text = text.to_owned();
    let real = real_path(root).ok();
    for root in [Some(root.to_owned()), real].into_iter().flatten() {
        let folder = format!("{}/", root.display().to_string().trim_end_matches('/'));
        if folder == "./" || folder == "/" {
            if let Some(rest) = text.strip_prefix("./") {
                text = rest.to_owned();
            }
            continue;
        }
        let mut out = String::with_capacity(text.len());
        let mut rest = &*text;
        while let Some(at) = rest.find(&folder) {
            let before = rest[..at].chars().next_back().or(out.chars().next_back());
            out.push_str(&rest[..at]);
            // Not in the middle of another path.
            if before.is_some_and(|c| c.is_alphanumeric() || "/.-_".contains(c)) {
                out.push_str(&folder);
            }
            rest = &rest[at + folder.len()..];
        }
        out.push_str(rest);
        text = out;
    }
    text
}

enum Written {
    Yes,
    /// Another file has this name, as the system sees it.
    Taken,
}

/// Writes files into one folder, and nowhere else.
struct Writer {
    folder: PathBuf,
    /// What was made, in this order.
    made: Vec<PathBuf>,
    folders: HashSet<PathBuf>,
}

impl Writer {
    fn new(out: &Path) -> Result<Writer> {
        fs::create_dir_all(out).with_context(|| format!("cannot make {}", out.display()))?;
        let folder = real_path(out).with_context(|| format!("cannot use {}", out.display()))?;
        Ok(Writer {
            folder,
            made: Vec::new(),
            folders: HashSet::new(),
        })
    }

    /// Writes a new file. It never replaces one, and follows no link.
    fn write(&mut self, name: &str, from: &mut impl Read) -> Result<Written> {
        let mut path = self.folder.clone();
        let mut parts = name.split('/').peekable();
        while let Some(part) = parts.next() {
            let mut components = Path::new(part).components();
            let is_plain = matches!(components.next(), Some(Component::Normal(same)) if same == part)
                && components.next().is_none();
            if !is_plain {
                bail!("{name} can't be the name of a file");
            }
            path.push(part);
            if parts.peek().is_some() && !self.folders.contains(&path) {
                match fs::create_dir(&path) {
                    Ok(()) => self.made.push(path.clone()),
                    Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                        // It may be ours, with other capitals.
                        if !fs::symlink_metadata(&path)?.is_dir() {
                            return Ok(Written::Taken);
                        }
                    }
                    Err(e) => return Err(cannot_write(name, e)),
                }
                self.folders.insert(path.clone());
            }
        }
        let mut file = match File::options().write(true).create_new(true).open(&path) {
            Ok(file) => file,
            Err(e) if matches!(e.kind(), ErrorKind::AlreadyExists | ErrorKind::IsADirectory) => {
                return Ok(Written::Taken);
            }
            Err(e) => return Err(cannot_write(name, e)),
        };
        self.made.push(path);
        std::io::copy(from, &mut file)
            .and_then(|_| file.flush())
            .map_err(|e| cannot_write(name, e))?;
        Ok(Written::Yes)
    }

    /// Takes away what was made, the last first.
    fn undo(&self) {
        for path in self.made.iter().rev() {
            // There is no one to tell if this fails, and the first error counts.
            let _ = fs::remove_file(path).or_else(|_| fs::remove_dir(path));
        }
    }
}

fn cannot_write(name: &str, error: std::io::Error) -> anyhow::Error {
    anyhow!("cannot write {name}: {error}")
}
