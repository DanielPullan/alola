//! Clears up what a program left behind that ended while it was writing. Only names that the
//! app itself gives, and only if that program is gone.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use alola::fetch::system_program;

use crate::files::NEW;
use crate::pages::Content;
use crate::sites::Open;
use crate::trouble::Trouble;

const MOST_DEPTH: usize = 16;

/// The number of the program that made a file with this name.
fn maker(name: &str) -> Option<u32> {
    let numbers = name.strip_prefix(NEW)?;
    let (maker, count) = numbers.split_once('-').unwrap_or((numbers, "0"));
    let is_number = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    (is_number(maker) && is_number(count)).then_some(())?;
    maker.parse().ok()
}

/// Whether a program is gone. If nobody can tell, it isn't.
fn is_gone(id: u32) -> bool {
    if id == std::process::id() {
        return false;
    }
    let (name, words) = match cfg!(windows) {
        true => (
            "tasklist",
            vec![
                "/NH".into(),
                "/FO".into(),
                "CSV".into(),
                "/FI".into(),
                format!("PID eq {id}"),
            ],
        ),
        false => (
            "ps",
            vec!["-o".into(), "pid=".into(), "-p".into(), id.to_string()],
        ),
    };
    let Ok(program) = system_program(name) else {
        return false;
    };
    let mut command = Command::new(program);
    command
        .args(words)
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        // No window of its own.
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    }
    let Ok(done) = command.output() else {
        return false;
    };
    let said = String::from_utf8_lossy(&done.stdout);
    match cfg!(windows) {
        true => done.status.success() && !said.contains(&format!("\"{id}\"")),
        // It ends with 1 and says nothing if there is none.
        false => done.status.code() == Some(1) && said.trim().is_empty(),
    }
}

/// The files and folders with such a name, without following links.
fn find(folder: &Path, depth: usize, found: &mut Vec<(u32, PathBuf)>) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let (Ok(kind), Ok(name)) = (entry.file_type(), entry.file_name().into_string()) else {
            continue;
        };
        if let Some(maker) = maker(&name) {
            found.push((maker, entry.path()));
        } else if kind.is_dir() && depth > 0 && !name.starts_with('.') {
            find(&entry.path(), depth - 1, found);
        }
    }
}

/// Clears up in the folders of a site and in what the app keeps for it. What can't be done
/// is left for the next time.
pub fn clear(site: &Open, content: &Content) {
    let mut gone = HashMap::new();
    let mut of = |folder: &Path, depth: usize| {
        let mut found = Vec::new();
        find(folder, depth, &mut found);
        found.retain(|(maker, _)| *gone.entry(*maker).or_insert_with(|| is_gone(*maker)));
        found.into_iter().map(|(_, path)| path).collect::<Vec<_>>()
    };
    let is_file =
        |path: &Path| fs::symlink_metadata(path).is_ok_and(|about| about.file_type().is_file());
    for path in of(&content.folder, MOST_DEPTH) {
        if is_file(&path) && rescue(site, content, &path).is_ok() {
            let _ = fs::remove_file(&path);
        }
    }
    let unsaved = site.state.unsaved();
    for path in of(&unsaved, 0) {
        if is_file(&path) && site.state.rescue_safety(&path).is_ok() {
            let _ = fs::remove_file(&path);
        }
    }
    // The pictures came from elsewhere, and those that they replace stay until the end.
    for path in of(&site.root.join("assets"), MOST_DEPTH) {
        if is_file(&path) {
            let _ = fs::remove_file(&path);
        }
    }
    // Half a copy of a theme.
    for path in of(&site.root.join("themes"), 0) {
        if fs::symlink_metadata(&path).is_ok_and(|about| about.file_type().is_dir()) {
            let _ = fs::remove_dir_all(&path);
        }
    }
    // Settings can't go into the bin, so those that are nowhere else stay.
    let config = site.root.join("config");
    for path in of(&config, 0) {
        let Ok(bytes) = fs::read(&path) else { continue };
        let mut others = fs::read_dir(&config).into_iter().flatten().flatten();
        let is_elsewhere = bytes.is_empty()
            || others.any(|other| {
                other.path() != path && fs::read(other.path()).is_ok_and(|other| other == bytes)
            });
        if is_file(&path) && is_elsewhere {
            let _ = fs::remove_file(&path);
        }
    }
}

/// Puts the text of such a file into the bin if it is nowhere else.
fn rescue(site: &Open, content: &Content, path: &Path) -> Result<(), Trouble> {
    let bytes = fs::read(path).map_err(|e| Trouble::io("read", path, &e))?;
    let text = String::from_utf8_lossy(&bytes);
    if text.trim().is_empty() {
        return Ok(());
    }
    let is_page = content
        .all()?
        .iter()
        .any(|(_, page, _)| fs::read(page).is_ok_and(|b| b == bytes));
    if is_page || site.state.has_text(&text) {
        return Ok(());
    }
    // Nobody knows any more which page it was for.
    let folder = path
        .parent()
        .and_then(|folder| folder.strip_prefix(&content.folder).ok());
    let folder = folder.map(alola::shown_path).unwrap_or_default();
    let name = format!("_unsaved{}", content.config.content_ext);
    let file = match folder.is_empty() {
        true => name,
        false => format!("{folder}/{name}"),
    };
    site.state.keep(&file, &text).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_own_names_of_programs_that_are_gone() {
        assert_eq!(maker(".alola-new-12-3"), Some(12));
        assert_eq!(maker(".alola-new-12"), Some(12));
        for name in [
            ".alola-new-",
            ".alola-new-12-",
            ".alola-new-a-1",
            ".alola-new-12-3.md",
            "alola-new-12-3",
            ".alola-new-+1-2",
            ".alola-new-1-2-3",
        ] {
            assert_eq!(maker(name), None, "{name}");
        }
        assert!(!is_gone(std::process::id()));
        let mut child = Command::new(std::env::current_exe().unwrap())
            .arg("--list")
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let id = child.id();
        child.wait().unwrap();
        assert!(is_gone(id));
        // The one that runs these tests, or 1, is somebody else's and still there.
        #[cfg(unix)]
        assert!(!is_gone(std::os::unix::process::parent_id()) && !is_gone(1));
    }
}
