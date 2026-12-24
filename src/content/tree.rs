//! Finds content files the way Pico 2.1.4 does, and maps a URL to one.
//!
//! A URL is only ever matched against the files found by the scan, so it
//! can't reach anything outside the content folder.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result};
use percent_encoding::percent_decode_str;
use unicode_normalization::UnicodeNormalization;

use crate::real_path::shown;
use crate::windows;

/// How many files and folders are named that were left out.
const NAMED: usize = 10;

/// One content file.
#[derive(Debug, Clone)]
pub struct PageFile {
    /// The path under the content folder without the extension, such as
    /// `sub/page`. It is spelt as it is on disk.
    pub id: String,
    pub path: PathBuf,
    /// What counts in place of the text on the disk.
    pub(crate) text: Option<Arc<str>>,
}

impl PageFile {
    pub fn new(id: String, path: PathBuf) -> PageFile {
        let text = None;
        PageFile { id, path, text }
    }
}

/// The files in a content folder.
///
/// `resolve` and `resolve_decoded` answer from what the scan found. They use
/// their own copy of it, so changing `files` does not change their answers.
#[derive(Debug)]
pub struct ContentTree {
    pub root: PathBuf,
    /// Every content file, hidden and error pages included, sorted by `id`.
    pub files: Vec<PageFile>,
    /// What was left out that may hold pages, and why.
    pub warnings: Vec<String>,
    by_id: HashMap<String, PageFile>,
    /// Keyed by the composed (NFC) form of `id`. Where two ids share a form,
    /// the first in `files` is kept.
    by_nfc: HashMap<String, PageFile>,
    /// How many folders deep the deepest file is.
    depth: usize,
}

/// What a URL leads to.
#[derive(Debug)]
pub enum Resolution {
    Page(PageFile),
    /// `error_page` is the nearest `404` file, if there is one.
    NotFound {
        error_page: Option<PageFile>,
    },
}

impl ContentTree {
    /// Lists the files under `root` whose names end with `ext`.
    ///
    /// Like Pico, skips names that start with `.` or end with `~` or `#`.
    /// Also skips symlinks, although `root` itself may be one, and names that
    /// aren't UTF-8. Where these may be pages, there is a warning.
    pub fn scan(root: &Path, ext: &str) -> Result<ContentTree> {
        let (mut files, mut warnings) = (Vec::new(), Vec::new());
        scan_folder(root, root, ext, &mut files, &mut warnings)?;
        // The system gives the names in any order.
        warnings.sort();
        if warnings.len() > NAMED {
            let more = warnings.len() - NAMED;
            warnings.truncate(NAMED);
            warnings.push(format!(
                "{}: {more} more files or folders are left out",
                shown(root)
            ));
        }
        let mut tree = ContentTree::new(root.to_path_buf(), files);
        tree.warnings = warnings;
        Ok(tree)
    }

    fn new(root: PathBuf, mut files: Vec<PageFile>) -> ContentTree {
        files.sort_by(|a, b| a.id.cmp(&b.id));
        let mut by_id = HashMap::new();
        let mut by_nfc = HashMap::new();
        let mut depth = 0;
        for file in &files {
            by_id.insert(file.id.clone(), file.clone());
            by_nfc
                .entry(file.id.nfc().collect())
                .or_insert_with(|| file.clone());
            depth = depth.max(file.id.matches('/').count());
        }
        ContentTree {
            root,
            files,
            warnings: Vec::new(),
            by_id,
            by_nfc,
            depth,
        }
    }

    /// The same without the files that have one of these ids.
    pub(crate) fn without(mut self, ids: &HashSet<String>) -> ContentTree {
        self.files.retain(|file| !ids.contains(&file.id));
        ContentTree {
            warnings: self.warnings,
            ..ContentTree::new(self.root, self.files)
        }
    }

