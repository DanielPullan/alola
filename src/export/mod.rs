//! `alola build`: a site as plain files, which any web host can send.
//!
//! Everything in the site's folder goes along, and nobody looks whether it may be
//! public. Pages are made with an address that no site has. Then each address in them becomes a
//! path that starts at the page, so that the export works in any folder.

mod address;
#[cfg(not(target_os = "wasi"))]
mod check;
#[cfg(not(target_os = "wasi"))]
mod convert;
mod folder;
pub(crate) mod html;
mod links;
pub(crate) mod made_files;
mod names;
mod notes;
mod own_files;
mod pictures;
mod plan;
mod report;
mod search;
#[cfg(not(target_os = "wasi"))]
mod strict;

use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

use crate::content::Page;
use crate::left_out::{self, listed};
use crate::real_path::{real_path, shown};
use crate::security;
use crate::site::{Instead, Site};
use crate::stand_ins::images::LEADS_OUT;
use crate::stand_ins::{MadeFile, SMALLER_PICTURES};
use crate::static_files::{Wanted, is_html, open_own, read_file};
use crate::theme::request::PRINTS_ARRAY;
#[cfg(not(target_os = "wasi"))]
pub use check::{Checked, check, check_with};
#[cfg(not(target_os = "wasi"))]
pub use convert::{Converted, convert};
use folder::{OutFolder, UNFIT, Written};
pub(crate) use links::spelt;
use links::{Links, Place, folder_of};
use names::Names;
use notes::AllSeen;
use pictures::Pictures;
use plan::{Files, PlannedPage};
use report::Rank;
pub use report::{MadePage, Note, Report, Skipped};
use search::SearchPages;
#[cfg(not(target_os = "wasi"))]
pub use strict::Blocked;

/// The page for what isn't there.
const NOT_FOUND: &str = "404.html";

/// The front page.
const FRONT: &str = "index.html";

/// What a whole export may ask for. One page has limits of its own.
struct Limits {
    /// In bytes.
    output: Option<u64>,
    /// For making all pages.
    time: Option<Duration>,
    /// For making pictures smaller.
    pictures: Option<Duration>,
    /// The file that names the picture being worked on, if a crash ends the program.
    /// Who started it can run it again with that file.
    trying: Option<&'static str>,
}

/// A browser keeps the export in its memory, and the site may be anybody's.
#[cfg(target_os = "wasi")]
const LIMITS: Limits = Limits {
    output: Some(1024 * 1024 * 1024),
    time: Some(Duration::from_secs(10 * 60)),
    pictures: Some(Duration::from_secs(2 * 60)),
    trying: Some("/trying"),
};

#[cfg(not(target_os = "wasi"))]
const LIMITS: Limits = Limits {
    output: None,
    time: None,
    pictures: None,
    trying: None,
};

/// The most time that counts for one page.
const PAGE_TIME: Duration = Duration::from_secs(60);

/// Writes the site in `root` into the folder `out`, which must be empty or not
/// there yet. `address` is where the export is going to be, if that is known.
///
/// If the report has an error, nothing was made.
pub fn build(root: &Path, out: &Path, address: Option<&str>) -> Report {
    build_within(&LIMITS, root, out, address)
}

fn build_within(limits: &Limits, root: &Path, out: &Path, address: Option<&str>) -> Report {
    let mut report = Report::default();
    let mut host = address::HOSTS[0];
    if let Err(e) = build_into(limits, root, out, address, &mut host, &mut report) {
        report.error = Some(without_root(&format!("{e:#}"), root));
        report.pages.clear();
        report.assets = 0;
        report.made.clear();
    }
    report.order_notes();
    for text in report
        .notes
        .iter_mut()
        .map(|note| &mut note.text)
        .chain(report.skipped.iter_mut().map(|page| &mut page.text))
    {
        *text = without_host(&without_root(text, root), host);
    }
    if let Some(error) = &mut report.error {
        *error = without_host(error, host);
    }
    report
}

