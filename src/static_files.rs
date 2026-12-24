//! The files that are sent as they are: those of the active theme, and the
//! site's assets. Nothing else on the disk can be reached from here.

use std::collections::BTreeSet;
use std::fs::{self, DirEntry, File, Metadata};
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use percent_encoding::utf8_percent_encode;

use crate::config::Config;
use crate::content::{URL_ENCODED, safe_url_segments};
use crate::htaccess::{Access, Known, Rules, Top, Verdict, by_folder, unread_warning};
use crate::private_names::{folded, is_never_sent};
use crate::real_path::{real_path, shown};
use crate::windows;

/// How many folders deep a file can be, and how long a name on any system, in units
/// of UTF-16. Looking for an `.htaccess` at each level of a longer address takes time.
const DEPTH: usize = 64;
const NAME: usize = 255;

/// Where a request leads.
#[derive(Debug, PartialEq)]
pub(crate) enum Target {
    /// Not here, so it may be a page. The path is still encoded, and has no
    /// base path any more.
    Page(String),
    /// Under a served folder, so perhaps a file, but surely no page. If the
    /// file can't be sent, the answer is the site's 404, whatever the query.
    /// Everywhere else a query can name a page, as in Pico: `/none?about`
    /// shows the page `about`.
    File(Wanted),
    /// Neither, with the same rule for the query. Also for a path which is
    /// unsafe or can't be decoded, wherever it leads.
    Nothing,
}

/// A file someone asked for. `names` are not checked yet.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Wanted {
    folder: PathBuf,
    names: Vec<String>,
}

impl Wanted {
    /// A file for an export, below a folder which has no links in it.
    pub(crate) fn own(folder: &Path, names: Vec<String>) -> Wanted {
        Wanted {
            folder: folder.to_owned(),
            names,
        }
    }

    /// The same file with the names that it has on the disk. `real` is its real place.
    fn on_disk(&self, real: &Path) -> Option<Wanted> {
        let names = real.strip_prefix(&self.folder).ok()?.iter();
        let names = names.map(|name| name.to_str().map(str::to_owned));
        Some(Wanted {
            folder: self.folder.clone(),
            names: names.collect::<Option<_>>()?,
        })
    }

    /// Its real place.
    fn path(&self) -> PathBuf {
        let names = self.names.iter().map(Path::new);
        std::iter::once(&*self.folder).chain(names).collect()
    }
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
    /// The site's folder, without links.
    root: PathBuf,
    known: Known,
    pub(crate) theme_dir: PathBuf,
    /// What the names of content files end with, folded.
    content_ext: String,
    unread: Mutex<Unread>,
}

/// What to log about each `.htaccess` that can't be read, once.
#[derive(Debug, Default)]
struct Unread {
    said: BTreeSet<String>,
    news: Vec<String>,
}

/// What can be sent.
#[derive(Default)]
struct Served {
    /// By their addresses.
    files: Vec<String>,
    /// The files that the site's own `.htaccess` closes, with the line that
    /// does. It is empty for a rule about names.
    closed_at_top: Vec<(String, String)>,
    /// Whether that file could close more of them.
    is_unclear: bool,
}

#[derive(Debug)]
struct Folder {
    /// Its path on the web below the base, decoded. Never empty.
    names: Vec<String>,
    /// Its real place, without links.
    dir: PathBuf,
    /// Those between the site's folder and this one, whose `.htaccess` counts here too.
    above: Vec<PathBuf>,
}

