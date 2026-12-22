//! What goes along from the site's own folder. Pico's web server sends nearly
//! everything there, also what the owner has forgotten. So only files of the
//! kinds that a page is made of come along by themselves.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, DirEntry};
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use unicode_normalization::UnicodeNormalization;

use crate::htaccess::{self, Access, Rules, Top};
use crate::left_out;
use crate::static_files::Wanted;

/// The endings of files that pages show, or that browsers load for them.
const WEB: [&str; 43] = [
    // Pictures.
    "apng",
    "avif",
    "bmp",
    "gif",
    "heic",
    "ico",
    "jfif",
    "jpe",
    "jpeg",
    "jpg",
    "jxl",
    "png",
    "svg",
    "tif",
    "tiff",
    "webp", // Fonts.
    "eot",
    "otf",
    "ttf",
    "woff",
    "woff2", // Styles.
    "css",
    "webmanifest", // Sound and films.
    "aac",
    "aif",
    "aiff",
    "avi",
    "flac",
    "m4a",
    "m4v",
    "mid",
    "mov",
    "mp3",
    "mp4",
    "mpeg",
    "mpg",
    "oga",
    "ogg",
    "ogv",
    "opus",
    "vtt",
    "wav",
    "webm",
];

/// The same for scripts. Some are for a server, or for the one who makes the
/// site.
const SCRIPT: [&str; 4] = ["js", "map", "mjs", "wasm"];

/// Documents and pages. Others are meant to read them, whatever their name.
const DOCUMENT: [&str; 20] = [
    "doc", "docm", "docx", "epub", "htm", "html", "numbers", "odp", "ods", "odt", "pages", "pdf",
    "pps", "ppsx", "ppt", "pptx", "rtf", "xhtml", "xls", "xlsx",
];

/// Scripts that no browser runs, by the first part of their names.
const TOOL: [&str; 9] = [
    "ecosystem",
    "gruntfile",
    "gulpfile",
    "jakefile",
    "karma",
    "knexfile",
    "server",
    "webpack",
    "webpackfile",
];

/// The same, by any part between dots, as in `vite.config.js`.
const TOOL_PART: [&str; 3] = ["conf", "config", "configuration"];

/// Files that others look for at the top of a site, by these names.
const TOP: [&str; 9] = [
    "BingSiteAuth.xml",
    "CNAME",
    "ads.txt",
    "browserconfig.xml",
    "humans.txt",
    "manifest.json",
    "robots.txt",
    "site.webmanifest",
    "sitemap.xml",
];

/// The one hidden file that is meant for everybody.
const SECURITY: [&str; 2] = [".well-known", "security.txt"];

/// What is added to the name of a copy, besides numbers.
const COPY: [&str; 20] = [
    "alt", "bak", "bkp", "copy", "dist", "example", "kopie", "neu", "new", "old", "orig",
    "original", "prev", "previous", "sample", "sav", "save", "saved", "temp", "tmp",
];

/// A folder is private if any word of its name is one of these.
const PRIVATE_WORD: [&str; 16] = [
    "backup",
    "backups",
    "bak",
    "baks",
    "bkp",
    "confidential",
    "config",
    "configs",
    "configuration",
    "draft",
    "drafts",
    "internal",
    "passwords",
    "private",
    "secret",
    "secrets",
];

/// A folder is private if its name is one of these, or that of a copy.
const PRIVATE_FOLDER: [&str; 2] = ["log", "logs"];

/// The same for folders of Pico and other programs. Below others, these are
/// ordinary: `js/vendor/`.
const TECHNICAL: [&str; 13] = [
    "cache", "caches", "content", "contents", "lib", "plugin", "plugins", "temp", "theme",
    "themes", "tmp", "vendor", "vendors",
];

/// A file with one of these anywhere in its name is private.
const PRIVATE_PART: [&str; 13] = [
    "credential",
    "htaccess",
    "htpasswd",
    "id_dsa",
    "id_ecdsa",
    "id_ed25519",
    "id_rsa",
    "keystore",
    "passwd",
    "password",
    "private_key",
    "secret",
    "sqlite",
];