    /// The same with these texts in place of files, and with the files `shown` as if they
    /// were no drafts. Both are named by their paths from the content folder. Returns the
    /// ids of `shown` too.
    pub(crate) fn with(
        mut self,
        texts: &BTreeMap<String, String>,
        shown: &[String],
        ext: &str,
    ) -> (ContentTree, HashSet<String>) {
        if texts.is_empty() && shown.is_empty() {
            return (self, HashSet::new());
        }
        for (file, text) in texts {
            let Some(id) = file.strip_suffix(ext) else {
                continue;
            };
            let text = Some(text.as_str().into());
            match self.files.iter_mut().find(|file| file.id == id) {
                Some(file) => file.text = text,
                None => self.files.push(PageFile {
                    id: id.to_owned(),
                    path: self.root.join(file),
                    text,
                }),
            }
        }
        let mut ids = HashSet::new();
        for id in shown.iter().filter_map(|file| file.strip_suffix(ext)) {
            let names = id.split('/').map(|name| name.trim_start_matches('_'));
            let new = names.collect::<Vec<_>>().join("/");
            if self.files.iter().any(|file| file.id == id) {
                self.files.retain(|file| file.id == id || file.id != new);
            }
            for file in self.files.iter_mut().filter(|file| file.id == id) {
                file.id.clone_from(&new);
            }
            ids.insert(new);
        }
        let tree = ContentTree {
            warnings: self.warnings,
            ..ContentTree::new(self.root, self.files)
        };
        (tree, ids)
    }

    /// Finds the page for a URL path that is still percent-encoded.
    pub fn resolve(&self, url_path: &str) -> Resolution {
        match safe_url_segments(url_path) {
            Some(segments) => self.lookup(&segments.join("/")),
            None => self.not_found(""),
        }
    }

    /// Finds the page for an already decoded path, as in Pico's `?sub%2Fpage`
    /// links once decoded.
    pub fn resolve_decoded(&self, path: &str) -> Resolution {
        match safe_segments(path.split('/').map(str::to_owned)) {
            Some(segments) => self.lookup(&segments.join("/")),
            None => self.not_found(""),
        }
    }

    /// `wanted` has been checked and has no empty segments.
    fn lookup(&self, wanted: &str) -> Resolution {
        // A folder's index wins over a file of the same name.
        let index = if wanted.is_empty() {
            "index".to_owned()
        } else {
            format!("{wanted}/index")
        };
        let (page, folder) = if let Some(page) = self.find(&index) {
            (page, wanted)
        } else if let Some(page) = self.find(wanted) {
            (page, parent(wanted))
        } else {
            return self.not_found(wanted);
        };
        if is_served(&page.id) {
            Resolution::Page(page.clone())
        } else {
            self.not_found(folder)
        }
    }

    /// Looks for a `404` file in `folder`, then in each folder above it.
    fn not_found(&self, folder: &str) -> Resolution {
        // Nothing is deeper than the deepest file, so don't look there. This
        // stops a long URL from costing one lookup for each of its segments.
        let mut folder = first_segments(folder, self.depth);
        loop {
            let id = if folder.is_empty() {
                "404".to_owned()
            } else {
                format!("{folder}/404")
            };
            let error_page = self.find(&id).cloned();
            if error_page.is_some() || folder.is_empty() {
                return Resolution::NotFound { error_page };
            }
            folder = parent(folder);
        }
    }

    /// Finds a file by `id`. An exact match comes first. Failing that,
    /// composed and decomposed Unicode count as the same, because macOS may
    /// store `é` as two characters while URLs hold one.
    fn find(&self, id: &str) -> Option<&PageFile> {
        self.by_id
            .get(id)
            .or_else(|| self.by_nfc.get(&id.nfc().collect::<String>()))
    }
}

/// Decodes a URL path once and splits it into names that are safe to join to
/// a folder. Empty and `.` segments are dropped.
///
/// Returns `None` for a `..` segment, a NUL byte, an encoded `/` or bytes
/// that aren't UTF-8. It does not check for symlinks.
pub fn safe_url_segments(url_path: &str) -> Option<Vec<String>> {
    let mut decoded = Vec::new();
    for segment in url_path.split('/') {
        let segment = percent_decode_str(segment).decode_utf8().ok()?;
        if segment.contains('/') {
            return None;
        }
        decoded.push(segment.into_owned());
    }
    safe_segments(decoded.into_iter())
}

