//! What Windows makes of names and paths. It has rules of its own, and reads many
//! names in more than one way. All but the last few functions here only look at
//! names, so they are tested on every system.

use std::borrow::Cow;
use std::path::{Component, Path, PathBuf};

/// Names that Windows keeps for devices, also with an ending.
const DEVICES: [&str; 4] = ["aux", "con", "nul", "prn"];

/// Devices that people don't know of. Nobody needs a warning about them, but
/// they are never opened.
const RARE_DEVICES: [&str; 2] = ["conin$", "conout$"];

/// The name without its endings, which don't matter for a device.
fn stem(name: &str) -> String {
    let stem = name.split('.').next().unwrap_or("");
    stem.trim_end().to_lowercase()
}

/// Whether this is a port such as `com1`, with one of these numbers.
fn is_port(stem: &str, numbers: &str) -> bool {
    let number = stem.strip_prefix("com").or(stem.strip_prefix("lpt"));
    let mut number = number.unwrap_or("").chars();
    number.next().is_some_and(|c| numbers.contains(c)) && number.next().is_none()
}

/// Whether Windows can have a file or folder with this name.
pub(crate) fn fits(name: &str) -> bool {
    let stem = stem(name);
    !name.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*'])
        && !name.contains(char::is_control)
        && !name.ends_with(['.', ' '])
        && !DEVICES.contains(&&*stem)
        && !is_port(&stem, "123456789")
}

/// Whether Windows takes this name for that of a file, and for no other name. It
/// takes `a.md:x` and `a.md.` for `a.md`, and `con.txt` for the keyboard. Short names,
/// such as `CONFIG~1`, and names in another case can't be told by the name alone:
/// see `is_way_on_disk`.
pub(crate) fn is_plain_name(name: &str) -> bool {
    let stem = stem(name);
    fits(name) && !RARE_DEVICES.contains(&&*stem) && !is_port(&stem, "¹²³")
}

/// Whether these names are the ones on the disk, letter by letter. `real` is where
/// they lead from `folder`, as the system says, and `folder` is without links.
pub(crate) fn is_way_on_disk(names: &[String], real: &Path, folder: &Path) -> bool {
    real.strip_prefix(folder)
        .is_ok_and(|inside| inside.iter().eq(names.iter().map(String::as_str)))
}

/// The usual form of a path such as `\\?\C:\site`, which Windows gives for a
/// real place. `None` if it has no other form.
pub(crate) fn usual_path(path: &str) -> Option<String> {
    let rest = path.strip_prefix(r"\\?\")?;
    if let Some(share) = rest.strip_prefix(r"UNC\") {
        return Some(format!(r"\\{share}"));
    }
    let is_drive =
        matches!(rest.as_bytes(), [drive, b':', b'\\', ..] if drive.is_ascii_alphabetic());
    is_drive.then(|| rest.to_owned())
}

/// A word for a command line of Windows, for `cmd` and for PowerShell. No name of a
/// file has a `"` in it.
pub fn quoted(name: &str) -> String {
    let name = name.replace('"', "");
    // Before the last `"`, each `\` counts only if there are two.
    let last = name.len() - name.trim_end_matches('\\').len();
    format!("\"{name}{}\"", r"\".repeat(last))
}

/// The first name in a path that Windows can't have.
fn unfit(path: &Path) -> Option<Cow<'_, str>> {
    let names = path.components().filter_map(|part| match part {
        Component::Normal(name) => Some(name.to_string_lossy()),
        _ => None,
    });
    let mut names = names.filter(|name| !fits(name));
    names.next()
}

/// Why no folder can have this path here, if that is so.
pub(crate) fn refuses(path: &Path) -> Option<String> {
    let name = unfit(path).filter(|_| cfg!(windows))?;
    Some(format!(
        "Windows can't have a folder with the name \"{name}\" (hint: choose another one)"
    ))
}

/// Whether this is a name on the disk that can't be used here. Other systems and
/// Linux in Windows can leave such files.
pub(crate) fn is_odd_here(name: &str) -> bool {
    cfg!(windows) && !is_plain_name(name)
}

/// The name as rules about names have it. On Windows, `Config` is the folder `config`.
pub(crate) fn as_known(name: &str) -> Cow<'_, str> {
    match cfg!(windows) {
        true => name.to_lowercase().into(),
        false => name.into(),
    }
}