/// The same, but only as a word of its own, perhaps with a number.
const PRIVATE_FILE: [&str; 20] = [
    "backup", "backups", "bak", "config", "configs", "dump", "dumps", "env", "kdbx", "mysql",
    "pem", "php", "phar", "phps", "phtml", "settings", "sql", "swp", "twig", "yml",
];

/// These are ordinary words too. They count as an ending, wherever it is, and
/// at the end of the name proper: `server.key.txt` and `error_log.txt`, but not
/// `key-stage.docx`.
const PRIVATE_END: [&str; 66] = [
    "accdb",
    "asa",
    "asax",
    "asc",
    "ashx",
    "asp",
    "aspx",
    "bash",
    "bash_history",
    "bat",
    "cer",
    "cfg",
    "cfm",
    "cgi",
    "cmd",
    "cnf",
    "conf",
    "crt",
    "csr",
    "db",
    "der",
    "dll",
    "exe",
    "frm",
    "gpg",
    "history",
    "ibd",
    "inc",
    "ini",
    "jks",
    "jsp",
    "key",
    "keys",
    "ldf",
    "lock",
    "log",
    "logs",
    "lua",
    "markdown",
    "md",
    "mdb",
    "mdf",
    "myd",
    "myi",
    "p12",
    "pfx",
    "pgp",
    "pid",
    "pl",
    "plist",
    "pm",
    "ppk",
    "properties",
    "ps1",
    "py",
    "pyc",
    "rb",
    "rdb",
    "sess",
    "sh",
    "so",
    "swn",
    "swo",
    "toml",
    "tpl",
    "yaml",
];

/// The lines of Pico's own `.htaccess`, in its versions.
const PICO: [&str; 19] = [
    "<ifmodule mod_rewrite.c>",
    "</ifmodule>",
    "<ifmodule mod_env.c>",
    "rewriteengine on",
    "rewritebase /",
    "rewriterule ^(config|content|content-sample|lib|vendor)(/|$) index.php [l]",
    "rewriterule ^(config|content|content-sample|lib|vendor)/.* - [r=404,l]",
    "rewriterule ^(changelog\\.md|composer\\.(json|lock|phar))(/|$) index.php [l]",
    "rewriterule ^(changelog\\.md|composer\\.(json|lock|phar)) - [r=404,l]",
    "rewriterule (^\\.|/\\.) - [r=404,l]",
    "rewriterule (^\\.|/\\.)(?!well-known(/|$)) index.php [l]",
    "rewritecond %{request_filename} !-f",
    "rewritecond %{request_filename} !-d",
    "rewriterule ^ index.php [l]",
    "rewriterule . index.php [l]",
    "rewriterule ^(.*)$ index.php?$1 [l,qsa]",
    "setenv pico_url_rewriting 1",
    "options -indexes -multiviews",
    "options -indexes",
];

/// A file that may go along.
pub(super) struct OwnFile {
    pub(super) name: String,
    pub(super) wanted: Wanted,
    pub(super) fate: Fate,
    /// The outermost folder that only goes along if something links into it.
    pub(super) folder: Option<String>,
}

/// What is in the site's own folder.
#[derive(Default)]
pub(super) struct OwnFiles {
    pub(super) files: Vec<OwnFile>,
    /// What never goes along, by top-level name.
    pub(super) left: Left,
    /// Lines of the site's own `.htaccess` that aren't Pico's.
    pub(super) rules: Vec<String>,
    /// Those that may keep something private, if Alola can't tell what.
    pub(super) unclear: BTreeSet<String>,
    /// The files that this `.htaccess` closes, with the line that does.
    pub(super) closed_at_top: Vec<(String, String)>,
    at_top: Top,
}

/// What is left out, by top-level file or folder. A folder that is left out as
/// a whole is one entry, and ends with `/`.
#[derive(Default)]
pub(super) struct Left(BTreeMap<String, BTreeMap<String, String>>);

impl Left {
    /// `name` is a path from the site's folder.
    pub(super) fn add(&mut self, name: &str) {
        self.add_for(name, "");
    }

    /// Whether the note names this file, or a folder that it is in.
    pub(super) fn has(&self, name: &str) -> bool {
        let mut names = self.0.values().flat_map(BTreeMap::keys);
        names.any(|left| left == name || left.ends_with('/') && name.starts_with(&**left))
    }

