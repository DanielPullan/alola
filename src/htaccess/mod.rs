//! What an `.htaccess` keeps private. Alola follows none of its other lines.
//! `Rules` are for any folder, and `Top` is for the site's own.

mod pattern;
#[cfg(test)]
mod tests;
mod top;

use std::collections::BTreeSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf, absolute};

use crate::real_path::{real_path, shown};
use crate::static_files::is_html;
use pattern::Pattern;
#[cfg(all(test, unix))]
pub(crate) use pattern::READ;
pub(crate) use top::{Known, Top, Verdict, by_folder};

/// The longest `.htaccess` that is read, in bytes.
const SIZE_LIMIT: u64 = 4 * 1024 * 1024;

/// Directives of `.htaccess` that keep nothing private. Anything else might.
const HARMLESS: [&str; 62] = [
    "acceptpathinfo",
    "addcharset",
    "adddefaultcharset",
    "adddescription",
    "addencoding",
    "addhandler",
    "addicon",
    "addiconbytype",
    "addinputfilter",
    "addlanguage",
    "addoutputfilter",
    "addoutputfilterbytype",
    "addtype",
    "browsermatch",
    "browsermatchnocase",
    "charsetdefault",
    "defaulticon",
    "defaultlanguage",
    "directoryindex",
    "directoryslash",
    "enablemmap",
    "enablesendfile",
    "errordocument",
    "expiresactive",
    "expiresbytype",
    "expiresdefault",
    "fileetag",
    "filterchain",
    "filterdeclare",
    "filterprovider",
    "forcelanguagepriority",
    "forcetype",
    "header",
    "headername",
    "indexignore",
    "indexoptions",
    "indexorderdefault",
    "indexstylesheet",
    "languagepriority",
    "options",
    "passenv",
    "php_flag",
    "php_value",
    "readmename",
    "removecharset",
    "removeencoding",
    "removehandler",
    "removeinputfilter",
    "removelanguage",
    "removeoutputfilter",
    "removetype",
    "requestheader",
    "rewritebase",
    "rewriteengine",
    "serversignature",
    "setenv",
    "setenvif",
    "setenvifnocase",
    "setinputfilter",
    "setoutputfilter",
    "sslrequiressl",
    "unsetenv",
];

/// Whether an `.htaccess` lets visitors have something.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Access {
    #[default]
    Open,
    /// It has something that Alola doesn't know, or nobody can tell whether it is there.
    Unclear,
    Closed,
}

/// What an `.htaccess` says about its folder and all below.
#[derive(Debug, Clone, Default)]
pub(crate) struct Rules {
    /// About everything in the folder.
    pub(crate) folder: Access,
    /// About files with some names.
    files: Vec<(Pattern, Access)>,
    /// Why the file can't be read, if it is there. Then it closes everything.
    pub(crate) unread: Option<String>,
}

impl Rules {
    /// What the `.htaccess` in a folder says, if there is one.
    pub(crate) fn of(folder: &Path) -> Rules {
        let all = |folder: Access, unread: Option<String>| Rules {
            folder,
            unread,
            ..Rules::default()
        };
        match read(folder) {
            Ok(text) => Rules::new(&directives(&text.unwrap_or_default())),
            Err(Unread::Unknown) => all(Access::Unclear, None),
            Err(Unread::Refused(why)) => all(Access::Closed, Some(why)),
            // The files in the folder can't be opened either.
            Err(Unread::Busy) => all(Access::Closed, None),
        }
    }

    /// Whether this line alone keeps more than some files from visitors, or may.
    fn closes_all(line: &str) -> bool {
        let (name, rest) = parts(line);
        let is_files = name.starts_with("<files");
        is_files && names(&name, &rest).is_none()
            || Rules::new(&[line.to_owned()]).folder != Access::Open
    }

    /// About a file with this name.
    pub(crate) fn file(&self, name: &str) -> Access {
        let found = self
            .files
            .iter()
            .filter(|(names, _)| names.matches(name, true));
        found
            .map(|(_, access)| *access)
            .max()
            .unwrap_or_default()
            .max(self.folder)
    }

    /// Without what is about everything in the folder.
    pub(crate) fn only_files(self) -> Rules {
        Rules {
            folder: Access::Open,
            ..self
        }
    }

    /// The rules for a folder below, which has these of its own.
    pub(crate) fn with(&self, below: &Rules) -> Rules {
        let files = self.files.iter().chain(&below.files);
        Rules {
            folder: self.folder.max(below.folder),
            files: files.cloned().collect(),
            unread: None,
        }
    }

