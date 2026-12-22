//! Which pages and files an export has.

use std::collections::{BTreeMap, HashSet};

use anyhow::{Context, Result, bail};

use super::links::folder_of;
use super::names::{Claim, Names, fits_windows};
use super::own_files::{self, Left};
use super::report::{Rank, Report};
use super::{FRONT, NOT_FOUND};
use crate::content::{Page, page_url};
use crate::left_out::listed;
use crate::real_path::real_path;
use crate::site::Site;
use crate::static_files::Wanted;

const NO_ADDRESS: &str =
    "another page or a folder has the address of this page, so visitors can't see it";

/// A page to make.
pub(super) struct PlannedPage {
    /// `None` for the page for what isn't there.
    pub(super) id: Option<String>,
    /// As messages name it.
    pub(super) name: String,
    pub(super) file: String,
}

/// The pages that visitors can get. Any other page is noted.
pub(super) fn pages(site: &Site, names: &mut Names, report: &mut Report) -> Vec<PlannedPage> {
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
            "" => FRONT.to_owned(),
            folder => format!("{folder}/index.html"),
        };
        planned.push(PlannedPage {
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
    planned.push(PlannedPage {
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

fn note_alike(file: &str, other: &str, report: &mut Report) {
    report.note(
        "other",
        format!(
            "{file} and {other} differ only by capitals or accents; Windows, macOS and some web \
             hosts take them for the same"
        ),
    );
}

/// A file that goes with the pages.
pub(super) struct PlannedFile {
    pub(super) wanted: Wanted,
    /// Whether it only goes along if something links to it.
    pub(super) needs_link: bool,
    /// Whether `alola serve` doesn't send it, but Pico's web server does.
    pub(super) is_own: bool,
}

/// The files of an export, by their address.
pub(super) struct Files {
    pub(super) all: BTreeMap<String, PlannedFile>,
    /// What stays in the site's own folder.
    pub(super) left: Left,
    /// The names in the site's own folder that were looked at.
    pub(super) tops: Vec<String>,
}

/// The files that go with the pages: those that `alola serve` sends, and some
/// from the site's own folder.
pub(super) fn files(site: &Site, names: &mut Names, report: &mut Report) -> Result<Files> {
    let served = site.files.all().context("cannot read the site's files")?;
    let root = real_path(&site.root)?;
    let tops = own_files::top_names(&root, site)?;
    let is_page = |path: &std::path::Path| {
        // As the site's own folder can be the one with the content.
        let content = real_path(&site.cfg.content_dir);
        content.is_ok_and(|dir| dir == root)
            && path
                .to_str()
                .is_some_and(|name| name.ends_with(&site.cfg.content_ext))
    };
    let own = own_files::find(&root, &tops, is_page)?;
    if !own.rules.is_empty() {
        report.note_early(
            Rank::Rules,
            "left-out",
            format!(
                "the site's .htaccess has rules that aren't Pico's, and a static site may not follow \
                 them. Check whether they keep something private: {}",
                own.rules.join("; ")
            ),
        );
    }
    let mut files = Files {
        all: BTreeMap::new(),
        left: own.left,
        tops,
    };
    let served = served.into_iter().map(|(name, wanted)| {
        // Old themes have their templates in such files.
        let lower = name.to_ascii_lowercase();
        let is_template = lower.ends_with(".html") || lower.ends_with(".htm");
        let file = PlannedFile {
            needs_link: is_template && site.files.is_of_theme(&wanted),
            wanted,
            is_own: false,
        };
        (name, file)
    });
    let own = own.files.into_iter().map(|file| {
        let planned = PlannedFile {
            wanted: file.wanted,
            needs_link: file.needs_link,
            is_own: true,
        };
        (file.name, planned)
    });
    let mut unread = Vec::new();
    let mut unread_theme = false;
    for (name, file) in served.chain(own) {
        if files.all.contains_key(&name) {
            continue;
        }
        // Now, as a page can only link to what is there.
        let opened = site.files.open(&file.wanted);
        if file.is_own && matches!(opened, Ok(None)) {
            // It is private by the rules of `alola serve`.
            files.left.add(&name);
            continue;
        }
        if !matches!(opened, Ok(Some(_))) {
            unread_theme |= site.files.is_of_theme(&file.wanted);
            unread.push(name);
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
        files.all.insert(name, file);
    }
    if !unread.is_empty() {
        let text = format!("left out, as they can't be read: {}", unread.join(", "));
        let has_theme = files
            .all
            .values()
            .any(|file| site.files.is_of_theme(&file.wanted));
        if files.all.is_empty() {
            bail!("none of the site's files can be read: {}", listed(&unread));
        }
        if unread_theme && !has_theme {
            bail!("none of the theme's files can be read: {}", listed(&unread));
        }
        report.note_early(Rank::Unread, "left-out", text);
    }
    Ok(files)
}

impl Files {
    pub(super) fn names(&self) -> HashSet<String> {
        self.all.keys().cloned().collect()
    }

    /// Those that only go along if something links to them.
    pub(super) fn optional(&self) -> HashSet<String> {
        let optional = self.all.iter().filter(|(_, file)| file.needs_link);
        optional.map(|(name, _)| name.clone()).collect()
    }

    /// Leaves out what needed a link and has none.
    pub(super) fn keep_linked(&mut self, is_linked: impl Fn(&str) -> bool) {
        let left = &mut self.left;
        self.all.retain(|name, file| {
            let stays = !file.needs_link || is_linked(name);
            if !stays && file.is_own {
                left.add(name);
            }
            stays
        });
    }

    /// Names what comes from the site's own folder, all of it, as it may not be
    /// meant for everybody.
    pub(super) fn note_taken(&self, report: &mut Report) {
        let mut tops: BTreeMap<String, usize> = BTreeMap::new();
        for (name, _) in self.all.iter().filter(|(_, file)| file.is_own) {
            let top = name.split_once('/').map(|(top, _)| format!("{top}/"));
            *tops.entry(top.unwrap_or_else(|| name.clone())).or_default() += 1;
        }
        let tops: Vec<String> = tops
            .into_iter()
            .map(|(top, count)| match (top.ends_with('/'), count) {
                (false, _) => top,
                (true, 1) => format!("{top} (1 file)"),
                (true, count) => format!("{top} ({count} files)"),
            })
            .collect();
        if !tops.is_empty() {
            report.note_early(
                Rank::Own,
                "left-out",
                format!(
                    "taken from the site's own folder: {}: check that they may be public",
                    tops.join(", ")
                ),
            );
        }
    }
}

/// Names that Windows can't have.
pub(super) fn note_names(planned: &[PlannedPage], files: &Files, report: &mut Report) {
    let all = planned
        .iter()
        .map(|page| &page.file)
        .chain(files.all.keys());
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
