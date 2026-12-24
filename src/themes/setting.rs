//! Changes the setting `theme` as text, so that everything else in the file stays.

use std::fs::{self, File};
use std::io::{self, Write};
use std::ops::Range;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde_json::{Map, Value};

use crate::config::{Config, config_files};
use crate::real_path::{real_path, shown};
use crate::static_files::read_file;
use crate::yaml::{self, Count};

const KEY: &str = "theme";

/// Makes `name` the site's theme. After an error, the settings are as they were.
pub(super) fn set(root: &Path, name: &str) -> Result<()> {
    let mut having = Vec::new();
    for file in config_files(root)? {
        let text = text_of(&file)?;
        if settings(&text).is_some_and(|all| all.contains_key(KEY)) {
            having.push((file, text));
        }
    }
    let (file, before) = match having.len() {
        0 => {
            let folder = root.join("config");
            fs::create_dir_all(&folder).with_context(|| cannot(&folder))?;
            let file = folder.join("config.yml");
            let text = match file.is_file() {
                true => Some(text_of(&file)?),
                false => None,
            };
            (file, text)
        }
        1 => {
            let (file, text) = having.remove(0);
            (file, Some(text))
        }
        _ => {
            let files: Vec<String> = having.iter().map(|(file, _)| shown(file)).collect();
            bail!("it is in more than one file: {}", files.join(", "));
        }
    };
    let old = before.as_deref().unwrap_or("");
    let Some(new) = changed(old, name) else {
        let line = old.lines().position(|line| {
            let line = line.trim_start_matches(['\u{feff}', ' ', '"', '\'']);
            line.starts_with(KEY)
        });
        let line = line.map_or(String::new(), |at| format!(":{}", at + 1));
        bail!(
            "{}{line} isn't a plain line that Alola can change",
            shown(&file)
        );
    };
    // Once and for all, as a link could lead elsewhere later. A link stays one.
    let file = &match before {
        Some(_) => real_path(&file)?,
        None => file,
    };
    // What the site has is compared too, as Alola itself reads it.
    let was = Config::load(root)?.0;
    replace(file, &new)?;
    let is_right = Config::load(root).is_ok_and(|(now, _)| {
        let others = |config: &Config| {
            let mut raw = config.raw.clone();
            raw[KEY] = Value::Null;
            let own = (config.alola_plugins.clone(), config.security.clone());
            (raw, own)
        };
        now.theme == name && others(&now) == others(&was)
    });
    if !is_right {
        match &before {
            Some(before) => replace(file, before)?,
            None => fs::remove_file(file).with_context(|| cannot(file))?,
        }
        bail!(
            "{}: with the new line, it is read in another way",
            shown(file)
        );
    }
    Ok(())
}

fn text_of(file: &Path) -> Result<String> {
    let text = read_file(file).with_context(|| format!("cannot read {}", shown(file)))?;
    String::from_utf8(text).with_context(|| format!("{} isn't UTF-8", shown(file)))
}

fn cannot(path: &Path) -> String {
    format!("cannot write {}", shown(path))
}

/// The settings in a text, or the headers in the front matter of a page. `None` if it
/// holds something else.
pub fn settings(text: &str) -> Option<Map<String, Value>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    match yaml::parse(text, usize::MAX, &mut Count::default())
        .ok()?
        .value
    {
        Value::Object(map) => Some(map),
        Value::Null => Some(Map::new()),
        _ => None,
    }
}

/// The text with the new theme. `None` if there is no safe way to change it.
fn changed(text: &str, name: &str) -> Option<String> {
    let mut before = settings(text)?;
    let new = if before.contains_key(KEY) {
        let place = place(text)?;
        let quote = text[place.clone()].chars().next()?;
        let is_quoted = ['"', '\''].contains(&quote) && !name.contains(['"', '\'', '\\']);
        let value = match is_quoted {
            true => format!("{quote}{name}{quote}"),
            false => yaml::text(name),
        };
        format!("{}{value}{}", &text[..place.start], &text[place.end..])
    } else {
        let end = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let is_open = !text.is_empty() && !text.ends_with('\n');
        let start = if is_open { end } else { "" };
        format!("{text}{start}{KEY}: {}{end}", yaml::text(name))
    };
    let mut after = settings(&new)?;
    let is_set = after.shift_remove(KEY)? == name;
    before.shift_remove(KEY);
    (is_set && after == before).then_some(new)
}