    pub(crate) fn new(lines: &[String]) -> Rules {
        let mut folder = Access::Open;
        let mut files: Vec<(Option<Pattern>, Access)> = Vec::new();
        let mut blocks = vec![Block::default()];
        for line in lines {
            let (name, rest) = parts(line);
            let lower = rest.to_lowercase();
            let is_end = name.starts_with("</");
            let Some(block) = blocks.last_mut() else {
                break;
            };
            let mut target = block.target;
            let found = match &*name {
                _ if is_end => block.access(),
                "<ifmodule" | "<requireany" | "<requireall" => Access::Open,
                "<files" | "<filesmatch" => {
                    files.push((names(&name, &rest), Access::Open));
                    target = Some(files.len() - 1);
                    Access::Open
                }
                "require" if lower == "all granted" => Access::Open,
                "require" | "deny" if is_about_few(&name, &lower) => Access::Open,
                "require" | "deny" | "authtype" => Access::Closed,
                "allow" => {
                    block.allows_all |= lower == "from all";
                    Access::Open
                }
                "order" => {
                    // In the other order, everyone is let in unless a line says no.
                    block.denies_the_rest |= lower.replace(' ', "") != "deny,allow";
                    Access::Open
                }
                "sethandler" if ["none", "default-handler"].contains(&&*lower) => Access::Open,
                name if HARMLESS.contains(&name) && !has_door(name, &lower) => Access::Open,
                _ => Access::Unclear,
            };
            let place = match block.target {
                Some(at) => &mut files[at].1,
                None => &mut folder,
            };
            *place = found.max(*place);
            if is_end {
                if blocks.len() > 1 {
                    blocks.pop();
                }
            } else if name.starts_with('<') {
                blocks.push(Block {
                    target,
                    ..Block::default()
                });
            }
        }
        // Those that have no end.
        for block in blocks {
            let place = match block.target {
                Some(at) => &mut files[at].1,
                None => &mut folder,
            };
            *place = block.access().max(*place);
        }
        let mut rules = Rules {
            folder,
            ..Rules::default()
        };
        for (names, access) in files {
            match names {
                _ if access == Access::Open => {}
                Some(names) => rules.files.push((names, access)),
                // They could be about any file.
                None => rules.folder = rules.folder.max(Access::Unclear),
            }
        }
        rules
    }
}

/// Whether a line only refuses a few addresses, such as those of bots. The visitor
/// that this is about has none that a line names.
fn is_about_few(name: &str, rest: &str) -> bool {
    let start = match name {
        "deny" => "from ",
        _ => "not ip ",
    };
    let is_few = |address: &str| {
        let (address, bits) = address.split_once('/').unwrap_or((address, ""));
        let is_v6 = address.parse::<std::net::Ipv6Addr>().is_ok();
        let parts: Vec<&str> = address.trim_end_matches('.').split('.').collect();
        let is_v4 =
            (2..=4).contains(&parts.len()) && parts.iter().all(|part| part.parse::<u8>().is_ok());
        let least = if is_v6 { 32 } else { 16 };
        let is_small = bits.is_empty() || bits.parse::<u8>().is_ok_and(|bits| bits >= least);
        (is_v4 || is_v6) && is_small && !address.starts_with("127.")
    };
    rest.strip_prefix(start)
        .is_some_and(|all| all.split(' ').all(is_few))
}

/// Whether a line for a kind that is harmless puts a program in front of files or
/// pages, which can ask for a password.
fn has_door(name: &str, rest: &str) -> bool {
    let mut words = rest.split(' ');
    let first = words.next().unwrap_or("");
    match name {
        // PHP runs this file before each page.
        "php_value" | "php_flag" => {
            ["auto_prepend_file", "auto_append_file"].contains(&first)
                && !matches!(words.next(), None | Some("none"))
        }
        // For the files of programs themselves this is what everybody has.
        "addhandler" => {
            !["default-handler", "send-as-is", "type-map"].contains(&first)
                && !words.all(is_programs)
        }
        "addtype" => is_program(first) && !words.all(is_programs),
        _ if name.ends_with("filter") || name.ends_with("filterbytype") => first.contains("php"),
        "forcetype" => is_program(first),
        // Something else than Pico answers at the front page. HTML asks nothing, and
        // `Top` looks if it is there.
        "directoryindex" => !std::iter::once(first).chain(words).all(|name| {
            if is_html(name) && !name.contains('/') {
                return true;
            }
            let name = name.trim_start_matches('/');
            name.is_empty()
                || name == "disabled"
                || ["index.", "default.", "home."]
                    .iter()
                    .any(|usual| name.starts_with(usual))
        }),
        _ => false,
    }
}

/// Whether files with this ending are programs, which visitors never get as they
/// are.
fn is_programs(ending: &str) -> bool {
    let ending = ending.trim_start_matches('.');
    let all = [
        "php", "pht", "phar", "cgi", "fcgi", "pl", "py", "rb", "shtm", "stm",
    ];
    all.iter().any(|own| ending.starts_with(own))
}

/// Whether a type, in lower case, means that a program answers.
fn is_program(kind: &str) -> bool {
    let all = ["php", "cgi", "x-httpd", "proxy", "server-", "lsapi"];
    all.iter().any(|part| kind.contains(part))
}