    /// `reason` follows the name in the note.
    pub(super) fn add_for(&mut self, name: &str, reason: impl Into<String>) {
        let top = name
            .split_once('/')
            .map_or(name.to_owned(), |(top, _)| format!("{top}/"));
        self.0
            .entry(top)
            .or_default()
            .insert(name.to_owned(), reason.into());
    }

    /// Adds the files that the site's own `.htaccess` closes. `open` are those
    /// that may go along.
    pub(super) fn close<'a>(
        &mut self,
        closed: &[(String, String)],
        open: impl Iterator<Item = &'a String>,
    ) {
        // A rule for names of files has no line here.
        let (closed, by_name): (Vec<_>, Vec<_>) = closed
            .iter()
            .cloned()
            .partition(|(_, line)| !line.is_empty());
        for (name, _) in by_name {
            self.add_for(&name, CLOSED_AT_TOP);
        }
        for (name, line) in htaccess::by_folder(&closed, open.map(String::as_str)) {
            for names in self.0.values_mut() {
                names.retain(|left, _| !(name.ends_with('/') && left.starts_with(&name)));
            }
            self.add_for(&name, format!("{CLOSED_AT_TOP} with {line}"));
        }
    }

    /// A text for each top-level name, without the files that are `named`
    /// elsewhere.
    pub(super) fn texts(&self, named: &BTreeSet<&str>) -> Vec<String> {
        let text = |(top, names): (&String, &BTreeMap<String, String>)| {
            let names = names.iter().filter(|(name, _)| !named.contains(&***name));
            let names: Vec<String> = names.map(|(name, why)| format!("{name}{why}")).collect();
            let first = names[..names.len().min(LISTED)].join(", ");
            match names.len().saturating_sub(LISTED) {
                0 => first,
                more => format!("{first} and {more} more in {top}"),
            }
        };
        let texts = self.0.iter().map(text);
        texts.filter(|text| !text.is_empty()).collect()
    }
}

/// How many files of each folder the note names.
const LISTED: usize = 5;