fn build_into(
    limits: &Limits,
    root: &Path,
    out: &Path,
    address: Option<&str>,
    host: &mut &'static str,
    report: &mut Report,
) -> Result<()> {
    let address = address.map(whole_address).transpose()?;
    let site = load(root, &Instead::default(), address.as_deref(), host)?;
    report.title = Some(site.cfg.site_title.clone());
    report.theme = Some(site.cfg.theme.clone());
    folder::check(root, out)?;
    note_warnings(&site, report);

    let Plan {
        planned,
        search,
        made,
        files,
        redirects,
        known,
        names,
    } = Plan::of(&site, address.as_deref(), report)?;
    let mut links = Links::new(&site, &known, host, address.as_deref(), made);
    if site.stand_ins.has(SMALLER_PICTURES) {
        let settings = &site.cfg.raw[SMALLER_PICTURES];
        links.pictures = Some(Pictures::new(settings, &files, names, limits));
    }
    let mut folder = OutFolder::new(out, limits.output)?;
    let all = (&files, &redirects, &search);
    let result = write_all(limits, &site, &links, planned, all, &mut folder, report);
    if result.is_err() {
        folder.undo();
    }
    result
}

/// What an export is going to have.
struct Plan {
    planned: Vec<PlannedPage>,
    search: SearchPages,
    made: Vec<MadeFile>,
    files: Files,
    /// The old addresses, by the files for them.
    redirects: BTreeMap<String, String>,
    /// What links can lead to besides pages and what Alola makes.
    known: HashSet<String>,
    names: Names,
}

impl Plan {
    fn of(site: &Site, address: Option<&str>, report: &mut Report) -> Result<Plan> {
        let mut names = Names::default();
        let found = own_files::find(site).context("cannot read the site's files")?;
        let planned = plan::pages(site, &found.files, &mut names, report);
        let search = SearchPages::plan(site, &planned, &mut names, report);
        let made = made_files::plan(site, address, &mut names, report);
        let files = plan::files(site, found, &mut names, report)?;
        let redirects = plan::redirects(site, address, &mut names, report);
        let known = files.keys().chain(redirects.keys()).cloned().collect();
        Ok(Plan {
            planned,
            search,
            made,
            files,
            redirects,
            known,
            names,
        })
    }
}

/// Loads the site with a made-up host that none of its own texts has a piece
/// of. So what looks like a piece of it in a finished page is one.
fn load(
    root: &Path,
    instead: &Instead,
    address: Option<&str>,
    host: &mut &'static str,
) -> Result<Site> {
    let mut found = String::new();
    for next in address::HOSTS {
        *host = next;
        let site = Site::load_for_export(root, instead, &address::base(next))?;
        let given = address.filter(|address| address::is_in(address, next));
        match given.map(str::to_owned).or_else(|| holder(&site, next)) {
            Some(name) => found = name,
            None => return Ok(site),
        }
    }
    bail!(
        "Alola makes pages with a made-up address, and has none left that this site doesn't have a \
         part of already. One part is in {found} (hint: this is most likely chance, in a large \
         picture that is written into the text as base64. Save such pictures as files in assets/, \
         and link to them)"
    )
}

/// The page, template or settings file that has a piece of the host in its text
/// or its name.
fn holder(site: &Site, host: &str) -> Option<String> {
    let settings = site.root.join("config");
    let theme = site.root.join("themes").join(&site.cfg.theme);
    let pages = site.tree.files.iter().map(|file| {
        let name = format!("{}{}", file.id, site.cfg.content_ext);
        site.tree.root.join(name)
    });
    // Templates can include any file, such as a picture in SVG.
    let included = site.theme.other_files().map(|name| theme.join(name));
    let mut files: Vec<PathBuf> = pages.chain(included).collect();
    let mut folders = vec![settings, theme.clone()];
    while let Some(folder) = folders.pop() {
        // What can't be read can't be in a page either.
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let lower = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if entry.path().is_dir() && !entry.path().is_symlink() {
                folders.push(entry.path());
            } else if [".yml", ".yaml", ".twig", ".html", ".htm"]
                .iter()
                .any(|ending| lower.ends_with(ending))
            {
                files.push(entry.path());
            }
        }
    }
    let found = files.into_iter().find(|path| {
        let name = path.strip_prefix(&site.root).unwrap_or(path);
        address::is_in(&shown(name), host)
            || read_file(path)
                .is_ok_and(|text| address::is_in(&String::from_utf8_lossy(&text), host))
    })?;
    let name = found.strip_prefix(&site.root).unwrap_or(&found);
    Some(shown(name))
}

/// The report never names the made-up address.
fn without_host(text: &str, host: &str) -> String {
    address::cleaned(text, host, "").unwrap_or_else(|| text.to_owned())
}