pub(crate) fn safe_segments(segments: impl Iterator<Item = String>) -> Option<Vec<String>> {
    segments
        .filter(|segment| !segment.is_empty() && segment != ".")
        .map(|segment| (segment != ".." && !segment.contains('\0')).then_some(segment))
        .collect()
}

/// Names starting with `_` are hidden, and `404` files are error pages.
fn is_served(id: &str) -> bool {
    !id.split('/').any(|name| name.starts_with('_')) && id.rsplit('/').next() != Some("404")
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(parent, _)| parent)
}

/// The first `count` segments of `path`.
fn first_segments(path: &str, count: usize) -> &str {
    let Some(last) = count.checked_sub(1) else {
        return "";
    };
    match path.match_indices('/').nth(last) {
        Some((end, _)) => &path[..end],
        None => path,
    }
}

/// Hidden files, and those that editors keep for themselves.
pub fn is_ignored(name: &[u8]) -> bool {
    name.starts_with(b".") || name.ends_with(b"~") || name.ends_with(b"#")
}

/// The `id` of a content file, or `None` if its name isn't UTF-8.
fn page_id(root: &Path, path: &Path, ext: &str) -> Option<String> {
    let inside: Option<Vec<&str>> = path
        .strip_prefix(root)
        .ok()?
        .iter()
        .map(|name| name.to_str())
        .collect();
    let inside = inside?.join("/");
    inside.strip_suffix(ext).map(str::to_owned)
}

fn scan_folder(
    root: &Path,
    folder: &Path,
    ext: &str,
    files: &mut Vec<PageFile>,
    warnings: &mut Vec<String>,
) -> Result<()> {
    let cannot_read = || format!("cannot read content folder {}", shown(folder));
    for entry in fs::read_dir(folder).with_context(cannot_read)? {
        let entry = entry.with_context(cannot_read)?;
        let name = entry.file_name();
        let name = name.as_encoded_bytes();
        if is_ignored(name) {
            continue;
        }
        // This does not follow links, so a link is neither a folder nor a file.
        let kind = entry.file_type().with_context(cannot_read)?;
        let path = entry.path();
        let is_page = name.ends_with(ext.as_bytes());
        let is_odd = entry.file_name().to_str().is_some_and(windows::is_odd_here);
        if is_odd && (is_page || kind.is_dir()) {
            warnings.push(format!(
                "{}: left out, as Windows reads this name in another way (hint: rename it)",
                shown(&path)
            ));
        } else if kind.is_dir() {
            scan_folder(root, &path, ext, files, warnings)?;
        } else if kind.is_file() && is_page {
            match page_id(root, &path, ext) {
                Some(id) => files.push(PageFile {
                    id,
                    path,
                    text: None,
                }),
                None => warnings.push(format!(
                    "{}: left out, as its name is not valid UTF-8",
                    shown(&path)
                )),
            }
        } else if kind.is_symlink() && (is_page || path.is_dir()) {
            warnings.push(format!(
                "{}: left out, as links in the content are not followed (hint: put the file or \
                 folder itself there)",
                shown(&path)
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Only Linux can hold both forms of a name on disk, so this skips the scan.
    #[test]
    fn exact_match_beats_the_other_unicode_form() {
        let composed = "caf\u{e9}";
        let decomposed = "cafe\u{301}";
        let files = [composed, decomposed]
            .map(|id| PageFile {
                id: id.to_owned(),
                path: PathBuf::from(id),
                text: None,
            })
            .to_vec();
        let tree = ContentTree::new(PathBuf::new(), files);
        for id in [composed, decomposed] {
            match tree.resolve_decoded(id) {
                Resolution::Page(page) => assert_eq!(page.id, id),
                other => panic!("expected page {id}, got {other:?}"),
            }
        }
    }

    /// macOS can't have such a file, so this isn't tested with a real one there.
    #[cfg(unix)]
    #[test]
    fn a_name_that_is_not_utf8_gives_no_id() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let id = |name: &[u8]| page_id(Path::new("/c"), Path::new(OsStr::from_bytes(name)), ".md");
        assert_eq!(id(b"/c/sub/a.md").as_deref(), Some("sub/a"));
        assert_eq!(id(b"/c/caf\xe9.md"), None);
        assert_eq!(id(b"/c/d\xe9/a.md"), None);
    }
}
