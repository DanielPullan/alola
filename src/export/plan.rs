//! Which pages and files an export has.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use anyhow::{Context, Result, bail};

use super::disk::Disk;
use super::links::folder_of;
use super::names::{Claim, Names, fits_windows};
use super::own_files::{self, Fate, Left, OwnFiles, UNREAD};
use super::report::{Rank, Report, Skipped};
use super::{FRONT, NOT_FOUND};
use crate::content::{Page, page_url};
use crate::htaccess::{Access, INDEXES};
use crate::left_out::listed;
use crate::real_path::real_path;
use crate::site::Site;
use crate::static_files::{Wanted, is_html};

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

/// The pages that visitors can get. Any other page is noted.
pub(super) fn pages(site: &Site, names: &mut Names, report: &mut Report) -> Vec<PlannedPage> {
    let mut planned = Vec::new();
    let top = site.files.top();
    // Few sites have such a folder.
    let mut indexes = None;
    let disk = Disk::new(site.root.clone());
    for (at, page) in site.pages.iter().enumerate() {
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
        let verdict = top.page(id);
        if let (Access::Closed, Some(line)) = (verdict.access, verdict.line) {
            report.skip(
                id,
                "closed",
                &format!("{file_name}: the site's .htaccess closes this page with {line}"),
            );
            if let Some(skipped) = report.skipped.last_mut() {
                skipped.id = Some(id.to_owned());
            }
            if folder_of(id).is_empty() {
                report.note_early(
                    Rank::Closed,
                    "left-out",
                    format!(
                        "the site's .htaccess closes the front page with {line}, so the export has \
                         no index.html at the top"
                    ),
                );
            }
            continue;
        }
        let folder = folder_of(id);
        // The web server only asks Pico for what isn't there.
        match in_place_of_page(site, &disk, folder, &mut indexes) {
            None => {}
            Some(InPlace::Program(index)) => report.note(
                "php",
                format!(
                    "{folder}/{index} can't work on a static site, as it is PHP. So the address \
                     has the page {file_name}, which Pico's web server doesn't show"
                ),
            ),
            Some(InPlace::File(index)) => {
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
                        "{file_name}: the site has a folder with the address of this page, so \
                         visitors see {index} there{more}"
                    ),
                );
                names.before_pages.insert(index);
                continue;
            }
            Some(InPlace::Nothing(why)) => {
                report.skip(
                    id,
                    "no-address",
                    &format!(
                        "{file_name}: the site has the folder {folder}/ with the address of this \
                         page, so visitors don't get the page. The folder's own page isn't in the \
                         export either, as {why}"
                    ),
                );
                continue;
            }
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
    let is_closed = |page: &Skipped| {
        let id = page.id.as_deref();
        page.why == "closed" && id.is_some_and(|id| folder_of(id).is_empty())
    };
    if !planned.iter().any(is_front) && !report.skipped.iter().any(is_closed) {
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

/// What visitors get instead of a page, as there is a folder with its address.
enum InPlace {
    /// This file. It can go along.
    File(String),
    /// A program with this name.
    Program(String),
    /// Something that stays at home, for this reason.
    Nothing(String),
}

/// `None` if visitors get the page. `indexes` are made if they are needed.
fn in_place_of_page(
    site: &Site,
    disk: &Disk,
    folder: &str,
    indexes: &mut Option<HashSet<String>>,
) -> Option<InPlace> {
    if folder.is_empty() || !disk.has(folder) {
        return None;
    }
    let has = |name: &str| disk.has(&format!("{folder}/{name}"));
    let has_index = INDEXES.iter().any(|index| has(index));
    let sent = site.files.top().sent_for(folder);
    let has_html = has_index || sent.index.as_deref().is_some_and(is_html);
    if sent.is_pico || !has_index && sent.index.is_none() {
        return None;
    }
    if let Some(line) = sent.line {
        let does = match sent.access {
            Access::Closed => "closes",
            _ => "may close",
        };
        let why = format!("the site's .htaccess {does} its address with {line}");
        return has_html.then_some(InPlace::Nothing(why));
    }
    let Some(index) = sent.index else {
        let why = "a DirectoryIndex in an .htaccess doesn't name it";
        return Some(InPlace::Nothing(why.into()));
    };
    if !is_html(&index) {
        return Some(match index.to_ascii_lowercase().ends_with(".php") {
            true => InPlace::Program(index),
            false => InPlace::Nothing(format!("it is {index}, which is no HTML")),
        });
    }
    let file = format!("{folder}/{index}");
    let indexes = indexes.get_or_insert_with(|| folder_indexes(site));
    Some(match indexes.contains(&file) {
        true => InPlace::File(file),
        false => InPlace::Nothing(format!(
            "{file} is private by its name or place, closed by an .htaccess, or can't be read"
        )),
    })
}

/// The HTML files that visitors can get.
fn folder_indexes(site: &Site) -> HashSet<String> {
    // If the site's files can't be read, planning them says so.
    let served = site.files.all().map(|served| served.files);
    let served = served.into_iter().flatten();
    let own = own_files(site).map(|own| own.files).unwrap_or_default();
    let own = own.into_iter().map(|file| (file.name, file.wanted));
    let can_go = |(name, wanted): &(String, Wanted)| {
        is_html(name) && matches!(site.files.open(wanted), Ok(Some(_)))
    };
    let found = served.chain(own).filter(can_go);
    found.map(|(name, _)| name).collect()
}

/// What may go along from the site's own folder.
fn own_files(site: &Site) -> Result<OwnFiles> {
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
    Ok(own_files::find(&root, &tops, site.files.top(), is_page)?)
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
    pub(super) fate: Fate,
    /// The folder that only goes along if something links into it.
    folder: Option<String>,
    /// Whether the note about what is left out needn't name it.
    pub(super) is_template: bool,
    /// Whether `alola serve` doesn't send it, but Pico's web server does.
    pub(super) is_own: bool,
}

/// The files of an export, by their address.
#[derive(Default)]
pub(super) struct Files {
    pub(super) all: BTreeMap<String, PlannedFile>,
    /// What stays at home.
    pub(super) left: Left,
}

/// The files that go with the pages: those that `alola serve` sends, and some
/// from the site's own folder.
pub(super) fn files(site: &Site, names: &mut Names, report: &mut Report) -> Result<Files> {
    let served = site.files.all().context("cannot read the site's files")?;
    let own = own_files(site)?;
    let top = site.files.top();
    let mut unclear = own.unclear;
    // Pages go along, but the owner has to know.
    unclear.extend(site.pages.iter().filter_map(|page| {
        let verdict = top.page(&page.id);
        verdict.line.filter(|_| verdict.access == Access::Unclear)
    }));
    if !unclear.is_empty() {
        let lock = match top.is_locked {
            true => {
                " An export has no password, and lets everybody in, also those that a line here \
                 keeps out."
            }
            false => "",
        };
        report.note_early(
            Rank::Doubt,
            "left-out",
            format!(
                "the site's .htaccess may keep something private, and Alola can't tell what: {}. So \
                 files of the site's own folder that this could close are only taken if a page links \
                 to them by their names. Files in assets/ and the theme, linked files and all pages that no clear \
                 rule closes go along.{lock} Check that everything in the export may be public",
                Vec::from_iter(unclear).join("; ")
            ),
        );
    }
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
    };
    for (folder, access) in &served.closed {
        let why = match access {
            None => UNREAD,
            Some(access) => own_files::why(*access, folder.ends_with('/')),
        };
        files.left.add_for(folder, why);
    }
    let mut closed_at_top = own.closed_at_top;
    closed_at_top.extend(served.closed_at_top);
    let has_lost_theme = served.has_lost_theme;
    let served = served.files.into_iter().map(|(name, wanted)| {
        let is_template = is_html(&name) && site.files.is_of_theme(&wanted);
        let last = name.rsplit('/').next().unwrap_or("");
        // Pico's web server sends them too, but nobody may know of them.
        let is_private = own_files::fate(last, false) == Fate::Left;
        let file = PlannedFile {
            fate: match is_template || is_private {
                true => Fate::IfLinked,
                false => Fate::Taken,
            },
            folder: None,
            is_template,
            wanted,
            is_own: false,
        };
        (name, file)
    });
    let own = own.files.into_iter().map(|file| {
        let planned = PlannedFile {
            wanted: file.wanted,
            fate: file.fate,
            folder: file.folder,
            is_template: false,
            is_own: true,
        };
        (file.name, planned)
    });
    let mut unread = Vec::new();
    let mut unread_theme = Vec::new();
    for (name, mut file) in served.chain(own) {
        if files.all.contains_key(&name) {
            continue;
        }
        // Hosts send it for the address of its folder too.
        if let Some((folder, last)) = name.rsplit_once('/')
            && INDEXES.contains(&last)
        {
            let sent = top.sent_for(folder);
            if let (Access::Closed, Some(line)) = (sent.access, sent.line) {
                closed_at_top.push((name, line));
                continue;
            }
        }
        if names.before_pages.contains(&name) {
            file.fate = Fate::Taken;
        }
        // Now, as a page can only link to what is there.
        let opened = site.files.open(&file.wanted);
        if file.is_own && matches!(opened, Ok(None)) {
            // It is private by the rules of `alola serve`.
            files.left.add(&name);
            continue;
        }
        if !matches!(opened, Ok(Some(_))) {
            if site.files.is_of_theme(&file.wanted) {
                unread_theme.push(name.clone());
            }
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
    files.left.close(&closed_at_top, files.all.keys());
    // A template can't be missed by visitors.
    let has_theme = files
        .all
        .values()
        .any(|file| !file.is_template && site.files.is_of_theme(&file.wanted));
    if has_lost_theme && !has_theme {
        bail!(
            "none of the theme's files can go along, as an .htaccess closes them, and pages need \
             their styles (hint: if visitors may have the files, take the rules out of the .htaccess)"
        );
    }
    if !unread.is_empty() {
        let text = format!("left out, as they can't be read: {}", unread.join(", "));
        if files.all.is_empty() {
            bail!("none of the site's files can be read: {}", listed(&unread));
        }
        if !unread_theme.is_empty() && !has_theme {
            let names = listed(&unread_theme);
            bail!("none of the theme's files can be read: {names}");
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
        let optional = self.all.iter().filter(|(_, file)| file.fate.needs_link());
        optional.map(|(name, _)| name.clone()).collect()
    }

    /// Leaves out what needed a link and has none.
    pub(super) fn keep_linked(&mut self, is_linked: impl Fn(&str) -> bool) {
        let stays = |name: &str, file: &PlannedFile| !file.fate.needs_link() || is_linked(name);
        // A folder with nothing that is linked is one entry in the note.
        let used: HashSet<String> = self
            .all
            .iter()
            .filter(|(name, file)| stays(name, file))
            .filter_map(|(_, file)| file.folder.clone())
            .collect();
        let left = &mut self.left;
        self.all.retain(|name, file| {
            let stays = stays(name, file);
            if !stays && !file.is_template {
                match file
                    .folder
                    .as_ref()
                    .filter(|folder| !used.contains(*folder))
                {
                    Some(folder) => left.add(folder),
                    None => left.add(name),
                }
            }
            stays
        });
    }

    /// Names what comes from the site's own folder, all of it, as it may not be
    /// meant for everybody.
    /// `through` are those that only HTML files of the owner's link to, each with
    /// that file.
    pub(super) fn note_taken(
        &self,
        is_linked: impl Fn(&str) -> bool,
        through: &BTreeMap<String, String>,
        report: &mut Report,
    ) {
        let mut found = Left::default();
        for (file, from) in through
            .iter()
            .filter(|(file, _)| self.all.contains_key(*file))
        {
            found.add_for(file, format!(" (linked from {from})"));
        }
        let found = found.texts(&BTreeSet::new());
        if !found.is_empty() {
            report.note_early(
                Rank::Own,
                "left-out",
                format!(
                    "taken although no page of Pico links to them, as other files of the site do: \
                     {}: check that they may be public",
                    found.join("; ")
                ),
            );
        }
        let mut tops: BTreeMap<String, usize> = BTreeMap::new();
        let mut odd = Left::default();
        for (name, file) in self.all.iter().filter(|(_, file)| file.is_own) {
            let top = name.split_once('/').map(|(top, _)| format!("{top}/"));
            *tops.entry(top.unwrap_or_else(|| name.clone())).or_default() += 1;
            let is_odd = match file.fate {
                Fate::IfLinkedNamed => true,
                Fate::Script => !is_linked(name),
                _ => false,
            };
            if is_odd {
                odd.add(name);
            }
        }
        let tops: Vec<String> = tops
            .into_iter()
            .map(|(top, count)| match (top.ends_with('/'), count) {
                (false, _) => top,
                (true, 1) => format!("{top} (1 file)"),
                (true, count) => format!("{top} ({count} files)"),
            })
            .collect();
        if tops.is_empty() {
            return;
        }
        let odd = odd.texts(&BTreeSet::new());
        let look = match odd.is_empty() {
            true => String::new(),
            false => format!(
                ". Look at these first, for their names or as nothing links to them: {}",
                odd.join("; ")
            ),
        };
        report.note_early(
            Rank::Own,
            "left-out",
            format!(
                "taken from the site's own folder: {}: check that they may be public{look}",
                tops.join(", ")
            ),
        );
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