/// Whether a file would be in the folder `out`, which may not be there yet.
pub fn is_inside(file: &Path, out: &Path) -> bool {
    let place = |path| folder::place_to_be(path).ok();
    match (place(file), place(out)) {
        (Some(file), Some(out)) => file.starts_with(out),
        _ => false,
    }
}

fn write_all(
    limits: &Limits,
    site: &Site,
    links: &Links,
    mut planned: Vec<PlannedPage>,
    (files, redirects, search): (&Files, &BTreeMap<String, String>, &SearchPages),
    folder: &mut OutFolder,
    report: &mut Report,
) -> Result<()> {
    let mut seen = AllSeen::default();
    let mut work = Duration::ZERO;
    let mut listed = Vec::new();
    let mut next = 0;
    while let Some(page) = planned.get(next) {
        next += 1;
        let start = Instant::now();
        listed.extend(write_page(
            site, links, page, search, folder, &mut seen, report,
        )?);
        if let Some(pictures) = &links.pictures {
            pictures.write(folder, report)?;
        }
        // A computer that slept in between didn't work for all that time.
        work += start.elapsed().min(PAGE_TIME);
        if limits.time.is_some_and(|limit| work > limit) {
            bail!(
                "the pages take too long to make, and it stopped at the page {} (hint: `alola \
                 build` on a computer of your own has no limit)",
                page.name
            );
        }
        // The parts of a list are only made where something links to them.
        let new = seen.new.drain(..).filter(|id| site.is_part(id));
        planned.extend(new.map(PlannedPage::part));
    }
    if !report.pages.iter().any(|page| page.file != NOT_FOUND) {
        let first = report.skipped.iter().find(|page| page.why == "error");
        let reason = first.map_or("there are none".into(), |page| {
            format!("the first says: {}", page.message())
        });
        bail!("no page could be made; {reason}");
    }
    if planned.iter().any(|page| page.file == FRONT)
        && !report.pages.iter().any(|page| page.file == FRONT)
    {
        report.note_early(
            Rank::Front,
            "other",
            "the front page couldn't be made, so the export has no index.html at the top",
        );
    }
    // The pages come in another order than on the site.
    listed.sort_unstable();
    let listed: Vec<&Page> = listed.iter().map(|at| &site.pages[*at]).collect();
    search.write(site, &listed, folder, report)?;
    for file in links.made() {
        let (text, linked) = made_files::write(site, *file, links, &listed, report);
        seen.used.extend(linked.used);
        let name = made_files::file_of(*file);
        let written = folder.write(name, &mut text.as_bytes())?;
        if let Some(why) = why_not(&written) {
            report.skip(file.name(), "clash", why);
            continue;
        }
        report.assets += 1;
        report.made.push(name.to_owned());
        if *file == MadeFile::Feed {
            seen.feeds.push(file.name().into());
        }
    }
    for (file, old) in redirects {
        let Some(page) = site.redirect(old, None) else {
            continue;
        };
        let (page, mut linked) = html::write(links, Place::of_file(file), &page.body);
        let page = with_rules(site, links, page);
        // The pages of the site say so already, if it matters.
        linked.wants_address = false;
        match folder.write(file, &mut page.as_bytes())? {
            Written::Yes => {
                seen.add(old, linked, false);
                report.assets += 1;
                report.made.push(file.clone());
            }
            Written::Taken => plan::note_taken(old, report),
            Written::Unfit => {
                report.note("other", format!("no redirect from /{old}, as {UNFIT}"));
            }
        }
    }
    if let Some(pictures) = &links.pictures {
        pictures.report(report);
    }
    look_in_files(links, files, &mut seen);
    note_encodings(files, report);
    plan::note_names(&planned, files, report);
    for (name, wanted) in files {
        // It could be read when the files were planned.
        let Ok(Some(mut found)) = open_own(wanted) else {
            bail!("{name} can't be read any more");
        };
        match why_not(&folder.write(name, &mut found.file)?) {
            None => report.assets += 1,
            Some(why) => report.skip(name, "clash", why),
        }
    }
    seen.report(site, links.address, files, report);
    Ok(())
}

/// Why a file isn't in the export, if it isn't.
fn why_not(written: &Written) -> Option<&'static str> {
    match written {
        Written::Yes => None,
        Written::Taken => {
            Some("this system takes its name for that of another file, so it is left out")
        }
        Written::Unfit => Some("Windows can't have a file with this name, so it is left out"),
    }
}

