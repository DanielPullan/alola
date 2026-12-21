//! Finds content files the way Pico 2.1.4 does, and maps a URL to one.
//!
//! A URL is only ever matched against the files found by the scan, so it
//! can't reach anything outside the content folder.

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
#[derive(Debug)]
pub struct ContentTree {
    pub root: PathBuf,
    /// Every content file, hidden and error pages included, sorted by `id`.
    pub files: Vec<PageFile>,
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
        files.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(ContentTree {
            root: root.to_path_buf(),
            files,
        })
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
    fn not_found(&self, mut folder: &str) -> Resolution {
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
        self.files
            .iter()
            .find(|file| file.id == id)
            .or_else(|| self.files.iter().find(|file| file.id.nfc().eq(id.nfc())))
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

fn scan_folder(root: &Path, folder: &Path, ext: &str, files: &mut Vec<PageFile>) -> Result<()> {
    let cannot_read = || format!("cannot read content folder {}", folder.display());
    for entry in fs::read_dir(folder).with_context(cannot_read)? {
        let entry = entry.with_context(cannot_read)?;
        let name = entry.file_name();
        let name = name.as_encoded_bytes();
        if name.starts_with(b".") || name.ends_with(b"~") || name.ends_with(b"#") {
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
