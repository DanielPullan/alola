//! What the owner should know about an export, from what was seen in its pages.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::NOT_FOUND;
use super::links::Seen;
use super::own_files::INDEXES;
use super::plan::Files;
use super::report::{Rank, Report, pages};
use crate::left_out::listed;
use crate::private_names::folded;
use crate::site::Site;

/// What was seen in all pages. Most of it is the same on many of them, as it
/// comes from the theme.
#[derive(Default)]
pub(super) struct AllSeen {
    pub(super) warnings: BTreeSet<String>,
    forms: Vec<String>,
    readers: Vec<String>,
    whole: Vec<String>,
    pub(super) feeds: Vec<String>,
    /// Pages where a template changes the address that they are made with.
    changed: Vec<String>,
    /// Each link, with the pages that have it.
    queries: BTreeMap<String, Vec<String>>,
    scripts: BTreeMap<String, Vec<String>>,
    missing: BTreeMap<String, Vec<String>>,
    folders: BTreeMap<String, Vec<String>>,
    pub(super) used: BTreeSet<String>,
    /// Each linked page, with the first of the pages that link to it, and how
    /// many there are. A large site has very many of these links.
    linked: BTreeMap<String, (Vec<String>, usize)>,
    /// Those that were seen for the first time. Whoever makes the pages takes them.
    pub(super) new: Vec<String>,
    /// Style sheets with links that start at the host's top folder.
    pub(super) styles: Vec<String>,
    /// The same for the owner's HTML files.
    pub(super) copied: Vec<String>,
    /// The files that stand for the folders which are linked.
    indexes: BTreeSet<String>,
}

impl AllSeen {
    pub(super) fn add(&mut self, page: &str, seen: Seen, reads_query: bool) {
        for (list, is_it) in [
            (&mut self.forms, seen.has_form),
            (&mut self.readers, reads_query),
            (&mut self.whole, seen.wants_address),
            (&mut self.changed, seen.has_changed),
        ] {
            if is_it {
                list.push(page.to_owned());
            }
        }
        self.used.extend(seen.used);
        self.indexes.extend(seen.indexes);
        for id in seen.pages {
            if !self.linked.contains_key(&id) {
                self.new.push(id.clone());
            }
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
            (&mut self.folders, seen.folders),
        ] {
            for link in links {
                map.entry(link).or_default().push(page.to_owned());
            }
        }
    }

    /// Links to what an export of this site lacks, with what has them.
    #[cfg(not(target_os = "wasi"))]
    pub(super) fn lost(self) -> impl Iterator<Item = (String, Vec<String>)> {
        let all = self.missing.into_iter().chain(self.scripts);
        all.chain(self.folders)
    }