/// Names the owner's HTML files with letters that a browser could read wrongly. They
/// are sent as they are.
fn note_encodings(files: &Files, report: &mut Report) {
    let is_unclear = |(name, wanted): &(&String, &Wanted)| {
        let mut text = String::new();
        is_html(name)
            && open_own(wanted).is_ok_and(|found| {
                found.is_some_and(|mut f| f.file.read_to_string(&mut text).is_ok())
            })
            && !text.is_ascii()
            && !html::says_utf_8(&text)
    };
    let names = files
        .iter()
        .filter(is_unclear)
        .map(|(name, _)| name.clone());
    let names: Vec<String> = names.collect();
    if !names.is_empty() {
        report.note(
            "other",
            format!(
                "these files of yours don't say that they are in UTF-8, so letters such as é can look \
                 wrong: {} (hint: put <meta charset=\"utf-8\"> at the start of their <head>)",
                listed(&names)
            ),
        );
    }
}

/// The text of a file that goes along.
fn read_all(wanted: &Wanted) -> Option<String> {
    let mut text = Vec::new();
    let mut found = open_own(wanted).ok()??;
    found.file.read_to_end(&mut text).ok()?;
    Some(String::from_utf8_lossy(&text).into_owned())
}

/// Looks at the links in the style sheets, and in the owner's HTML files that
/// something links to.
fn look_in_files(links: &Links, files: &Files, seen: &mut AllSeen) {
    let is_style = |name: &str| name.to_ascii_lowercase().ends_with(".css");
    let is_read = |name: &&String| is_style(name) || is_html(name);
    let styles = files.keys().filter(|name| is_style(name));
    let linked = seen.used.iter().filter(is_read);
    let mut known: BTreeSet<String> = styles.chain(linked).cloned().collect();
    let mut next = VecDeque::from_iter(known.iter().cloned());
    while let Some(name) = next.pop_front() {
        // If it can't be read, writing it says so.
        if let Some(text) = files.get(&name).and_then(read_all) {
            let (found, list) = match is_html(&name) {
                true => (links.look_in_html(&name, &text), &mut seen.copied),
                false => (links.look_in_style(&name, &text), &mut seen.styles),
            };
            if found.needs_top {
                list.push(name.clone());
            }
            for name in found.used.iter().filter(is_read) {
                if known.insert(name.clone()) {
                    next.push_back(name.clone());
                }
            }
            seen.add(&name, found, false);
        }
    }
    seen.styles.sort_unstable();
    seen.copied.sort_unstable();
}

