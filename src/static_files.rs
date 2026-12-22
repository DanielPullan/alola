//! The files that are sent as they are: those of the active theme, and the
//! site's assets. Nothing else on the disk can be reached from here.

use std::fs::{self, File, Metadata};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::config::Config;
use crate::content::safe_url_segments;

/// Never sent, whatever the site says. A name with one of these in the middle,
/// such as `index.twig.bak`, is a copy of such a file.
const PRIVATE: [&str; 13] = [
    ".twig", ".yml", ".yaml", ".md", ".php", ".php3", ".php4", ".php5", ".php7", ".php8", ".phps",
    ".phtml", ".phar",
];

/// Composer's own files, which name what a site has installed. The last one
/// holds passwords.
const COMPOSER: [&str; 3] = ["composer.json", "composer.lock", "auth.json"];

/// Where a request leads.
#[derive(Debug, PartialEq)]
pub(crate) enum Target {
    /// Not here, so it may be a page. The path is still encoded, and has no
    /// base path any more.
    Page(String),
    /// Perhaps a file, but surely no page.
    File(Wanted),
    /// Neither.
    Nothing,
}

/// A file someone asked for. `names` are not checked yet.
#[derive(Debug, PartialEq)]
pub(crate) struct Wanted {
    folder: PathBuf,
    names: Vec<String>,
}

/// A file which may be sent.
#[derive(Debug)]
pub(crate) struct StaticFile {
    pub(crate) file: File,
    pub(crate) length: u64,
    pub(crate) modified: Option<SystemTime>,
    pub(crate) content_type: &'static str,
}

#[derive(Debug)]
pub(crate) struct StaticFiles {
    /// The path of the site's base URL, decoded.
    base: Vec<String>,
    folders: Vec<Folder>,
    /// What the names of content files end with, in lower case.
    content_ext: String,
}

#[derive(Debug)]
struct Folder {
    /// Its path on the web below the base, decoded. Never empty.
    names: Vec<String>,
    /// Its real place, without links.
    dir: PathBuf,
}

impl StaticFiles {
    /// The URLs are those in the site's pages, without the base URL if they
    /// are under it.
    pub(crate) fn new(
        root: &Path,
        cfg: &Config,
        (theme_dir, theme_url): (&Path, &str),
        assets_url: &str,
        warnings: &mut Vec<String>,
    ) -> io::Result<StaticFiles> {
        let (host, path) = split_url(cfg.base_url.as_deref().unwrap_or(""));
        let base = safe_url_segments(path).unwrap_or_default();
        let mut folders = Vec::new();
        let mut add = |setting: &str, url: &str, dir: PathBuf| match url_names(url, host, &base) {
            Ok(names) => folders.push(Folder { names, dir }),
            Err(why) => warnings.push(format!(
                "setting \"{setting}\": the files under {url} are not served, because {why}"
            )),
        };
        add("themes_url", theme_url, theme_dir.canonicalize()?);

        let setting = Path::new(cfg.raw["assets_dir"].as_str().unwrap_or("assets"));
        // Most sites without assets have no such folder.
        if let Ok(dir) = setting.canonicalize()
            && dir.is_dir()
        {
            let root = root.canonicalize()?;
            let config = root.join("config");
            let config = config.canonicalize().unwrap_or(config);
            let why = if dir == root {
                Some("is the whole site")
            } else if !dir.starts_with(&root) {
                Some("is outside the site")
            } else if dir.starts_with(config) {
                Some("holds the site's settings")
            } else {
                None
            };
            match why {
                Some(why) => warnings.push(format!(
                    "setting \"assets_dir\": the files in {} are not served, because it {why}",
                    setting.display()
                )),
                None => add("assets_url", assets_url, dir),
            }
        }
        // The longest first, as one folder may be inside the other.
        folders.sort_by_key(|folder| std::cmp::Reverse(folder.names.len()));
        Ok(StaticFiles {
            base,
            folders,
            content_ext: cfg.content_ext.to_lowercase(),
        })
    }

    /// Finds out what a path means. It is still percent-encoded.
    pub(crate) fn target(&self, path: &str) -> Target {
        let path = without_base(path, &self.base);
        let Some(mut names) = safe_url_segments(path) else {
            return Target::Nothing;
        };
        let Some(folder) = self.folders.iter().find(|f| names.starts_with(&f.names)) else {
            return Target::Page(path.to_owned());
        };
        let names = names.split_off(folder.names.len());
        // A path with a `/` at the end is a folder.
        if names.is_empty() || path.ends_with('/') {
            return Target::Nothing;
        }
        Target::File(Wanted {
            folder: folder.dir.clone(),
            names,
        })
    }

