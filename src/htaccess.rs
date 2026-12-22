//! What an `.htaccess` keeps private. Alola follows none of its other lines.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

/// Directives of `.htaccess` that keep nothing private. Anything else might.
const HARMLESS: [&str; 35] = [
    "addcharset",
    "adddefaultcharset",
    "adddescription",
    "addencoding",
    "addhandler",
    "addicon",
    "addiconbytype",
    "addlanguage",
    "addoutputfilter",
    "addoutputfilterbytype",
    "addtype",
    "browsermatch",
    "browsermatchnocase",
    "defaulticon",
    "defaultlanguage",
    "directoryindex",
    "directoryslash",
    "errordocument",
    "expiresactive",
    "expiresbytype",
    "expiresdefault",
    "fileetag",
    "forcetype",
    "header",
    "indexignore",
    "indexoptions",
    "options",
    "php_flag",
    "php_value",
    "removehandler",
    "removetype",
    "rewritebase",
    "rewriteengine",
    "serversignature",
    "setenv",
];

/// The parts of a pattern in `<FilesMatch>` that only scripts have in their
/// names. The usual lines against scripts in a folder for pictures have them.
const SCRIPTS: [&str; 29] = [
    "ar", "asp", "aspx", "cgi", "d", "exe", "ht", "htaccess", "htpasswd", "i", "inc", "js", "jsp",
    "p", "ph", "phar", "php", "phps", "pht", "phtm", "phtml", "pl", "ps", "py", "rb", "sh",
    "shtml", "t", "tml",
];

/// Whether an `.htaccess` lets visitors have the files of its folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Access {
    Open,
    /// It has a line that Alola doesn't know, or it can't be read.
    Unclear,
    Closed,
}

/// What the `.htaccess` in a folder says, if there is one.
pub(crate) fn access(folder: &Path) -> Access {
    let file = folder.join(".htaccess");
    match file.symlink_metadata() {
        Err(e) if e.kind() == ErrorKind::NotFound => Access::Open,
        Ok(meta) if meta.is_file() => match fs::read(&file) {
            Ok(text) => access_in(&directives(&String::from_utf8_lossy(&text))),
            Err(_) => Access::Unclear,
        },
        _ => Access::Unclear,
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

/// The name of a directive or a block, and what follows it, in lower case.
fn parts(line: &str) -> (String, String) {
    let line = line.to_lowercase().replace('"', "");
    let line = line.strip_suffix('>').unwrap_or(&line);
    let (name, rest) = line.split_once(' ').unwrap_or((line, ""));
    (name.to_owned(), rest.trim().to_owned())
}

/// One block, or what is outside of all.
#[derive(Default)]
struct Block {
    /// Its rules are only about scripts.
    is_for_scripts: bool,
    denies_the_rest: bool,
    allows_all: bool,
}

impl Block {
    /// An allowing line only counts in its own block, as others may be about
    /// other files.
    fn access(&self) -> Access {
        match self.denies_the_rest && !self.allows_all && !self.is_for_scripts {
            true => Access::Closed,
            false => Access::Open,
        }
    }
}

fn access_in(lines: &[String]) -> Access {
    let mut access = Access::Open;
    let mut blocks = vec![Block::default()];
    for line in lines {
        let (name, rest) = parts(line);
        if name.starts_with("</") {
            if blocks.len() > 1
                && let Some(block) = blocks.pop()
            {
                access = access.max(block.access());
            }
            continue;
        }
        let is_for_scripts = blocks.iter().any(|block| block.is_for_scripts);
        if name.starts_with('<') {
            let known = [
                "<ifmodule",
                "<files",
                "<filesmatch",
                "<requireany",
                "<requireall",
            ];
            if !known.contains(&&*name) {
                access = access.max(Access::Unclear);
            }
            blocks.push(Block {
                is_for_scripts: is_for_scripts
                    || name.starts_with("<files") && is_about_scripts(&rest),
                ..Block::default()
            });
            continue;
        }
        let Some(block) = blocks.last_mut() else {
            break;
        };
        let found = match &*name {
            "require" if rest == "all granted" => Access::Open,
            "require" | "deny" | "authtype" => Access::Closed,
            "allow" => {
                block.allows_all |= rest == "from all";
                Access::Open
            }
            "order" => {
                // In the other order, everyone is let in unless a line says no.
                block.denies_the_rest |= rest.replace(' ', "") != "deny,allow";
                Access::Open
            }
            "sethandler" if ["none", "default-handler"].contains(&&*rest) => Access::Open,
            name if HARMLESS.contains(&name) => Access::Open,
            _ => Access::Unclear,
        };
        if !is_for_scripts {
            access = access.max(found);
        }
    }
    blocks.iter().map(Block::access).fold(access, Access::max)
}

/// Whether a pattern for names is only about scripts, such as `\.(php|phtml)$`.
fn is_about_scripts(pattern: &str) -> bool {
    let pattern = pattern.trim_start_matches('~').trim();
    let mut words = pattern
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|word| !word.is_empty())
        .peekable();
    // One name, such as `run.php`, is no rule against all scripts, and nor is
    // a pattern that says what is not to match.
    pattern.contains('.')
        && !pattern.contains("?!")
        && !pattern.contains("[^")
        && words.peek().is_some()
        && words.all(|word| SCRIPTS.contains(&word))
}

/// The files that `<Files "name">` closes, in lower case. It is about every file
/// with this name, also in folders below.
pub(crate) fn closed_files(lines: &[String]) -> Vec<String> {
    let mut closed = Vec::new();
    let mut rest = lines.iter();
    while let Some(line) = rest.next() {
        let (block, name) = parts(line);
        if block != "<files" || name.is_empty() || name.contains(['*', '?', '[', '~']) {
            continue;
        }
        let is_inside = |line: &&String| !line.to_lowercase().starts_with("</files");
        let inside: Vec<String> = rest.by_ref().take_while(is_inside).cloned().collect();
        if access_in(&inside) != Access::Open {
            closed.push(name);
        }
    }
    closed
}
