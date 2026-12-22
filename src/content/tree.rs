//! Finds content files the way Pico 2.1.4 does, and maps a URL to one.
//!
//! A URL is only ever matched against the files found by the scan, so it
//! can't reach anything outside the content folder.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};
use percent_encoding::percent_decode_str;
use unicode_normalization::UnicodeNormalization;

/// One content file.
#[derive(Debug, Clone)]
pub struct PageFile {
    /// The path under the content folder without the extension, such as
    /// `sub/page`. It is spelt as it is on disk.
    pub id: String,
    pub path: PathBuf,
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
    /// Also skips symlinks, although `root` itself may be one.
    pub fn scan(root: &Path, ext: &str) -> Result<ContentTree> {
        let mut files = Vec::new();
        scan_folder(root, root, ext, &mut files)?;
        Ok(ContentTree::new(root.to_path_buf(), files))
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
            by_id,
            by_nfc,
            depth,
        }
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

fn safe_segments(segments: impl Iterator<Item = String>) -> Option<Vec<String>> {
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
pub(crate) fn is_ignored(name: &[u8]) -> bool {
    name.starts_with(b".") || name.ends_with(b"~") || name.ends_with(b"#")
}

fn scan_folder(root: &Path, folder: &Path, ext: &str, files: &mut Vec<PageFile>) -> Result<()> {
    let cannot_read = || format!("cannot read content folder {}", folder.display());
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
        if kind.is_dir() {
            scan_folder(root, &path, ext, files)?;
        } else if kind.is_file() && name.ends_with(ext.as_bytes()) {
            let id = path
                .strip_prefix(root)?
                .to_str()
                .and_then(|relative| relative.strip_suffix(ext))
                .ok_or_else(|| anyhow!("{}: the file name is not valid UTF-8", path.display()))?
                .to_owned();
            files.push(PageFile { id, path });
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
}