    /// Opens the file, or gives `None` if there is none that may be sent.
    ///
    /// A link could take the place of a file or a folder at any time. So the
    /// way to the file is checked before and after opening it, and both times
    /// it must be the way to what was opened.
    pub(crate) fn open(&self, wanted: &Wanted) -> io::Result<Option<StaticFile>> {
        if wanted.names.iter().any(|name| name.contains('\\')) {
            return Ok(None);
        }
        match self.open_with(wanted, |path| File::open(path)) {
            Err(e) => match e.kind() {
                ErrorKind::NotFound
                | ErrorKind::NotADirectory
                | ErrorKind::InvalidFilename
                | ErrorKind::InvalidInput => Ok(None),
                _ => Err(e),
            },
            found => found,
        }
    }

    /// Tests use an `open` which moves files about.
    fn open_with(
        &self,
        wanted: &Wanted,
        open: impl FnOnce(&Path) -> io::Result<File>,
    ) -> io::Result<Option<StaticFile>> {
        let Some(before) = way_to(wanted)? else {
            return Ok(None);
        };
        let path: PathBuf = std::iter::once(wanted.folder.as_path())
            .chain(wanted.names.iter().map(Path::new))
            .collect();
        // The names as they are on disk. macOS finds `a.yml` as `A.YML` too.
        let real = path.canonicalize()?;
        let Some(name) = self.public_name(&real, &wanted.folder) else {
            return Ok(None);
        };
        let content_type = content_type(name);
        let file = open(&path)?;
        let meta = file.metadata()?;
        let after = way_to(wanted)?;
        if after.as_ref() != Some(&before) || before.last() != Some(&identity(&meta)) {
            return Ok(None);
        }
        Ok(Some(StaticFile {
            file,
            length: meta.len(),
            modified: meta.modified().ok(),
            content_type,
        }))
    }

    /// The name of the file, if visitors may have it.
    fn public_name<'a>(&self, path: &'a Path, folder: &Path) -> Option<&'a str> {
        let inside = path.strip_prefix(folder).ok()?;
        let mut last = None;
        for name in inside {
            let name = name.to_str()?;
            if name.starts_with(['.', '_']) {
                return None;
            }
            last = Some(name);
        }
        last.filter(|name| !self.is_private(name))
    }

    fn is_private(&self, name: &str) -> bool {
        let name = name.to_lowercase();
        // `part` ends there, or something which isn't a word follows.
        let holds = |part: &str| {
            let mut found = name.match_indices(part);
            found.any(|(at, _)| !name[at + part.len()..].starts_with(char::is_alphanumeric))
        };
        PRIVATE.into_iter().any(holds)
            || (!self.content_ext.is_empty() && holds(&self.content_ext))
            || COMPOSER.into_iter().any(|own| {
                let rest = name.strip_prefix(own);
                rest.is_some_and(|rest| !rest.starts_with(char::is_alphanumeric))
            })
    }
}

/// What each step on the way to a file is, the file itself last. `None` if
/// there is a link among them, or no file at the end.
fn way_to(wanted: &Wanted) -> io::Result<Option<Vec<Identity>>> {
    let mut path = wanted.folder.clone();
    let mut meta = fs::symlink_metadata(&path)?;
    let mut way = vec![identity(&meta)];
    for name in &wanted.names {
        if !meta.is_dir() {
            return Ok(None);
        }
        path.push(name);
        meta = fs::symlink_metadata(&path)?;
        way.push(identity(&meta));
    }
    Ok(meta.is_file().then_some(way))
}

/// Tells one file from another.
#[cfg(unix)]
type Identity = (u64, u64);

#[cfg(unix)]
fn identity(meta: &Metadata) -> Identity {
    use std::os::unix::fs::MetadataExt;
    (meta.dev(), meta.ino())
}

/// The standard library has nothing better on other systems.
#[cfg(not(unix))]
type Identity = (u64, Option<SystemTime>);

#[cfg(not(unix))]
fn identity(meta: &Metadata) -> Identity {
    (meta.len(), meta.created().ok())
}

