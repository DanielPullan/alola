//! Which pages and files an export has.

use std::collections::BTreeMap;

use anyhow::{Result, bail};

use super::links::folder_of;
use super::names::{Claim, Names, fits_windows};
use super::own_files::{Found, INDEXES};
use super::report::{Rank, Report};
use super::{FRONT, NOT_FOUND};
use crate::content::{Page, page_url};
use crate::left_out::{listed, listing};
use crate::site::Site;
use crate::static_files::{Wanted, is_html};

/// The files that go with the pages, by their address.
pub(super) type Files = BTreeMap<String, Wanted>;

const NO_ADDRESS: &str =
    "another page or a folder has the address of this page, so visitors can't see it";

/// A page to make.
pub(super) struct PlannedPage {
    /// `None` for the page for what isn't there.
    pub(super) id: Option<String>,
    /// Its place among the pages of the site.
    pub(super) at: Option<usize>,
    /// As messages name it.
    pub(super) name: String,
    pub(super) file: String,
}

impl PlannedPage {
    /// A part of a list, such as `page/2`.
    pub(super) fn part(address: String) -> PlannedPage {
        PlannedPage {
            at: None,
            name: address.clone(),
            file: format!("{address}/index.html"),
            id: Some(address),
        }
    }
}

/// The pages that visitors can get. Any other page is noted. `files` are those of the
/// site's folder.
pub(super) fn pages(
    site: &Site,
    files: &Files,
    names: &mut Names,
    report: &mut Report,
) -> Vec<PlannedPage> {
    let mut planned = Vec::new();
    for (at, page) in site.pages.iter().enumerate() {
        let id = &*page.id;
        let file_name = site.file_name(page);
        if id.split('/').any(|name| name.starts_with('_')) {
            let text = "its name, or that of its folder, starts with `_`, so Pico doesn't show it";
            report.skip(id, "hidden-name", &format!("{file_name}: {text}"));
            continue;
        }
        if site.is_search(page) {
            let text = "left out, as a search needs a server. Links and forms that lead to it don't \
                        work (hint: `alola serve` has the search)";
            report.skip(id, "search", &format!("{file_name}: {text}"));
            continue;
        }
        let url = page_url(&page.address, "/", true);
        if site
            .leads_to(&url, None)
            .is_none_or(|(found, _)| found != id)
        {
            report.skip(id, "no-address", &format!("{file_name}: {NO_ADDRESS}"));
            continue;
        }
        let folder = folder_of(&page.address);
        // The web server only asks Pico for what isn't there.
        if let Some(file) = in_place_of_page(files, folder) {
            let more = match site.cfg.has_query_urls {
                true => format!(
                    ". Pico also shows the page at ?{}, and that is lost",
                    page_url(id, "", true)
                ),
                false => String::new(),
            };
            report.skip(
                id,
                "no-address",
                &format!(
                    "{file_name}: the site has a file or folder with the address of this page, so \
                     visitors see {file} there{more}"
                ),
            );
            continue;
        }
        let script = format!("{folder}/index.php");
        if !folder.is_empty() && site.root.join(&script).is_file() {
            report.note(
                "php",
                format!(
                    "{script} can't work on a static site, as it is PHP. So the address has the \
                     page {file_name}, which Pico's web server doesn't show"
                ),
            );
        }
        let file = match folder {
            "" => FRONT.to_owned(),
            folder => format!("{folder}/index.html"),
        };
        planned.push(PlannedPage {
            id: Some(id.to_owned()),
            at: Some(at),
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
    planned.push(PlannedPage {
        id: None,
        at: None,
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
    let is_front = |page: &PlannedPage| page.file == FRONT;
    if !planned.iter().any(is_front) {
        report.note_early(
            Rank::Front,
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

/// What visitors get instead of the page with this address, if there is something.
fn in_place_of_page(files: &Files, folder: &str) -> Option<String> {
    if folder.is_empty() {
        return None;
    }
    let above = folder.match_indices('/').map(|(at, _)| &folder[..at]);
    let ways = above.chain([folder]).map(str::to_owned);
    let indexes = INDEXES.iter().map(|index| format!("{folder}/{index}"));
    ways.chain(indexes).find(|file| files.contains_key(file))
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

/// The files that go with the pages.
pub(super) fn files(
    site: &Site,
    found: Found,
    names: &mut Names,
    report: &mut Report,
) -> Result<Files> {
    let mut files = found.files;
    files.retain(|name, _| match names.claim(name) {
        Claim::Free => true,
        Claim::Alike(other) => {
            note_alike(name, &other, report);
            true
        }
        Claim::Taken(_) => {
            report.note(
                "left-out",
                format!("the file {name} is left out, as a page has the same address"),
            );
            false
        }
    });
    let has_theme = files
        .iter()
        .any(|(name, wanted)| !is_html(name) && site.files.is_of_theme(wanted));
    let theme = site
        .files
        .places()
        .find(|(_, dir)| *dir == site.files.theme_dir);
    let lost = theme.map_or(Vec::new(), |(theme, _)| {
        let of_theme = |name: &&String| name.starts_with(&format!("{theme}/"));
        found.unread.iter().filter(of_theme).cloned().collect()
    });
    if !lost.is_empty() && !has_theme {
        bail!("none of the theme's files can be read: {}", listed(&lost));
    }
    for (why, all) in [
        ("they can't be read", &found.unread),
        ("Alola doesn't follow links on the disk", &found.links),
    ] {
        if !all.is_empty() {
            let text = format!("left out, as {why}: {}", all.join(", "));
            report.note_early(Rank::Unread, "left-out", text);
        }
    }
    if !found.php.is_empty() {
        let names = listing(&Vec::from_iter(found.php.iter().cloned()));
        let text = format!("PHP files aren't in the export, and what they do is lost:{names}");
        report.note("php", text);
    }
    Ok(files)
}

/// The old addresses that lead to new ones, by the files for them. `address` is where
/// the export will be.
pub(super) fn redirects(
    site: &Site,
    address: Option<&str>,
    names: &mut Names,
    report: &mut Report,
) -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    for old in site.redirects.all() {
        if site.redirect(old, address).is_none() {
            continue;
        }
        let file = match old {
            "" => FRONT.to_owned(),
            old if is_html(old) => old.to_owned(),
            old => format!("{old}/{FRONT}"),
        };
        match names.claim(&file) {
            Claim::Taken(_) => note_taken(old, report),
            Claim::Free | Claim::Alike(_) => {
                files.insert(file, old.to_owned());
            }
        }
    }
    files
}

pub(super) fn note_taken(old: &str, report: &mut Report) {
    let text = format!("no redirect from /{old}, as the export has something else there");
    report.note("other", text);
}

/// Names that Windows can't have.
pub(super) fn note_names(planned: &[PlannedPage], files: &Files, report: &mut Report) {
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