/// Warnings about each `.htaccess` in a folder above the site. A web server
/// follows those too.
pub fn above(root: &Path) -> Vec<String> {
    let mut found = BTreeSet::new();
    let root = match root.as_os_str().is_empty() {
        true => Path::new("."),
        false => root,
    };
    // Both the way that was given and the real one.
    for root in [absolute(root), real_path(root)] {
        let Ok(root) = root else { continue };
        let files = root.ancestors().skip(1).map(|dir| dir.join(".htaccess"));
        found.extend(files.filter(|file| file.symlink_metadata().is_ok()));
    }
    let text = |file: PathBuf| {
        format!(
            "{}: this is above the site, so Alola doesn't read it. A web server may follow its \
             rules for the site too. Check whether they keep something private",
            shown(&file)
        )
    };
    found.into_iter().map(text).collect()
}

/// Why there is no text.
enum Unread {
    /// Nobody can tell whether there is such a file.
    Unknown,
    /// It is there, but can't be read, for this reason.
    Refused(String),
    /// The server has too many files open, and may be able to read it soon.
    Busy,
}

/// The text of the `.htaccess` in a folder, if there is one. A link is followed, as
/// web servers do.
fn read(folder: &Path) -> Result<Option<String>, Unread> {
    let file = folder.join(".htaccess");
    if let Err(e) = file.symlink_metadata() {
        return match e.kind() {
            ErrorKind::NotFound | ErrorKind::NotADirectory | ErrorKind::InvalidFilename => Ok(None),
            _ => Err(Unread::Unknown),
        };
    }
    let refused = |why: String| Err(Unread::Refused(why));
    match file.metadata() {
        Err(e) => refused(e.to_string()),
        // Reading a named pipe would never end.
        Ok(meta) if !meta.is_file() => refused("it isn't an ordinary file".into()),
        Ok(meta) if meta.len() > SIZE_LIMIT => refused("it is larger than 4 MiB".into()),
        Ok(_) => match fs::read(&file) {
            Ok(text) => Ok(Some(String::from_utf8_lossy(&text).into_owned())),
            // It may have gone by now.
            Err(e) if e.kind() == ErrorKind::NotFound && file.symlink_metadata().is_err() => {
                Ok(None)
            }
            Err(e) if has_no_room(&e) => Err(Unread::Busy),
            Err(e) => refused(e.to_string()),
        },
    }
}

#[cfg(unix)]
fn has_no_room(e: &std::io::Error) -> bool {
    matches!(e.raw_os_error(), Some(libc::EMFILE | libc::ENFILE))
}

#[cfg(not(unix))]
fn has_no_room(_: &std::io::Error) -> bool {
    false
}

/// What the log says about an `.htaccess` that can't be read. `folder` is its folder
/// from that of the site, empty or with `/` at its end.
pub(crate) fn unread_warning(folder: &str, why: &str) -> String {
    let what = match folder {
        "" => "the whole site is",
        _ => "everything in its folder is",
    };
    format!(
        "{folder}.htaccess: it can't be read, so {what} closed: {why} (hint: let the user that \
         runs Alola read it, or mend or remove it)"
    )
}

/// The names that a `<Files>` or `<FilesMatch>` is about, if that is clear.
fn names(block: &str, rest: &str) -> Option<Pattern> {
    let bare = |text: &str| text.trim().trim_matches(['"', '\'']).to_owned();
    match rest.strip_prefix('~') {
        Some(rest) => Pattern::from_regex(&bare(rest)),
        None if block == "<files" => Pattern::from_shell(&bare(rest)),
        None => Pattern::from_regex(&bare(rest)),
    }
}

/// The directives in the text of an `.htaccess`, each on one line.
pub(crate) fn directives(text: &str) -> Vec<String> {
    let joined = text.replace("\\\r\n", " ").replace("\\\n", " ");
    let lines = joined.lines().map(|line| {
        let words: Vec<&str> = line.split_whitespace().collect();
        words.join(" ")
    });
    lines
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect()
}

/// The name of a directive or a block in lower case, and what follows it.
fn parts(line: &str) -> (String, String) {
    let line = match line.starts_with('<') {
        true => line.strip_suffix('>').unwrap_or(line),
        false => line,
    };
    let (name, rest) = line.split_once(' ').unwrap_or((line, ""));
    let rest = match line.starts_with('<') {
        true => rest.trim().to_owned(),
        false => rest.trim().replace('"', ""),
    };
    (name.to_lowercase(), rest)
}

/// One block, or what is outside of all.
#[derive(Default)]
struct Block {
    /// The place of the names that it is about, if it isn't about all.
    target: Option<usize>,
    denies_the_rest: bool,
    allows_all: bool,
}

impl Block {
    /// An allowing line only counts in its own block, as others may be about
    /// other files.
    fn access(&self) -> Access {
        match self.denies_the_rest && !self.allows_all {
            true => Access::Closed,
            false => Access::Open,
        }
    }
}