impl StaticFiles {
    /// The URLs are those in the site's pages, without the base URL if they
    /// are under it. `theme_dir` has no links in it.
    pub(crate) fn new(
        root: &Path,
        cfg: &Config,
        (theme_dir, theme_url): (&Path, &str),
        assets_url: &str,
        warnings: &mut Vec<String>,
    ) -> io::Result<StaticFiles> {
        let (host, path) = split_url(cfg.base_url.as_deref().unwrap_or(""));
        let base = safe_url_segments(path).unwrap_or_default();
        let site = real_path(root).unwrap_or(root.to_owned());
        let mut folders = Vec::new();
        let mut add = |setting: &str, url: &str, dir: PathBuf| match url_names(url, host, &base) {
            Ok(names) => folders.push(Folder {
                above: above(&site, &names, &dir),
                names,
                dir,
            }),
            Err(why) => warnings.push(format!(
                "setting \"{setting}\": the files under {url} are not served, because {why}"
            )),
        };
        add("themes_url", theme_url, theme_dir.to_owned());

        let setting = Path::new(cfg.raw["assets_dir"].as_str().unwrap_or("assets"));
        // Most sites without assets have no such folder.
        if let Ok(dir) = real_path(setting)
            && dir.is_dir()
        {
            let given = setting.strip_prefix(root).unwrap_or(Path::new(""));
            let root = real_path(root)?;
            let real = |name: &str| {
                let folder = root.join(name);
                real_path(&folder).unwrap_or(folder)
            };
            let config = real("config");
            let inside = dir.strip_prefix(&root).unwrap_or(Path::new(""));
            let why = if dir == root {
                Some("is the whole site")
            } else if !dir.starts_with(&root) {
                Some("is outside the site")
            } else if dir.starts_with(&config) || config.starts_with(&dir) {
                Some("holds the site's settings")
            } else if real("themes").starts_with(&dir) {
                Some("holds the site's themes")
            } else if is_hidden(given) || is_hidden(inside) {
                Some("has a part that starts with `.`")
            } else {
                None
            };
            match why {
                Some(why) => warnings.push(format!(
                    "setting \"assets_dir\": the files in {} are not served, because it {why}",
                    shown(setting)
                )),
                None => add("assets_url", assets_url, dir),
            }
        }
        // The longest first, as one folder may be inside the other.
        folders.sort_by_key(|folder| std::cmp::Reverse(folder.names.len()));
        Ok(StaticFiles {
            base,
            folders,
            theme_dir: theme_dir.to_owned(),
            root: site,
            known: Known::default(),
            content_ext: folded(&cfg.content_ext),
            unread: Mutex::default(),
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

    /// The folders and files that an `.htaccess` closes, or may close, by their
    /// paths from the site's folder `root`. Those of folders end with `/`.
    pub(crate) fn closed(&self, root: &Path) -> Vec<(String, Access)> {
        let root = real_path(root).unwrap_or(root.to_owned());
        let mut found = Vec::new();
        let served = self.all().unwrap_or_default();
        let open = served.files.iter().map(String::as_str);
        let at_top = by_folder(&served.closed_at_top, open);
        found.extend(at_top.into_keys().map(|name| (name, Access::Closed)));
        if served.is_unclear {
            found.push((".htaccess".into(), Access::Unclear));
        }
        for folder in &self.folders {
            // The files of a folder that can't be read aren't sent anyway.
            for dir in &folder.above {
                let rules = self.rules(dir);
                let path = dir.strip_prefix(&root).unwrap_or(dir);
                let entry = (shown(path) + "/", rules.folder);
                if rules.folder != Access::Open && rules.unread.is_none() && !found.contains(&entry)
                {
                    found.push(entry);
                }
            }
            let below = self.names_below(folder).unwrap_or_default();
            for Closed {
                names,
                is_folder,
                access,
            } in below.closed
            {
                let end = if is_folder { "/" } else { "" };
                let path = names
                    .iter()
                    .fold(folder.dir.clone(), |path, name| path.join(name));
                let path = path.strip_prefix(&root).unwrap_or(&path);
                if is_folder || self.has_public_name(&names) {
                    found.push((shown(path) + end, access));
                }
            }
        }
        found
    }

    /// What the site's own `.htaccess` says now.
    pub(crate) fn top(&self) -> Arc<Top> {
        let top = self.known.top(&self.root);
        if let Some(warning) = &top.unread {
            self.note(warning);
        }
        top
    }

    /// What the `.htaccess` in a folder of the site says.
    fn rules(&self, folder: &Path) -> Rules {
        let rules = Rules::of(folder);
        if let Some(why) = &rules.unread {
            let inside = shown(folder.strip_prefix(&self.root).unwrap_or(folder));
            self.note(&unread_warning(&format!("{inside}/"), why));
        }
        rules
    }

    fn note(&self, warning: &str) {
        let mut unread = self.unread.lock().unwrap_or_else(PoisonError::into_inner);
        if unread.said.insert(warning.to_owned()) {
            unread.news.push(warning.to_owned());
        }
    }

    /// Whether nobody gets the page that this is about.
    pub(crate) fn is_shut(&self, verdict: &Verdict) -> bool {
        if let Some(warning) = &verdict.unread {
            self.note(warning);
        }
        verdict.access == Access::Closed
    }

    /// The warnings about an `.htaccess` that can't be read, each only once.
    pub(crate) fn news(&self) -> Vec<String> {
        let mut unread = self.unread.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut unread.news)
    }

    /// All of them so far.
    pub(crate) fn said(&self) -> Vec<String> {
        let unread = self.unread.lock().unwrap_or_else(PoisonError::into_inner);
        unread.said.iter().cloned().collect()
    }

    /// The folders that are served, each with its address without the first `/`.
    pub(crate) fn places(&self) -> impl Iterator<Item = (String, &Path)> {
        let folders = self.folders.iter();
        folders.map(|folder| (folder.names.join("/"), &*folder.dir))
    }

    /// Every file that visitors can get, by its address without the first `/`,
    /// not encoded.
    fn all(&self) -> io::Result<Served> {
        let top = self.top();
        let mut found = Served {
            is_unclear: !top.unclear.is_empty(),
            ..Served::default()
        };
        for folder in &self.folders {
            let below = self.names_below(folder)?;
            for names in below.files {
                let wanted = Wanted {
                    folder: folder.dir.clone(),
                    names,
                };
                if !self.has_public_name(&wanted.names) {
                    continue;
                }
                let path: Vec<String> = folder.names.iter().chain(&wanted.names).cloned().collect();
                let encoded: Vec<String> = path
                    .iter()
                    .map(|name| utf8_percent_encode(name, URL_ENCODED).to_string())
                    .collect();
                // Another folder can have the same address.
                if self.target(&format!("/{}", encoded.join("/"))) == Target::File(wanted) {
                    let path = path.join("/");
                    let verdict = top.file(&path);
                    found.is_unclear |= verdict.access == Access::Unclear;
                    match verdict.access {
                        // It has a warning of its own.
                        Access::Closed if verdict.unread.is_some() => {}
                        Access::Closed => {
                            let line = verdict.line.unwrap_or_default();
                            found.closed_at_top.push((path, line));
                        }
                        _ => found.files.push(path),
                    }
                }
            }
        }
        Ok(found)
    }

    /// Looks through a folder. Links are left out, and so are names that aren't
    /// UTF-8.
    fn names_below(&self, folder: &Folder) -> io::Result<Below> {
        let mut found = Below::default();
        let above = folder.above.iter();
        let above = above.fold(Rules::default(), |rules, dir| rules.with(&self.rules(dir)));
        let mut folders = vec![(folder.dir.clone(), Vec::<String>::new(), Rc::new(above))];
        while let Some((dir, before, mut rules)) = folders.pop() {
            let entries = match fs::read_dir(&dir) {
                // Its files aren't sent anyway.
                Err(_) if !before.is_empty() => continue,
                entries => entries?.collect::<io::Result<Vec<_>>>()?,
            };
            let is_rules = |entry: &DirEntry| {
                entry.file_name().to_str().map(windows::as_known).as_deref() == Some(".htaccess")
            };
            if entries.iter().any(is_rules) {
                let before_it = rules.folder;
                let own = self.rules(&dir);
                rules = Rc::new(rules.with(&own));
                // One that can't be read has a warning of its own.
                if rules.folder > before_it && own.unread.is_none() {
                    found.closed.push(Closed {
                        names: before.clone(),
                        is_folder: true,
                        access: rules.folder,
                    });
                }
            }
            for entry in entries {
                let Ok(name) = entry.file_name().into_string() else {
                    continue;
                };
                let kind = entry.file_type()?;
                // What is in them is hidden too, and `.git` holds many files.
                if name.starts_with('.') || kind.is_symlink() || windows::is_odd_here(&name) {
                    continue;
                }
                let access = rules.file(&name);
                let mut names = before.clone();
                names.push(name);
                if kind.is_dir() {
                    folders.push((entry.path(), names, rules.clone()));
                } else if !kind.is_file() {
                    continue;
                } else if access == Access::Open {
                    found.files.push(names);
                } else if rules.folder == Access::Open {
                    found.closed.push(Closed {
                        names,
                        is_folder: false,
                        access,
                    });
                }
            }
        }
        found.files.sort();
        found.closed.sort();
        Ok(found)
    }

    /// Whether the file is one of the theme's.
    pub(crate) fn is_of_theme(&self, wanted: &Wanted) -> bool {
        wanted.folder == self.theme_dir
    }

    fn has_public_name(&self, names: &[String]) -> bool {
        let inside: PathBuf = names.iter().collect();
        !names.iter().any(|name| name.contains('\\'))
            && self.public_name(&inside, Path::new("")).is_some()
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
        let is_long = |name: &String| name.len() > NAME && name.encode_utf16().count() > NAME;
        if wanted.names.len() > DEPTH || wanted.names.iter().any(is_long) {
            return Ok(None);
        }
        // Before anything on the disk is asked for such a name.
        if wanted.names.iter().any(|name| windows::is_odd_here(name)) {
            return Ok(None);
        }
        if self.is_closed(wanted) {
            return Ok(None);
        }
        or_none(self.open_with(wanted, open_file))
    }

    /// Whether an `.htaccess` on the way to the file closes it. It
    /// counts at once, as it does for Apache.
    fn is_closed(&self, wanted: &Wanted) -> bool {
        let served = |folder: &&Folder| folder.dir == wanted.folder;
        let Some(place) = self.folders.iter().find(served) else {
            return false;
        };
        let address: Vec<&str> = place
            .names
            .iter()
            .chain(&wanted.names)
            .map(String::as_str)
            .collect();
        if self.top().file(&address.join("/")).access == Access::Closed {
            return true;
        }
        let mut folder = wanted.folder.clone();
        let Some((last, above)) = wanted.names.split_last() else {
            return false;
        };
        let is_shut = |folder: &Path| self.rules(folder).file(last) == Access::Closed;
        place.above.iter().any(|folder| is_shut(folder))
            || std::iter::once(None)
                .chain(above.iter().map(Some))
                .any(|name| {
                    folder.extend(name);
                    is_shut(&folder)
                })
    }

    /// Tests use an `open` which moves files about.
    fn open_with(
        &self,
        wanted: &Wanted,
        open: impl FnOnce(&Path) -> io::Result<File>,
    ) -> io::Result<Option<StaticFile>> {
        open_checked(wanted, open, |real| {
            let name = self.public_name(real, &wanted.folder)?;
            // A Mac finds `private` as `PRIVATE` too, but a rule may only name one of them.
            let is_other = !windows::is_way_on_disk(&wanted.names, real, &wanted.folder);
            if is_other && self.is_closed(&wanted.on_disk(real)?) {
                return None;
            }
            Some(content_type(name))
        })
    }

    /// The name of the file, if visitors may have it.
    fn public_name<'a>(&self, path: &'a Path, folder: &Path) -> Option<&'a str> {
        let inside = path.strip_prefix(folder).ok()?;
        let mut last = None;
        for name in inside {
            let name = name.to_str()?;
            if name.starts_with('.') {
                return None;
            }
            last = Some(name);
        }
        last.filter(|name| !is_never_sent(name, &self.content_ext))
    }
}