/// Where the value is, with its quotes. `None` if there isn't just one plain line.
fn place(text: &str) -> Option<Range<usize>> {
    let start = text.len() - text.strip_prefix('\u{feff}').unwrap_or(text).len();
    let mut at = start;
    let mut found = None;
    for line in text[start..].split_inclusive('\n') {
        if let Some(value) = value(line) {
            if found.is_some() {
                return None;
            }
            found = Some(at + value.start..at + value.end);
        }
        at += line.len();
    }
    found
}

/// The place of the value in a line such as `theme: story  # mine`.
fn value(line: &str) -> Option<Range<usize>> {
    const BLANKS: [char; 2] = [' ', '\t'];
    let rest = line.strip_prefix(KEY)?.trim_start_matches(BLANKS);
    let rest = rest.strip_prefix(':')?;
    let value = rest.trim_start_matches(BLANKS);
    let start = line.len() - value.len();
    let is_name = |text: &str| {
        let is_plain = |c: char| c.is_alphanumeric() || "-_. ".contains(c);
        !text.is_empty() && text.chars().all(is_plain)
    };
    let length = match value.chars().next()? {
        quote @ ('"' | '\'') => {
            let length = value[1..].find(quote)?;
            is_name(&value[1..=length]).then_some(length + 2)?
        }
        _ => {
            let end = value.find(" #").unwrap_or(value.len());
            let plain = value[..end].trim_end();
            is_name(plain).then_some(plain.len())?
        }
    };
    let after = &value[length..];
    let is_end = after.trim().is_empty() || after.trim_start().starts_with('#');
    (rest.len() > value.len() && is_end).then_some(start..start + length)
}

/// Writes a file anew beside the old one and renames it, so that there is always a
/// whole one. Its rights stay. `file` is its real place.
fn replace(file: &Path, text: &str) -> Result<()> {
    let folder = file.parent().unwrap_or(Path::new("."));
    // Pico and Alola don't read settings whose name starts with a dot.
    let new = folder.join(format!(".alola-new-{}.yml", std::process::id()));
    let mut out = new_file(&new).with_context(|| cannot(file))?;
    let write = || -> io::Result<()> {
        out.write_all(text.as_bytes())?;
        match file.metadata() {
            Ok(about) => keep_rights(&about, &out)?,
            // The first one can be read by those who can look into its folder.
            Err(_) => take_rights(&folder.metadata()?, 0o666, &out)?,
        }
        out.sync_all()?;
        drop(out);
        fs::rename(&new, file)
    };
    write().map_err(|e| {
        let _ = fs::remove_file(&new);
        anyhow::Error::new(e).context(cannot(file))
    })
}

/// Nobody else can read it until it has its rights, as settings can have secrets.
fn new_file(path: &Path) -> io::Result<File> {
    let mut options = File::options();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.write(true).create_new(true).open(path)
}

/// Gives a new file the rights, the owner and the group of the old one. It is an error if
/// that can't be done and somebody could no longer read it, such as a web server.
pub fn keep_rights(old: &fs::Metadata, new: &File) -> io::Result<()> {
    take_rights(old, 0o7777, new)
}

/// The same, with only those rights that are in `most`. All goes by the open file, as its
/// name could lead elsewhere by now.
#[cfg(unix)]
fn take_rights(old: &fs::Metadata, most: u32, new: &File) -> io::Result<()> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt, fchown};

    let wanted = (old.uid(), old.gid());
    let is_same = || {
        new.metadata()
            .map(|about| (about.uid(), about.gid()) == wanted)
    };
    if !is_same()? && fchown(new, Some(old.uid()), Some(old.gid())).is_err() {
        // Only root can give a file away. A group is possible for those who are in it.
        let _ = fchown(new, None, Some(old.gid()));
    }
    let mut mode = old.mode() & most;
    if !is_same()? {
        if mode & 0o004 == 0 {
            return Err(io::Error::other(
                "it would have another owner or group, and those who read it now might not be \
                 able to (hint: do this as its owner)",
            ));
        }
        // It mustn't run with the rights of somebody else.
        mode &= 0o777;
    }
    new.set_permissions(fs::Permissions::from_mode(mode))
}

