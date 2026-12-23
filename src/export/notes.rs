//! What the owner should know about an export, from what was seen in its pages.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;

use super::NOT_FOUND;
use super::disk::Disk;
use super::links::Seen;
use super::plan::Files;
use super::report::{Rank, Report, pages};
use crate::htaccess::{Access, INDEXES};
use crate::left_out::{self, listed};
use crate::site::Site;
use crate::static_files::is_html;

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
    /// Those of them that only came with the owner's HTML files, each with the file
    /// that links to it.
    pub(super) through: BTreeMap<String, String>,
    /// Each linked page, with the first of the pages that link to it, and how
    /// many there are. A large site has very many of these links.
    linked: BTreeMap<String, (Vec<String>, usize)>,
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
        self.sort_folders(site, files, report);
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
        self.note_indexes(site, report);
        self.note_dead(site, report);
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

const CLOSED: &str = "the site's .htaccess closes it";

impl AllSeen {
    /// Links that only differ from something by their capitals.
    fn note_other_case(&mut self, disk: &Disk, site: &Site, report: &mut Report) {
        let mut count = 0;
        self.missing.retain(|link, on| {
            let path = link.trim_end_matches('/');
            let top = path.split('/').next().unwrap_or("");
            let Some(real) = disk.other_case(path) else {
                return true;
            };
            // Nothing in these is for visitors, whatever its name.
            let real_top = real.split('/').next().unwrap_or("");
            if left_out::is_own(top) || left_out::is_own(real_top) && real_top != "themes" {
                return true;
            }
            if draft(site, link).is_some() {
                return true;
            }
            count += 1;
            if count <= NAMED {
                report.note(
                    "other",
                    format!(
                        "{link} isn't there, but {real} is, and most web servers tell capitals from \
                         small letters. It is linked from {} (hint: change the link)",
                        listed(on)
                    ),
                );
            }
            false
        });
        if count > NAMED {
            let more = count - NAMED;
            report.note(
                "other",
                format!("{more} more links with other capitals than the file or folder has"),
            );
        }
    }