/// The folders between the site's folder `root` and a served one: on the way to its
/// address, as for a web server, and on the way to its real place.
fn above(root: &Path, names: &[String], dir: &Path) -> Vec<PathBuf> {
    let address: PathBuf = names.iter().collect();
    let mut found = Vec::new();
    for way in [&*address, dir.strip_prefix(root).unwrap_or(Path::new(""))] {
        let mut folder = root.to_owned();
        let Some(way) = way.parent() else { continue };
        for name in way {
            folder.push(name);
            if folder != dir && !found.contains(&folder) {
                found.push(folder.clone());
            }
        }
    }
    found
}

/// Opens a file for an export, whatever its name and what an `.htaccess` says.
pub(crate) fn open_own(wanted: &Wanted) -> io::Result<Option<StaticFile>> {
    or_none(open_checked(wanted, open_file, |_| Some("")))
}

/// `None` in the place of an error that says that there is no such file.
fn or_none(found: io::Result<Option<StaticFile>>) -> io::Result<Option<StaticFile>> {
    match found {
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

/// Opens a file if there is no link on the way to it. `kind` gives its content type,
/// or `None` if it may not be sent.
fn open_checked(
    wanted: &Wanted,
    open: impl FnOnce(&Path) -> io::Result<File>,
    kind: impl FnOnce(&Path) -> Option<&'static str>,
) -> io::Result<Option<StaticFile>> {
    let Some(before) = way_to(wanted)? else {
        return Ok(None);
    };
    let path = wanted.path();
    // The names as they are on disk. macOS finds `a.yml` as `A.YML` too.
    let real = real_path(&path)?;
    // Windows also finds it by a short name, which can hide what it is.
    if cfg!(windows) && !windows::is_way_on_disk(&wanted.names, &real, &wanted.folder) {
        return Ok(None);
    }
    let Some(content_type) = kind(&real) else {
        return Ok(None);
    };
    let file = match open(&path) {
        Err(e) if is_link_error(&e) => return Ok(None),
        file => file?,
    };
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

/// Old themes have their templates in such files too.
pub(crate) fn is_html(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.ends_with(".html") || name.ends_with(".htm")
}

/// What is below a folder.
#[derive(Default)]
struct Below {
    /// Each as its names.
    files: Vec<Vec<String>>,
    /// What an `.htaccess` closes. A closed folder is one entry.
    closed: Vec<Closed>,
}

/// A folder or file that an `.htaccess` closes or may close.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Closed {
    names: Vec<String>,
    is_folder: bool,
    access: Access,
}

/// Opens a file without following a link, and without waiting for the other
/// end of a named pipe. Neither can be here, unless someone has just put it
/// here. For ordinary files these flags change nothing.
#[cfg(unix)]
pub(crate) fn open_file(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
}

/// The same for Windows. While `place` is open, nobody can put something else in the
/// place of the file. It isn't read itself, as programs that keep files elsewhere, such as
/// OneDrive, only bring one that is opened in the usual way.
#[cfg(windows)]
pub(crate) fn open_file(path: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    const SHARE_READ_AND_WRITE: u32 = 0x1 | 0x2;
    const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    let place = File::options()
        .read(true)
        .share_mode(SHARE_READ_AND_WRITE)
        .custom_flags(OPEN_REPARSE_POINT)
        .open(path)?;
    // Also for a junction.
    if place.metadata()?.is_symlink() {
        return Err(io::Error::from_raw_os_error(STOPPED_ON_LINK));
    }
    File::open(path)
}

/// Windows' own number for it.
#[cfg(windows)]
const STOPPED_ON_LINK: i32 = 681;

#[cfg(not(any(unix, windows)))]
pub(crate) fn open_file(path: &Path) -> io::Result<File> {
    File::open(path)
}

/// Reads an ordinary file. Reading a named pipe would never end.
pub(crate) fn read_file(path: &Path) -> io::Result<Vec<u8>> {
    if !path.metadata()?.is_file() {
        return Err(io::Error::other("this is not an ordinary file"));
    }
    fs::read(path)
}

/// Whether this means that there is a link where none may be.
#[cfg(unix)]
fn is_link_error(e: &io::Error) -> bool {
    e.raw_os_error() == Some(libc::ELOOP)
}

#[cfg(windows)]
fn is_link_error(e: &io::Error) -> bool {
    e.raw_os_error() == Some(STOPPED_ON_LINK)
}

#[cfg(not(any(unix, windows)))]
fn is_link_error(_: &io::Error) -> bool {
    false
}

/// Whether one of the names in a path starts with `.`.
fn is_hidden(path: &Path) -> bool {
    path.components().any(|part| match part {
        Component::Normal(name) => name.as_encoded_bytes().starts_with(b"."),
        _ => false,
    })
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
pub(crate) type Identity = (u64, u64);

#[cfg(unix)]
pub(crate) fn identity(meta: &Metadata) -> Identity {
    use std::os::unix::fs::MetadataExt;
    (meta.dev(), meta.ino())
}

/// Files in a browser have no times that hold still, and nobody else is there
/// to put one in the place of another.
#[cfg(target_os = "wasi")]
pub(crate) type Identity = (u64, bool);

#[cfg(target_os = "wasi")]
pub(crate) fn identity(meta: &Metadata) -> Identity {
    (if meta.is_file() { meta.len() } else { 0 }, meta.is_file())
}

/// The standard library has nothing better on other systems.
#[cfg(not(any(unix, target_os = "wasi")))]
pub(crate) type Identity = (u64, Option<SystemTime>);

#[cfg(not(any(unix, target_os = "wasi")))]
pub(crate) fn identity(meta: &Metadata) -> Identity {
    // The length of a folder changes with what is in it.
    let length = if meta.is_file() { meta.len() } else { 0 };
    (length, meta.created().ok())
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
    use crate::htaccess::READ;

    #[test]
    fn a_pipe_or_link_which_comes_after_the_check_holds_nobody() {
        for kind in ["pipe", "link"] {
            let root = tempfile::tempdir().unwrap();
            let dir = root.path().canonicalize().unwrap();
            let path = dir.join("a.txt");
            fs::write(&path, "asset").unwrap();
            let files = StaticFiles {
                base: Vec::new(),
                folders: Vec::new(),
                root: PathBuf::new(),
                known: Known::default(),
                theme_dir: PathBuf::new(),
                content_ext: ".md".into(),
                unread: Mutex::default(),
            };
            let wanted = Wanted {
                folder: dir,
                names: vec!["a.txt".into()],
            };
            let (done, is_done) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let found = files.open_with(&wanted, |path| {
                    fs::remove_file(path).unwrap();
                    if kind == "pipe" {
                        let made = std::process::Command::new("mkfifo").arg(path).status();
                        assert!(made.unwrap().success());
                    } else {
                        symlink("/dev/null", path).unwrap();
                    }
                    open_file(path)
                });
                let _ = done.send(found.map(|found| found.is_none()));
            });
            let is_none = is_done.recv_timeout(std::time::Duration::from_secs(5));
            let is_none = is_none.expect("opening it takes for ever");
            assert!(is_none.unwrap(), "{kind}");
        }
    }

    /// A list of unwanted visitors can be long, and a site can have many files.
    #[test]
    fn a_long_list_of_addresses_is_read_once_and_a_change_counts_at_once() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().canonicalize().unwrap();
        fs::create_dir(dir.join("assets")).unwrap();
        fs::write(dir.join("assets/a.jpg"), "asset").unwrap();
        let conditions: String = (1..=100)
            .map(|n| format!("RewriteCond %{{REMOTE_ADDR}} ^1\\.2\\.3\\.{n}$ [OR]\n"))
            .collect();
        let rules = format!("{conditions}RewriteCond %{{REMOTE_ADDR}} ^5\nRewriteRule ^ - [F]\n");
        fs::write(dir.join(".htaccess"), &rules).unwrap();
        let files = StaticFiles {
            base: Vec::new(),
            folders: vec![Folder {
                names: vec!["assets".into()],
                dir: dir.join("assets"),
                above: Vec::new(),
            }],
            root: dir.clone(),
            known: Known::default(),
            theme_dir: PathBuf::new(),
            content_ext: ".md".into(),
            unread: Mutex::default(),
        };
        let wanted = Wanted {
            folder: dir.join("assets"),
            names: vec!["a.jpg".into()],
        };
        let before = READ.get();
        for _ in 0..50 {
            assert!(files.open(&wanted).unwrap().is_some());
        }
        assert_eq!(READ.get() - before, 102);

        fs::write(dir.join(".htaccess"), rules + "RewriteRule ^assets - [F]").unwrap();
        assert!(files.open(&wanted).unwrap().is_none());
        fs::remove_file(dir.join(".htaccess")).unwrap();
        assert!(files.open(&wanted).unwrap().is_some());
    }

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
            root: PathBuf::new(),
            known: Known::default(),
            theme_dir: PathBuf::new(),
            content_ext: ".md".into(),
            unread: Mutex::default(),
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