/// What was wrong when the site was read.
fn note_warnings(site: &Site, report: &mut Report) {
    if let Some(warning) = left_out::sign_in(&site.root, &site.cfg.raw) {
        report.note_early(Rank::Open, "plugin", warning);
    }
    if let Some(scheduled) = &site.scheduled {
        report.note("other", scheduled.note(&site.cfg.timezone));
    }
    let (plugins, deprecated) = left_out::plugins_on(&site.root, &site.cfg.raw);
    if !plugins.is_empty() {
        report.note(
            "plugin",
            format!(
                "plugins aren't run, so what they add to the site is missing: {}",
                listed(&plugins)
            ),
        );
    }
    if let Some(deprecated) = deprecated {
        report.note("plugin", deprecated);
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
    page: &PlannedPage,
    search: &SearchPages,
    folder: &mut OutFolder,
    all: &mut AllSeen,
    report: &mut Report,
) -> Result<Option<usize>> {
    let id = page.id.as_deref();
    let address = id.map(|id| site.address_of(id));
    let Some(made) = site.make(id) else {
        return Ok(None);
    };
    let has_lists = !links.made().is_empty() || !search.is_empty();
    let listed = page
        .at
        .filter(|at| has_lists && made_files::can_be_seen(site, &site.pages[*at]));
    for warning in made.warnings {
        let warning = without_root(&warning, &site.root);
        if all.warnings.insert(warning.clone()) {
            let is_other = [PRINTS_ARRAY, LEADS_OUT]
                .iter()
                .any(|part| warning.contains(part));
            let kind = match is_other {
                true => "other",
                false => "markdown",
            };
            report.note_at(kind, &warning);
        }
    }
    let body = match made.body {
        Ok(body) => body,
        Err(reason) => {
            report.skip(&page.name, "error", &without_root(&reason, &site.root));
            if let Some(skipped) = report.skipped.last_mut() {
                skipped.id = page.id.clone();
            }
            return Ok(None);
        }
    };
    let (body, seen) = html::write(links, Place::new(address), &body);
    if !html::is_html(&body) {
        all.feeds.push(page.name.clone());
    }
    let is_search = address.is_some_and(|address| site.is_search(address));
    all.add(&page.name, seen, made.reads_query && !is_search);
    let body = search.add(links, address, body);
    let body = html::in_utf_8(with_rules(site, links, body));
    match folder.write(&page.file, &mut body.as_bytes())? {
        Written::Yes => {
            report.pages.push(MadePage {
                url: address.map_or("404", folder_of).to_owned(),
                file: page.file.clone(),
            });
            Ok(listed)
        }
        Written::Taken => {
            report.skip(
                &page.name,
                "clash",
                "this system takes the name of its file for that of another page",
            );
            Ok(None)
        }
        Written::Unfit => {
            let text = format!("its file would be {}, and {UNFIT}", page.file);
            report.skip(&page.name, "clash", &text);
            Ok(None)
        }
    }
}

/// With the strict setting, each page says itself what browsers are to refuse, as that works
/// on any host.
fn with_rules(site: &Site, links: &Links, html: String) -> String {
    let security = &site.cfg.security;
    if !security.strict {
        return html;
    }
    let own = [site.own_address.as_deref(), links.address];
    let own: Vec<&str> = own.into_iter().flatten().collect();
    html::with_policy(html, &security.policy(&own, security::Place::Page))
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

/// Messages name files from the site's folder, as its place is nobody's
/// business.
fn without_root(text: &str, root: &Path) -> String {
    let mut text = text.to_owned();
    let real = real_path(root).ok();
    for root in [Some(root.to_owned()), real].into_iter().flatten() {
        let folder = format!("{}/", shown(&root).trim_end_matches('/'));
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

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn an_export_has_limits() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("site");
        for (name, text) in [
            ("content/index.md", "x"),
            ("content/long.md", &*"x".repeat(5000)),
            ("themes/default/index.twig", "{{ content }}"),
            ("assets/a.png", "x"),
        ] {
            let path = root.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let out = dir.path().join("out");
        let run = |output, time| {
            let limits = Limits {
                output,
                time,
                ..LIMITS
            };
            build_within(&limits, &root, &out, None).error
        };
        let error = run(Some(5000), None).unwrap();
        assert!(
            error.contains("too large, and stopped at long/index.html"),
            "{error}"
        );
        let error = run(None, Some(Duration::ZERO)).unwrap();
        assert!(error.contains("stopped at the page /"), "{error}");
        assert!(!out.exists());
        assert_eq!(run(Some(20_000), Some(Duration::from_secs(60))), None);
    }

    #[test]
    fn a_picture_that_stopped_the_program_is_not_tried_again() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("site");
        for folder in ["config", "content", "themes/default", "assets"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        let settings = "alola_plugins: SmallerPictures\nSmallerPictures: {width: 10}";
        fs::write(root.join("config/a.yml"), settings).unwrap();
        let page = "![](%assets_url%/a.png) ![](%assets_url%/b.png)";
        fs::write(root.join("content/index.md"), page).unwrap();
        fs::write(root.join("themes/default/index.twig"), "{{ content }}").unwrap();
        for name in ["a", "b"] {
            let picture = image::RgbImage::from_fn(90, 90, |x, y| image::Rgb([(x * y) as u8; 3]));
            picture
                .save(root.join(format!("assets/{name}.png")))
                .unwrap();
        }
        let trying = dir.path().join("trying");
        fs::write(&trying, "assets/a.png\0").unwrap();
        let limits = Limits {
            trying: Some(trying.to_str().unwrap().to_owned().leak()),
            ..LIMITS
        };
        let report = build_within(&limits, &root, &dir.path().join("out"), None);
        assert_eq!(report.made, ["assets/b-10.png"]);
        let note = report
            .notes
            .iter()
            .find(|note| note.file.as_deref() == Some("assets/a.png"));
        assert!(note.is_some_and(|note| note.text.contains("can't be read")));
        assert_eq!(fs::read_to_string(trying).unwrap(), "assets/a.png\0");
    }
}
