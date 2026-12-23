//! Which files an export takes: all of the site's folder, whatever their names, and
//! whether or not something links to them. What shouldn't be public is for the
//! owner to take out. Only what a site doesn't show stays behind:
//!
//! - Pico with its settings and plugins, what Composer and npm bring, the sources
//!   of the pages, and the templates and settings of the themes.
//! - PHP files.
//! - Hidden files and folders, and what systems leave in folders.
//!
//! Links on the disk aren't followed, as they could lead anywhere.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, DirEntry};
use std::io;
use std::path::{Path, PathBuf};

use crate::left_out::{self, is_php};
use crate::real_path::real_path;
use crate::site::Site;
use crate::static_files::{Wanted, is_html, open_own, read_file};
use crate::windows;

/// The names of a folder's own page: the first that is there.
pub(super) const INDEXES: [&str; 2] = ["index.html", "index.htm"];

/// What is in the site's folder.
#[derive(Default)]
pub(super) struct Found {
    /// By their address in the export.
    pub(super) files: BTreeMap<String, Wanted>,
    pub(super) unread: Vec<String>,
    /// Links on the disk.
    pub(super) links: Vec<String>,
    /// PHP files, which stay behind. Without Pico's.
    pub(super) php: BTreeSet<String>,
}

/// A folder to look through.
struct Folder {
    /// The site's folder, or one that has an address of its own.
    top: PathBuf,
    /// The way from there.
    names: Vec<String>,
    address: String,
}

/// What systems leave in folders. It is nothing of the owner's.
pub(super) fn is_litter(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let names = [
        ".ds_store",
        "__macosx",
        "desktop.ini",
        "ehthumbs.db",
        "thumbs.db",
    ];
    names.contains(&&*name) || name.starts_with("._")
}

pub(super) fn entries(folder: &Path) -> io::Result<Vec<DirEntry>> {
    let mut entries = fs::read_dir(folder)?.collect::<io::Result<Vec<_>>>()?;
    entries.sort_by_key(DirEntry::file_name);
    Ok(entries)
}

pub(super) fn find(site: &Site) -> io::Result<Found> {
    let root = real_path(&site.root)?;
    let content = real_path(&site.cfg.content_dir)?;
    // Windows also finds `Content`, and then the paths below have that name.
    let own = |name: &str| {
        let folder = root.join(name);
        let real = real_path(&folder).ok().filter(|_| cfg!(windows));
        real.unwrap_or(folder)
    };
    let (pages, themes) = (own("content"), own("themes"));
    // The settings can give the theme and `assets/` another address.
    let served: Vec<(String, &Path)> = site.files.places().collect();
    let is_served = |path: &Path| served.iter().any(|(_, dir)| path.starts_with(dir));
    // Of Pico's own folders, only what the settings name is the site's.
    let is_picos = |path: &Path| {
        let mut names = path.strip_prefix(&root).into_iter().flatten();
        let top = names.next().and_then(|name| name.to_str()).unwrap_or("");
        let top = &*windows::as_known(top);
        (left_out::is_own(top) || ["auth.json", "node_modules"].contains(&top))
            && ![&pages, &themes].iter().any(|own| path.starts_with(own))
            && (content == root || !path.starts_with(&content) && !content.starts_with(path))
            && !is_served(path)
    };
    let is_left = |path: &Path, name: &str, is_folder: bool| {
        let is_in = |folder: &Path| path.starts_with(folder);
        if name.starts_with('.') || is_litter(name) || is_picos(path) {
            return true;
        }
        if is_folder {
            return false;
        }
        (is_in(&content) || is_in(&pages)) && name.ends_with(&site.cfg.content_ext)
            || (is_in(&themes) || is_in(&site.files.theme_dir)) && is_template(path, name)
    };
    let mut found = Found::default();
    let tops = served.iter().map(|(address, dir)| (&**address, *dir));
    for (address, top) in tops.chain([("", &*root)]) {
        let mut folders = vec![Folder {
            top: top.to_owned(),
            names: Vec::new(),
            address: address.to_owned(),
        }];
        while let Some(folder) = folders.pop() {
            let place = folder
                .names
                .iter()
                .fold(folder.top.clone(), |path, name| path.join(name));
            let entries = match entries(&place) {
                Err(_) if !folder.names.is_empty() => {
                    found.unread.push(folder.address + "/");
                    continue;
                }
                entries => entries?,
            };
            for entry in entries {
                let (path, kind) = (entry.path(), entry.file_type()?);
                let name = entry.file_name().to_string_lossy().into_owned();
                if is_left(&path, &name, kind.is_dir()) {
                    continue;
                }
                let address = match &*folder.address {
                    "" => name.clone(),
                    above => format!("{above}/{name}"),
                };
                if windows::is_odd_here(&name) {
                    let end = if kind.is_dir() { "/" } else { "" };
                    found.unread.push(address + end);
                    continue;
                }
                if !kind.is_dir() && is_php(&name) {
                    found.php.insert(address);
                    continue;
                }
                if kind.is_symlink() {
                    // Those of the settings have been followed.
                    let real = real_path(&path).unwrap_or_default();
                    if !is_served(&real) && real != content {
                        found.links.push(address);
                    }
                    continue;
                }
                let mut names = folder.names.clone();
                names.push(name);
                if kind.is_dir() {
                    if !served
                        .iter()
                        .any(|known| *known == (address.clone(), &*path))
                    {
                        folders.push(Folder {
                            top: folder.top.clone(),
                            names,
                            address,
                        });
                    }
                    continue;
                }
                let wanted = Wanted::own(&folder.top, names);
                if found.files.contains_key(&address) {
                    continue;
                }
                match open_own(&wanted) {
                    Ok(Some(_)) => {
                        found.files.insert(address, wanted);
                    }
                    _ => found.unread.push(address),
                }
            }
        }
    }
    Ok(found)
}

/// Whether a file of a theme is for Pico. Old themes have templates that end like a
/// page.
fn is_template(path: &Path, name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let has_twig = || {
        let text = read_file(path).unwrap_or_default();
        text.windows(2).any(|two| two == b"{{" || two == b"{%")
    };
    [".twig", ".yml", ".yaml"]
        .iter()
        .any(|ending| name.ends_with(ending))
        || is_html(&name) && has_twig()
}