/// What systems leave in folders. It is nothing of the owner's.
fn is_litter(name: &str) -> bool {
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

/// Looks through the names `tops` in the site's folder `root`. `is_page` tells
/// what the site shows as a page.
pub(super) fn find(
    root: &Path,
    tops: &[String],
    is_page: impl Fn(&Path) -> bool,
) -> io::Result<OwnFiles> {
    let mut found = OwnFiles {
        rules: own_rules(root),
        at_top: Top::of(root),
        ..OwnFiles::default()
    };
    found.unclear = found.at_top.unclear.iter().cloned().collect();
    let mut folders = Vec::new();
    let mut entries = entries(root)?;
    entries.retain(|entry| {
        let name = entry.file_name();
        name.to_str()
            .is_some_and(|name| name == SECURITY[0] || tops.iter().any(|top| top == name))
    });
    found.look(entries, &Folder::default(), &mut folders, &is_page);
    while let Some(folder) = folders.pop() {
        let entries = entries_of(&folder, &mut found.left);
        found.look(entries, &folder, &mut folders, &is_page);
    }
    found.files.sort_by(|a, b| a.name.cmp(&b.name));
    for file in &mut found.files {
        file.wanted = Wanted::own(root, file.name.split('/').map(str::to_owned).collect());
    }
    Ok(found)
}

fn entries(folder: &Path) -> io::Result<Vec<DirEntry>> {
    let mut entries = fs::read_dir(folder)?.collect::<io::Result<Vec<_>>>()?;
    entries.sort_by_key(DirEntry::file_name);
    Ok(entries)
}

/// The same for a folder that is left out if it can't be read.
fn entries_of(folder: &Folder, left: &mut Left) -> Vec<DirEntry> {
    entries(&folder.path).unwrap_or_else(|_| {
        left.add_for(&(folder.names.join("/") + "/"), UNREAD);
        Vec::new()
    })
}

/// Follows the name of a folder in the note.
pub(super) const UNREAD: &str = ", which can't be read";
pub(super) const CLOSED: &str = ", closed by its .htaccess";

/// The same for a file.
pub(super) const CLOSED_FILE: &str = ", closed by an .htaccess";
const CLOSED_AT_TOP: &str = ", closed by the site's .htaccess";

/// A folder to look through.
#[derive(Default)]
struct Folder {
    path: PathBuf,
    names: Vec<String>,
    /// As in `OwnFile`.
    technical: Option<String>,
    /// Those of all folders on the way, but not of the site's own.
    rules: Rc<Rules>,
}

impl OwnFiles {
    fn look(
        &mut self,
        entries: Vec<DirEntry>,
        folder: &Folder,
        folders: &mut Vec<Folder>,
        is_page: &impl Fn(&Path) -> bool,
    ) {
        let above = &folder.names;
        for entry in entries {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if is_litter(&name) {
                continue;
            }
            let is_plain = entry.file_name().to_str().is_some() && !name.contains('\\');
            let mut names = above.clone();
            names.push(name.clone());
            let full = names.join("/");
            let kind = entry.file_type().ok();
            if kind.is_some_and(|kind| kind.is_dir()) {
                let rules = Rules::of(&path);
                let is_well_known = names == SECURITY[..1];
                let is_hidden = name.starts_with('.') && !is_well_known;
                if is_hidden && !above.is_empty() {
                    // Pico's web server sends nothing hidden either.
                } else if rules.folder != Access::Open {
                    self.left.add_for(&(full + "/"), CLOSED);
                } else {
                    let kind = folder_kind(&name);
                    let is_open = kind == FolderKind::Plain
                        || kind == FolderKind::Technical && !above.is_empty();
                    if !is_plain || is_hidden || !is_open {
                        self.left.add(&(full + "/"));
                        continue;
                    }
                    let own = (kind == FolderKind::Technical).then(|| full + "/");
                    folders.push(Folder {
                        rules: Rc::new(folder.rules.with(&rules)),
                        path,
                        names,
                        technical: folder.technical.clone().or(own),
                    });
                }
                continue;
            }
            let is_in_well_known = above[..] == SECURITY[..1];
            if name.starts_with('.') || is_page(&path) {
                continue;
            }
            let at_top = self.at_top.file(&full);
            if at_top.access == Access::Closed {
                match at_top.line {
                    Some(line) => self.closed_at_top.push((full, line)),
                    None => self.left.add_for(&full, CLOSED_AT_TOP),
                }
                continue;
            }
            if folder.rules.file(&name) != Access::Open {
                self.left.add_for(&full, CLOSED_FILE);
                continue;
            }
            let fate = match kind.is_some_and(|kind| kind.is_file()) && is_plain {
                false => Fate::Left,
                true if is_in_well_known && name == SECURITY[1] => Fate::Taken,
                true if above.first().is_some_and(|top| top == SECURITY[0]) => Fate::Left,
                true => fate(&name, above.is_empty()),
            };
            let is_marked = names.iter().any(|name| name.starts_with('_'));
            match fate {
                Fate::Left => self.left.add(&full),
                mut fate => {
                    let is_unclear =
                        at_top.access == Access::Unclear || !self.at_top.unclear.is_empty();
                    if at_top.access == Access::Unclear {
                        let line = at_top.line.unwrap_or("a block for some files".into());
                        self.unclear.insert(line);
                    }
                    if matches!(fate, Fate::Taken | Fate::Script)
                        && (is_marked || is_unclear || folder.technical.is_some())
                    {
                        fate = Fate::IfLinked;
                    }
                    self.files.push(OwnFile {
                        name: full,
                        wanted: Wanted::own(Path::new(""), Vec::new()),
                        fate,
                        folder: folder.technical.clone(),
                    });
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Fate {
    Taken,
    /// The same, but the note names it if nothing links to it.
    Script,
    IfLinked,
    /// The same, but then the note names it, as its name may mean that it is
    /// private.
    IfLinkedNamed,
    Left,
}

impl Fate {
    /// Whether it only goes along if a page or a style sheet links to it.
    pub(super) fn needs_link(self) -> bool {
        matches!(self, Fate::IfLinked | Fate::IfLinkedNamed)
    }
}

/// What becomes of a file with this name.
pub(super) fn fate(name: &str, is_top: bool) -> Fate {
    let lower = folded(name);
    let (proper, ending) = lower.rsplit_once('.').unwrap_or((&lower, ""));
    let is_google = proper
        .strip_prefix("google")
        .is_some_and(|rest| ending == "html" && rest.bytes().all(|b| b.is_ascii_hexdigit()));
    let has_private_part = PRIVATE_PART.iter().any(|part| lower.contains(part));
    if is_top && (TOP.contains(&name) || is_google || ["rss", "atom"].contains(&ending)) {
        Fate::Taken
    } else if DOCUMENT.contains(&ending) {
        match is_private_file(proper) {
            true => Fate::IfLinkedNamed,
            false => Fate::IfLinked,
        }
    } else if SCRIPT.contains(&ending) {
        match has_private_part || is_tool(proper) {
            true => Fate::IfLinkedNamed,
            false => Fate::Script,
        }
    } else if WEB.contains(&ending) {
        match has_private_part {
            true => Fate::IfLinkedNamed,
            false => Fate::Taken,
        }
    } else if is_private_file(&lower) {
        Fate::Left
    } else {
        Fate::IfLinked
    }
}

/// Whether a script with this name, without its ending, is for a server or for
/// making the site.
fn is_tool(name: &str) -> bool {
    let mut parts = name.split('.');
    parts.clone().any(|part| TOOL_PART.contains(&part))
        || parts.next().is_some_and(|first| TOOL.contains(&first))
}

fn folded(name: &str) -> String {
    name.nfc().collect::<String>().to_lowercase()
}

/// The words in a name, without numbers at their end.
fn words(name: &str) -> Vec<&str> {
    name.split(|c: char| !c.is_alphanumeric())
        .map(|word| word.trim_end_matches(|c: char| c.is_ascii_digit()))
        .filter(|word| !word.is_empty())
        .collect()
}

/// `word` without what makes it the name of a copy, as in `configold`.
fn original(word: &str) -> &str {
    let cut = COPY.iter().find_map(|copy| {
        let rest = word
            .strip_suffix(copy)
            .or_else(|| word.strip_prefix(copy))?;
        (rest.len() > 1).then_some(rest)
    });
    cut.unwrap_or(word)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum FolderKind {
    Plain,
    /// Private at the top of the site. Below, it goes along if it is linked.
    Technical,
    Private,
}

/// What the name of a folder says. `name` may have any case.
fn folder_kind(name: &str) -> FolderKind {
    let name = folded(name);
    let words = words(&name);
    let is_listed =
        |list: &[&str], word: &str| list.contains(&word) || list.contains(&original(word));
    if name.contains("backup") || words.iter().any(|word| is_listed(&PRIVATE_WORD, word)) {
        return FolderKind::Private;
    }
    if name.contains("node_modules") || words.iter().any(|word| word.starts_with("vendor")) {
        return FolderKind::Technical;
    }
    // Without what makes it a copy. `tmp` alone is both.
    let bare: Vec<&str> = words
        .iter()
        .filter(|word| !is_plain_copy(word))
        .copied()
        .collect();
    let words = if bare.is_empty() { words } else { bare };
    let is_only =
        |list: &[&str]| !words.is_empty() && words.iter().all(|word| is_listed(list, word));
    if is_only(&PRIVATE_FOLDER) {
        FolderKind::Private
    } else if is_only(&TECHNICAL) {
        FolderKind::Technical
    } else {
        FolderKind::Plain
    }
}

fn is_plain_copy(word: &str) -> bool {
    COPY.contains(&word) || word == "of"
}

/// Whether the name of a file, in lower case, says that it is private.
fn is_private_file(name: &str) -> bool {
    if PRIVATE_PART.iter().any(|part| name.contains(part)) || name.ends_with(['~', '#']) {
        return true;
    }
    let is_listed = |list: &[&str], word: &str| {
        let bare = word.trim_end_matches(|c: char| c.is_ascii_digit());
        [word, bare, original(bare)]
            .iter()
            .any(|word| list.contains(word))
    };
    if words(name)
        .iter()
        .any(|word| is_listed(&PRIVATE_FILE, word))
    {
        return true;
    }
    let mut parts = name.split('.');
    let proper = parts.next().unwrap_or("");
    let parts: Vec<&str> = parts.collect();
    // What follows a dot says what the file is, and whether it is a copy.
    let is_private_ending = |part: &&str| {
        let raw = part.split(|c: char| !c.is_alphanumeric());
        raw.filter(|word| !word.is_empty())
            .any(|word| is_listed(&PRIVATE_END, word) || is_plain_copy(word))
    };
    parts.iter().any(is_private_ending)
        || words(proper)
            .last()
            .is_some_and(|word| is_listed(&PRIVATE_END, word))
}

fn lines_at_top(root: &Path) -> Vec<String> {
    let text = fs::read(root.join(".htaccess")).unwrap_or_default();
    htaccess::directives(&String::from_utf8_lossy(&text))
}

/// The lines in the `.htaccess` of the site that don't come with Pico.
fn own_rules(root: &Path) -> Vec<String> {
    let mut lines = lines_at_top(root);
    lines.retain(|line| !PICO.contains(&&*line.to_lowercase()));
    lines
}

/// The names in the site's own folder that Pico has no use for.
pub(super) fn top_names(root: &Path, site: &crate::site::Site) -> io::Result<Vec<String>> {
    let holds_pages =
        crate::real_path::real_path(&site.cfg.content_dir).is_ok_and(|dir| dir == root);
    let known = left_out::names_in_root(root, &site.cfg);
    let names = entries(root)?.into_iter().filter_map(|entry| {
        let name = entry.file_name().into_string().ok()?;
        // Editors' copies aren't in the other list.
        let is_copy = name.ends_with(['~', '#']);
        let is_known = holds_pages || is_copy || known.iter().any(|(known, _)| *known == name);
        (is_known && !name.starts_with('.') && !left_out::is_own(&name)).then_some(name)
    });
    Ok(names.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_have_a_kind_by_their_name_and_that_of_a_copy() {
        use FolderKind::{Plain, Private, Technical};
        for (names, wanted) in [
            (
                "Config|config.bak|config2|configold|old-config|backup|site-backup|backups|bak|private|\
                 private-files|log|Logs|internal|Internal-Docs|drafts|draft|confidential|secrets|\
                 content.bak",
                Private,
            ),
            (
                "content-old|CONTENT|content (copy)|contentold|copy of content|Plugins|vendor|\
                 vendor-files|lib|lib_old|node_modules|my_node_modules|themes-2024|tmp|tmp2|cache|\
                 cache.old",
                Technical,
            ),
            (
                "images|old|new|catalogue|log-cabin|library|contents-page|themepark|2024|css|blog|\
                 configurator-pictures|international|draftsman",
                Plain,
            ),
        ] {
            for name in names.split('|') {
                assert_eq!(folder_kind(name), wanted, "{name}");
            }
        }
    }

    #[test]
    fn files_have_a_fate() {
        use Fate::{IfLinked, IfLinkedNamed, Left, Script, Taken};
        for (names, wanted) in [
            (
                "a.png|house-key.JPG|a.old.css|config.png|a.woff2|a.mp4",
                Taken,
            ),
            (
                "app.min.js|app.js.map|settings.js|webpack-logo.js|a.mjs",
                Script,
            ),
            (
                "a.html|key-stage-2.docx|log-cabins.html|a.pdf|a.zip|monkey.txt|users.csv|README|\
                 robots.txt|database-lesson.txt",
                IfLinked,
            ),
            (
                "password-policy.docx|settings.docx|config-guide.html|a.old.html|prices-backup.xlsx|\
                 passwords.pdf|passwords.png|id_rsa.png|credentials.js|server.js|gulpfile.js|\
                 Gruntfile.js|gulpfile.babel.js|webpack.config.js|webpack.mix.js|config.js|\
                 karma.conf.js|vite.config.mjs|server.js.map",
                IfLinkedNamed,
            ),
            (
                "id_rsa|ID_RSA.txt|server.key|server.key.txt|server-key.txt|keys.txt|a.PEM|\
                 credentials.json|my-password.txt|a.env|env|env.txt|dump.sql_old|dump.sql.gz|\
                 sql-2024.zip|a.sqlite3|a.db|a.ini|a.conf|a.php7|a.inc|error_log|error_log.txt|\
                 a.log.1|a.html.swp|a.html~|a.html.bak|a.html_old|a.sh|settings.json|backup.zip|\
                 site-backup-2024.zip|a.yml|a.p12",
                Left,
            ),
        ] {
            for name in names.split('|') {
                assert_eq!(fate(name, false), wanted, "{name}");
            }
        }
    }
}