/// Without `\\?\` at its start.
pub(crate) fn usual(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(usual_path) {
        Some(usual) if cfg!(windows) => usual.into(),
        _ => path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_windows_reads_in_its_own_way() {
        for name in [
            "x.md::$DATA",
            "a.css:b",
            "a.css.",
            "a.css ",
            "a.css. .",
            "a\\b",
            "..\\config",
            "\\\\server\\share",
            "C:",
            "c:a.css",
            "CON",
            "con.txt",
            "nul",
            "NUL.tar.gz",
            "aux .css",
            "Prn.",
            "COM1",
            "com9.css",
            "LPT1.txt",
            "com¹",
            "COM².css",
            "LPT³",
            "CONIN$",
            "conout$.txt",
            "a?b",
            "a*",
            "<a>",
            "a|b",
            "a\"b",
            "a\tb",
        ] {
            assert!(!is_plain_name(name), "{name}");
        }
        for name in [
            "a.css",
            "A.CSS",
            "config",
            "console.css",
            "com",
            "com10.css",
            "com1a",
            "lpt",
            "null",
            "aux-1.css",
            "a.con",
            "a..css",
            " a.css",
            "~a",
            "CONFIG~1",
            "café.css",
            "島.md",
            "com٣",
        ] {
            assert!(is_plain_name(name), "{name}");
        }
        // The notes say nothing of these, as before.
        assert!(fits("com¹") && fits("conin$"));
    }

    #[test]
    fn only_the_names_on_the_disk_lead_to_a_file() {
        let folder = Path::new("site").join("assets");
        let real = folder.join("Long name").join("a.css");
        let is_it = |names: &[&str]| {
            let names: Vec<String> = names.iter().map(|name| (*name).to_owned()).collect();
            is_way_on_disk(&names, &real, &folder)
        };
        assert!(is_it(&["Long name", "a.css"]));
        for names in [
            &["long name", "a.css"][..],
            &["Long name", "A.CSS"],
            &["LONGNA~1", "a.css"],
            &["Long name", "a.css."],
            &["Long name"],
            &["a.css"],
            &[],
        ] {
            assert!(!is_it(names), "{names:?}");
        }
        assert!(!is_way_on_disk(
            &["a.css".into()],
            Path::new("a.css"),
            &folder
        ));
    }

    #[test]
    fn paths_have_their_usual_form() {
        for (path, wanted) in [
            (r"\\?\C:\site", Some(r"C:\site")),
            (r"\\?\c:\", Some(r"c:\")),
            (r"\\?\UNC\server\share\site", Some(r"\\server\share\site")),
            (r"\\?\Volume{1-2}\site", None),
            (r"\\?\C:", None),
            (r"C:\site", None),
            (r"\\server\share", None),
        ] {
            assert_eq!(usual_path(path).as_deref(), wanted, "{path}");
        }
    }

    #[test]
    fn a_word_for_the_command_line() {
        for (name, wanted) in [
            ("my blog", r#""my blog""#),
            (r"C:\my blog\", r#""C:\my blog\\""#),
            (r"C:\", r#""C:\\""#),
            (r#"a" & b"#, r#""a & b""#),
        ] {
            assert_eq!(quoted(name), wanted);
        }
    }

    #[test]
    fn a_folder_for_the_output_needs_a_name_that_windows_can_have() {
        let odd = |path: &str| unfit(Path::new(path)).map(Cow::into_owned);
        assert_eq!(odd("sites/blog"), None);
        assert_eq!(odd("../blog/."), None);
        assert_eq!(odd("sites/notes:new/a").as_deref(), Some("notes:new"));
        assert_eq!(odd("sites/con").as_deref(), Some("con"));
        assert_eq!(odd("blog.").as_deref(), Some("blog."));
        assert_eq!(refuses(Path::new("con")).is_some(), cfg!(windows));
    }

    /// Nothing changes elsewhere.
    #[test]
    #[cfg(not(windows))]
    fn other_systems_have_rules_of_their_own() {
        assert!(!is_odd_here("a:b") && !is_odd_here("con"));
        assert_eq!(as_known("Config"), "Config");
        let path = PathBuf::from(r"\\?\C:\site");
        assert_eq!(usual(path.clone()), path);
    }
}
