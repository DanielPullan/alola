//! What the name of a file or a folder says about it: whether visitors may have
//! it.
//!
//! There are two questions here, and the answers differ on purpose:
//!
//! - `is_never_sent` is for `assets/` and the theme. These folders are for
//!   visitors, so only what Pico and PHP read stays private there, whoever asks.
//! - `folder_kind` and `is_private_file` are for an export. It also looks into the
//!   site's own folder, where owners forget things, and others get the whole
//!   export. So more names count as private: those of backups, keys and settings.

use unicode_normalization::UnicodeNormalization;

/// Never sent, whatever the site says. Nor is a name which goes on after one
/// of these, such as `index.twig.bak` or `a.yml2`, as it is a copy.
const PRIVATE: [&str; 6] = [".twig", ".yml", ".yaml", ".php", ".phtml", ".phar"];

/// Composer's own files, which name what a site has installed. The last one
/// holds passwords. Copies of them count too.
const COMPOSER: [&str; 3] = ["composer.json", "composer.lock", "auth.json"];

/// The usual ending of content. A file with checksums ends with `.md5`.
const MARKDOWN: &str = ".md";

/// What people add to the name of a copy, besides numbers.
const COPY: [&str; 21] = [
    "alt", "backup", "bak", "bkp", "copy", "dist", "example", "kopie", "neu", "new", "old", "orig",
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

/// In lower case, and with each accent as a character of its own. Then equal
/// names are equal text, and an accent after `.yml` doesn't hide it.
pub(crate) fn folded(name: &str) -> String {
    name.to_lowercase().nfd().collect()
}

/// Whether nobody gets a file with this name, whatever the site says.
/// `content_ext` is the ending of the site's content, folded.
pub(crate) fn is_never_sent(name: &str, content_ext: &str) -> bool {
    let name = folded(name);
    PRIVATE.iter().any(|part| name.contains(part))
        || COMPOSER.iter().any(|own| name.starts_with(own))
        || is_content(&name, MARKDOWN)
        || is_content(&name, content_ext)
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
pub(crate) enum FolderKind {
    Plain,
    /// Private at the top of the site. Below, it goes along if it is linked.
    Technical,
    Private,
}

/// What the name of a folder says. `name` may have any case.
pub(crate) fn folder_kind(name: &str) -> FolderKind {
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
pub(crate) fn is_private_file(name: &str) -> bool {
    if has_private_part(name) || name.ends_with(['~', '#']) {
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

/// Whether the name, in lower case, has a private word anywhere.
pub(crate) fn has_private_part(name: &str) -> bool {
    PRIVATE_PART.iter().any(|part| name.contains(part))
}

/// Whether this is a content file or a copy of one. Endings of content can be
/// the start of other words, so not everything that follows makes a copy.
fn is_content(name: &str, ext: &str) -> bool {
    !ext.is_empty()
        && name.match_indices(ext).any(|(at, _)| {
            let rest = &name[at + ext.len()..];
            let is_checksum = ext == MARKDOWN
                && rest
                    .strip_prefix('5')
                    .is_some_and(|rest| !rest.starts_with(char::is_numeric));
            let is_word = rest.starts_with(char::is_alphabetic)
                && !COPY.iter().any(|copy| rest.starts_with(copy));
            !is_checksum && !is_word
        })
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
}