    pub(super) fn report(
        mut self,
        site: &Site,
        address: Option<&str>,
        files: &Files,
        report: &mut Report,
    ) {
        self.sort_scripts(site);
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
        // The page for what isn't there can name its own address.
        if report.pages.iter().any(|page| page.file == NOT_FOUND) {
            self.missing.remove(NOT_FOUND);
            self.missing.retain(|link, on| {
                link.trim_end_matches('/') != "404" || on.iter().any(|on| on != "404")
            });
        }
        self.note_indexes(site, report);
        self.note_dead(site, report);
        self.note_folders(site, files, report);
        self.note_missing(site, files, report);
        for (count, what) in [
            (self.queries.len(), "links with a `?`"),
            (self.scripts.len(), "links to PHP files"),
        ] {
            if count > NAMED {
                report.note("other", format!("{} more {what}", count - NAMED));
            }
        }
        if address.is_none() {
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
        if !self.changed.is_empty() {
            report.note(
                "other",
                format!(
                    "a template changes the site's address in a way that Alola doesn't know, so \
                     some links or texts may be wrong: {}",
                    pages(&self.changed)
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
        if !self.copied.is_empty() {
            report.note(
                "other",
                format!(
                    "the site's own HTML files go along as they are, and those with addresses that \
                     start with `/` only work if the site is in the top folder of its host: {}",
                    listed(&self.copied)
                ),
            );
        }
    }
}

impl AllSeen {
    /// Folders for which hosts can send something else.
    fn note_indexes(&self, site: &Site, report: &mut Report) {
        let mut old = Vec::new();
        for index in &self.indexes {
            let Some((folder, last)) = index.rsplit_once('/') else {
                continue;
            };
            let script = format!("{folder}/index.php");
            if site.root.join(&script).is_file() {
                report.note(
                    "php",
                    format!(
                        "{script} is left out, as it is PHP. Links to the folder lead to {index}: \
                         check that Pico's web server sends that one too"
                    ),
                );
            }
            if last != INDEXES[0] {
                old.push(index.clone());
            }
        }
        if !old.is_empty() {
            report.note(
                "other",
                format!(
                    "some web hosts only send an index.html for the address of a folder, and not \
                     these: {}",
                    listed(&old)
                ),
            );
        }
    }

    /// Folders that only have a page made by PHP.
    fn sort_scripts(&mut self, site: &Site) {
        for links in [&mut self.missing, &mut self.folders] {
            links.retain(|link, on| {
                let script = format!("{}/index.php", link.trim_end_matches('/'));
                let is_script = is_there(site, &script);
                if is_script {
                    self.scripts.entry(script).or_default().append(on);
                }
                !is_script
            });
        }
    }

    /// Links to pages that aren't made. Their titles are in menus and lists.
    fn note_dead(&self, site: &Site, report: &mut Report) {
        let failed = report.skipped.iter().filter(|page| page.why == "error");
        let failed: Vec<String> = failed.filter_map(|page| page.id.clone()).collect();
        for id in failed {
            let Some((on, count)) = self.linked.get(&id) else {
                continue;
            };
            let more = match count - on.len() {
                0 => String::new(),
                more => format!(" and {more} more"),
            };
            report.note_early(
                Rank::Dead,
                "left-out",
                format!(
                    "The page {} isn't in the export, as it gave an error, but its title may show, \
                     with a dead link, on: {}{more}",
                    site.id_file_name(&id),
                    on.join(", ")
                ),
            );
        }
        for (link, on) in &self.missing {
            if let Some(id) = draft(site, link) {
                report.note_early(
                    Rank::Dead,
                    "left-out",
                    format!(
                        "The draft {} isn't in the export, but its title may show, with a dead \
                         link, on: {}",
                        site.id_file_name(&id),
                        listed(on)
                    ),
                );
            }
        }
    }

    /// Links to folders of the site that have no page of their own.
    fn note_folders(&mut self, site: &Site, files: &Files, report: &mut Report) {
        let mut found: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (link, on) in std::mem::take(&mut self.folders) {
            let folder = link.trim_end_matches('/').to_owned();
            found.entry(folder).or_default().extend(on);
        }
        found.retain(|folder, _| !is_of_files(site, folder));
        let count = found.len();
        for (folder, mut on) in found.into_iter().take(NAMED) {
            on.sort_unstable();
            on.dedup();
            let start = format!("{folder}/");
            let below = files.range(start.clone()..);
            let mut below = below
                .map(|(name, _)| name)
                .take_while(|name| name.starts_with(&start));
            let is_index = |name: &&String| INDEXES.contains(&&*name[start.len()..].to_lowercase());
            let hint = below.find(is_index).map_or(String::new(), |other| {
                format!(" (hint: rename {other}, as its name has to be in small letters)")
            });
            report.note_early(
                Rank::Linked,
                "left-out",
                format!(
                    "{folder} is a folder without an index.html, but it is linked from {}. A web \
                     server has nothing to show there, and Alola doesn't make a list of its \
                     files{hint}",
                    listed(&on)
                ),
            );
        }
        if count > NAMED {
            let more = count - NAMED;
            report.note(
                "other",
                format!("{more} more links to folders that show nothing in the export"),
            );
        }
    }

    /// Links to what the export lacks.
    fn note_missing(&self, site: &Site, files: &Files, report: &mut Report) {
        let mut alike: HashMap<String, &str> = HashMap::new();
        if !self.missing.is_empty() {
            for name in files.keys() {
                let folders = name.match_indices('/').map(|(at, _)| &name[..at]);
                alike.extend(folders.chain([&**name]).map(|name| (folded(name), name)));
            }
        }
        let lost = self.missing.iter();
        let lost = lost.filter(|(link, _)| draft(site, link).is_none());
        let mut count = 0;
        for (link, on) in lost {
            count += 1;
            if count > NAMED {
                continue;
            }
            let path = link.trim_end_matches('/');
            let on = listed(on);
            if let Some(real) = alike.get(&folded(path)) {
                report.note(
                    "other",
                    format!(
                        "{link} isn't there, but {real} is, and most web servers tell capitals from \
                         small letters. It is linked from {on} (hint: change the link)"
                    ),
                );
            } else if is_there(site, path) {
                report.note_early(
                    Rank::Linked,
                    "left-out",
                    format!(
                        "{path} is left out, but it is linked from {on}. An export has nothing that \
                         belongs to Pico, no PHP, nothing hidden, no empty folders and no links on \
                         the disk (hint: if visitors need it, put it in assets/ under a plain name, \
                         and change the link)"
                    ),
                );
            } else {
                report.note(
                    "other",
                    format!("{link} isn't there, but it is linked from {on}"),
                );
            }
        }
        if count > NAMED {
            let more = count - NAMED;
            report.note(
                "other",
                format!("{more} more links to what isn't in the export"),
            );
        }
    }
}

/// Whether the folder is on the way to `assets/` or the theme, or in there. Themes make
/// addresses out of those.
pub(super) fn is_of_files(site: &Site, folder: &str) -> bool {
    let is_in = |one: &str, other: &str| format!("{one}/").starts_with(&format!("{other}/"));
    let mut places = site.files.places();
    places.any(|(place, _)| is_in(folder, &place) || is_in(&place, folder))
}

/// Whether the site's folder has something with this path.
pub(super) fn is_there(site: &Site, path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && path.split('/').all(|name| name != "..")
        && site.root.join(path).symlink_metadata().is_ok()
}

/// The page that a link leads to in vain, as its name starts with `_`.
pub(super) fn draft(site: &Site, link: &str) -> Option<String> {
    let id = link.trim_matches('/');
    let has_file = |id: &String| site.tree.files.iter().any(|file| file.id == *id);
    [id.to_owned(), format!("{id}/index")]
        .into_iter()
        .find(has_file)
}

/// How many links of a kind have a note of their own.
const NAMED: usize = 25;

/// How many pages a note about a dead link names.
const LISTED: usize = 10;

fn few(links: &BTreeMap<String, Vec<String>>) -> impl Iterator<Item = (&String, &Vec<String>)> {
    links.iter().take(NAMED)
}