    /// Folders for which hosts can send something else.
    fn note_indexes(&self, site: &Site, report: &mut Report) {
        let mut old = Vec::new();
        let top = site.files.top();
        for index in &self.indexes {
            let Some((folder, last)) = index.rsplit_once('/') else {
                continue;
            };
            let script = format!("{folder}/index.php");
            // If a line says what is sent, there is nothing to check.
            if site.root.join(&script).is_file() && !top.sent_for(folder).is_sure {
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

    /// Links to folders of the site that lead nowhere in the export.
    fn sort_folders(&mut self, site: &Site, files: &Files, report: &mut Report) {
        let disk = Disk::new(site.root.clone());
        let mut found = std::mem::take(&mut self.folders);
        self.note_other_case(&disk, site, report);
        // Nothing of an empty folder can go along, nor of one that is closed.
        self.missing.retain(|link, on| {
            let is_folder = is_own_folder(site, &disk, link.trim_end_matches('/'));
            if is_folder {
                found.entry(link.clone()).or_default().append(on);
            }
            !is_folder
        });
        let mut both: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (link, on) in found {
            let folder = link.trim_end_matches('/');
            both.entry(folder.to_owned()).or_default().extend(on);
        }
        let top = site.files.top();
        let served = files.all.iter().filter(|(_, file)| !file.is_own);
        let above = |name: &'_ str| -> Vec<String> {
            let ends = name.match_indices('/');
            ends.map(|(at, _)| name[..at].to_owned()).collect()
        };
        let served: HashSet<String> = served.flat_map(|(name, _)| above(name)).collect();
        let mut count = 0;
        for (folder, mut on) in both {
            on.sort_unstable();
            on.dedup();
            // Themes make addresses out of those of `assets/` and of their own.
            if !is_own_folder(site, &disk, &folder) || served.contains(&*folder) {
                continue;
            }
            let from = format!("it is linked from {}", listed(&on));
            if files.left.has(&format!("{folder}/")) {
                // The note about private files says more.
                self.missing.insert(folder, on);
                continue;
            }
            let sent = top.sent_for(&folder);
            let index = sent.index.map(|index| format!("{folder}/{index}"));
            let there = INDEXES.iter().map(|index| format!("{folder}/{index}"));
            let there: Vec<String> = there.filter(|index| disk.has(index)).collect();
            let text = if let Some(line) = sent.line {
                let does = match sent.access {
                    Access::Closed => "closes",
                    _ => "may close",
                };
                match there.iter().find(|index| files.all.contains_key(*index)) {
                    Some(index) => format!(
                        "{folder}/ may not be public, but {from}. The site's .htaccess {does} its \
                         address with {line}. {index} goes along all the same, as something links \
                         to it by its name, and web hosts send it for the folder too"
                    ),
                    None => format!(
                        "{folder}/ is left out, but {from}. The site's .htaccess {does} its address \
                         with {line}"
                    ),
                }
            } else if let Some(index) = index {
                if is_html(&index) {
                    self.missing.insert(folder, on);
                } else {
                    self.scripts.insert(index, on);
                }
                continue;
            } else if !there.is_empty() {
                format!(
                    "{folder} is a folder without a page of its own, but {from}. A DirectoryIndex in \
                     an .htaccess doesn't name {}",
                    there.join(" or ")
                )
            } else {
                let other = INDEXES.iter().map(|index| format!("{folder}/{index}"));
                let other = other.filter_map(|index| disk.other_case(&index)).next();
                let hint = other.map_or(String::new(), |other| {
                    format!(" (hint: rename {other}, as its name has to be in small letters)")
                });
                format!(
                    "{folder} is a folder without an index.html, but {from}. A web server has \
                     nothing to show there, and Alola doesn't make a list of its files{hint}"
                )
            };
            count += 1;
            if count <= NAMED {
                report.note_early(Rank::Linked, "left-out", text);
            }
        }
        if count > NAMED {
            let more = count - NAMED;
            report.note(
                "other",
                format!("{more} more links to folders that show nothing in the export"),
            );
        }
    }

    /// Links to pages that aren't made. Their titles are in menus and lists.
    fn note_dead(&self, site: &Site, report: &mut Report) {
        let failed: Vec<(String, &str)> = report
            .skipped
            .iter()
            .filter_map(|page| {
                let why = match page.why {
                    "error" => "it gave an error",
                    "closed" => CLOSED,
                    _ => return None,
                };
                Some((page.id.clone()?, why))
            })
            .collect();
        for (id, why) in failed {
            let shown = match why {
                CLOSED => "title or description",
                _ => "title",
            };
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
                    "The page {} isn't in the export, as {why}, but its {shown} may show, \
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

    /// Links to files that the export lacks, and what else was left out.
    fn note_missing(&self, site: &Site, files: &Files, report: &mut Report) {
        let is_there = |dir: &Path, path: &str| {
            !path.is_empty()
                && !path.starts_with('/')
                && path.split('/').all(|name| name != "..")
                && dir.join(path).symlink_metadata().is_ok()
        };
        let content = &site.cfg.content_dir;
        let mut own = Vec::new();
        let mut named = BTreeSet::new();
        let mut lost = Vec::new();
        for (link, on) in &self.missing {
            if draft(site, link).is_some() {
                continue;
            }
            let path = link.trim_end_matches('/');
            let from = format!("linked from {}", listed(on));
            let is_at_root = is_there(&site.root, path);
            if is_there(content, path) || is_at_root && site.root.join(path).starts_with(content) {
                report.note_early(
                    Rank::Linked,
                    "left-out",
                    format!(
                        "{path} is left out, but it is {from}. It is in the content folder, which \
                         Pico's web server keeps private (hint: move it to assets/, and change the \
                         link)"
                    ),
                );
            } else if is_at_root && files.left.has(path) {
                own.push(format!("{path} ({from})"));
                named.insert(path);
            } else if is_at_root {
                report.note_early(
                    Rank::Linked,
                    "left-out",
                    format!(
                        "{path} is left out, but it is {from}. Files with such a name or place stay \
                         private (hint: if it may be public, move it to assets/ under another name, \
                         and change the link)"
                    ),
                );
            } else {
                lost.push(format!("{link} isn't there, but it is {from}"));
            }
        }
        let count = lost.len();
        for text in lost.into_iter().take(NAMED) {
            report.note("other", text);
        }
        if count > NAMED {
            let more = count - NAMED;
            report.note(
                "other",
                format!("{more} more links to what isn't in the export"),
            );
        }
        let others = files.left.texts(&named);
        let (rank, hint) = match own.is_empty() {
            true => (Rank::Own, ""),
            false => (
                Rank::Linked,
                " (hint: if a linked file may be public, move it to assets/ under a plain name, and \
                 change the link)",
            ),
        };
        own.extend(others);
        if !own.is_empty() {
            report.note_early(
                rank,
                "left-out",
                format!(
                    "left out, as they may be private or nothing links to them: {}{hint}",
                    own.join("; ")
                ),
            );
        }
    }
}

/// Whether this is a folder in the site's own folder, but none of Pico's.
fn is_own_folder(site: &Site, disk: &Disk, path: &str) -> bool {
    let top = path.split('/').next().unwrap_or("");
    let place = site.root.join(path);
    !left_out::is_own(top)
        && !path.starts_with('/')
        && !path.is_empty()
        && path.split('/').all(|name| name != "..")
        && !place.starts_with(&site.cfg.content_dir)
        && place.symlink_metadata().is_ok_and(|meta| meta.is_dir())
        && disk.has(path)
}

/// The page that a link leads to in vain, as its name starts with `_`.
fn draft(site: &Site, link: &str) -> Option<String> {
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