/// Windows gives a new file the rights of its folder.
#[cfg(not(unix))]
fn take_rights(_: &fs::Metadata, _: u32, _: &File) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_value_changes() {
        for (text, wanted) in [
            ("theme: old", "theme: story"),
            ("theme: old\n", "theme: story\n"),
            (
                "a: 1\ntheme:   old   # mine\nb: 2\n",
                "a: 1\ntheme:   story   # mine\nb: 2\n",
            ),
            ("theme : 'old' # it's\n", "theme : 'story' # it's\n"),
            (
                "theme: \"old one\"\r\na: 1\r\n",
                "theme: \"story\"\r\na: 1\r\n",
            ),
            ("\u{feff}theme: old\na: 1", "\u{feff}theme: story\na: 1"),
            ("---\ntheme: old\n", "---\ntheme: story\n"),
            (
                "own:\n    theme: other\n    # theme: no\ntheme: old\n# theme: x\ntheme_config: {theme: y}\n",
                "own:\n    theme: other\n    # theme: no\ntheme: story\n# theme: x\ntheme_config: {theme: y}\n",
            ),
            (
                "text: |\n  theme: x\ntheme: old\n",
                "text: |\n  theme: x\ntheme: story\n",
            ),
            // There is none yet.
            ("", "theme: story\n"),
            ("a: 1", "a: 1\ntheme: story\n"),
            ("a: 1\r\n", "a: 1\r\ntheme: story\r\n"),
            ("own:\n  theme: x\n", "own:\n  theme: x\ntheme: story\n"),
            ("# only words\n", "# only words\ntheme: story\n"),
        ] {
            assert_eq!(changed(text, "story").as_deref(), Some(wanted), "{text}");
        }
        // A name that YAML would take for something else.
        assert_eq!(
            changed("theme: a", "2020").as_deref(),
            Some("theme: \"2020\"")
        );
        assert_eq!(
            changed("theme: 'a'", "it's").as_deref(),
            Some("theme: it's")
        );
    }

    #[test]
    fn odd_forms_are_left_alone() {
        for text in [
            "{theme: old, a: 1}",
            "\"theme\": old\n",
            "'theme': old\n",
            "theme:\n  old\n",
            "theme: old\n  one\n",
            "theme: >\n  old\n",
            "theme: &x old\na: *x\n",
            "theme: !!str old\n",
            "theme: \"o\\x6cd\"\n",
            "theme:\n",
            "theme: ~\n",
            "theme: old\ntheme: other\n",
            "a: \"x\ntheme: y\"\ntheme: old\n",
            "- a\n",
            "a: [\n",
        ] {
            assert_eq!(changed(text, "story"), None, "{text}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_new_file_has_the_group_of_the_old_one() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt, chown};
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.yml");
        let own = dir.path().metadata().unwrap().gid();
        let groups = std::process::Command::new("id").arg("-G").output().unwrap();
        let groups = String::from_utf8(groups.stdout).unwrap();
        let groups = groups
            .split_whitespace()
            .map(|id| id.parse::<u32>().unwrap());
        for group in groups.filter(|group| *group != own).take(3).chain([own]) {
            fs::write(&file, "old").unwrap();
            // Not each group can be given away, such as those of a directory service.
            if chown(&file, None, Some(group)).is_err() {
                continue;
            }
            fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
            replace(&file, "new").unwrap();
            let about = file.metadata().unwrap();
            assert_eq!((about.gid(), about.mode() & 0o777), (group, 0o640));
            assert_eq!(fs::read_to_string(&file).unwrap(), "new");
        }
    }

    /// A web server may only be able to read it by the owner or group that it has.
    #[cfg(unix)]
    #[test]
    fn a_file_that_others_could_no_longer_read_is_refused() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let dir = tempfile::tempdir().unwrap();
        let is_root = dir.path().metadata().unwrap().uid() == 0;
        let of_root = ["/etc/sudoers", "/etc/shadow", "/etc/master.passwd"];
        let secret = of_root.iter().find_map(|path| {
            let about = fs::metadata(path).ok()?;
            (about.mode() & 0o004 == 0).then_some(about)
        });
        let new = File::create_new(dir.path().join("a")).unwrap();
        if let Some(secret) = secret.filter(|_| !is_root) {
            assert!(keep_rights(&secret, &new).is_err());
        }
        // One for everybody is as good as before. But it never runs as somebody else.
        let public = fs::metadata("/etc/passwd").unwrap();
        keep_rights(&public, &new).unwrap();
        let mode = new.metadata().unwrap().permissions().mode();
        assert_eq!(mode & 0o7777, public.mode() & 0o777);
    }

    #[cfg(unix)]
    #[test]
    fn a_new_file_is_private_until_it_has_its_rights() {
        use std::os::unix::fs::MetadataExt;
        let dir = tempfile::tempdir().unwrap();
        let file = new_file(&dir.path().join("a")).unwrap();
        assert_eq!(file.metadata().unwrap().mode() & 0o777, 0o600);
        assert!(new_file(&dir.path().join("a")).is_err());
    }
}