/// The host of a URL, if it names one, and its path.
fn split_url(url: &str) -> (Option<&str>, &str) {
    let rest = match url.split_once("://") {
        Some((_, rest)) => rest,
        None => match url.strip_prefix("//") {
            Some(rest) => rest,
            None => return (None, until_query(url)),
        },
    };
    let (host, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    (Some(host), until_query(path))
}

fn until_query(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or("")
}

/// The path of a folder's URL below `base`, or why it can't be served.
fn url_names(url: &str, host: Option<&str>, base: &[String]) -> Result<Vec<String>, &'static str> {
    let (own_host, path) = split_url(url);
    if let Some(own) = own_host
        && !host.is_some_and(|host| host.eq_ignore_ascii_case(own))
    {
        return Err("that is not under the site's base_url");
    }
    let mut names = safe_url_segments(path).ok_or("that is not a plain path")?;
    if path.starts_with('/') && names.starts_with(base) {
        names.drain(..base.len());
    }
    if names.is_empty() {
        return Err("the site's pages are there");
    }
    Ok(names)
}

/// Takes the names in `base` off the front of an encoded path. If they aren't
/// there, a proxy may have done so already.
fn without_base<'a>(path: &'a str, base: &[String]) -> &'a str {
    let mut rest = path;
    for name in base {
        let start = rest.trim_start_matches('/');
        let end = start.find('/').unwrap_or(start.len());
        match safe_url_segments(&start[..end]) {
            Some(found) if found.iter().eq([name]) => rest = &start[end..],
            _ => return path,
        }
    }
    if rest.is_empty() { "/" } else { rest }
}

fn content_type(name: &str) -> &'static str {
    let ext = name.rsplit_once('.').map_or("", |(_, ext)| ext);
    match &*ext.to_ascii_lowercase() {
        "css" => "text/css",
        "js" | "mjs" => "text/javascript",
        "json" | "map" => "application/json",
        "webmanifest" => "application/manifest+json",
        "wasm" => "application/wasm",
        "html" | "htm" => "text/html",
        "txt" => "text/plain; charset=utf-8",
        "csv" => "text/csv; charset=utf-8",
        "ics" => "text/calendar; charset=utf-8",
        "vtt" => "text/vtt",
        "xml" => "application/xml",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "apng" => "image/apng",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "eot" => "application/vnd.ms-fontobject",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "wav" => "audio/wav",
        "ogg" | "oga" => "audio/ogg",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "ogv" => "video/ogg",
        _ => "application/octet-stream",
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    /// Someone who may write to the folder puts a link into the way between
    /// the check and the opening, and perhaps takes it away again.
    #[test]
    fn a_link_which_comes_after_the_check_is_not_followed() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().canonicalize().unwrap();
        for folder in ["assets/sub", "secret"] {
            fs::create_dir_all(dir.join(folder)).unwrap();
        }
        fs::write(dir.join("assets/sub/a.txt"), "asset").unwrap();
        fs::write(dir.join("secret/a.txt"), "SECRET").unwrap();
        let files = StaticFiles {
            base: Vec::new(),
            folders: Vec::new(),
            content_ext: ".md".into(),
        };
        let wanted = Wanted {
            folder: dir.join("assets"),
            names: vec!["sub".into(), "a.txt".into()],
        };
        let text = |found: Option<StaticFile>| io::read_to_string(found?.file).ok();
        let found = files.open_with(&wanted, |path| File::open(path)).unwrap();
        assert_eq!(text(found).as_deref(), Some("asset"));

        let away = dir.join("away");
        for (swapped, target) in [
            (dir.join("assets"), dir.clone()),
            (dir.join("assets/sub"), dir.join("secret")),
            (dir.join("assets/sub/a.txt"), dir.join("secret/a.txt")),
        ] {
            if swapped.ends_with("assets") {
                fs::create_dir(dir.join("sub")).unwrap();
                fs::write(dir.join("sub/a.txt"), "SECRET").unwrap();
            }
            for goes_again in [false, true] {
                let restore = || {
                    fs::remove_file(&swapped).unwrap();
                    fs::rename(&away, &swapped).unwrap();
                };
                let mut read = String::new();
                let found = files.open_with(&wanted, |path| {
                    fs::rename(&swapped, &away).unwrap();
                    symlink(&target, &swapped).unwrap();
                    let file = File::open(path);
                    read = fs::read_to_string(path)?;
                    if goes_again {
                        restore();
                    }
                    file
                });
                assert_eq!(read, "SECRET");
                assert_eq!(text(found.unwrap()), None, "{swapped:?} {goes_again}");
                if !goes_again {
                    restore();
                }
            }
        }
    }
}
