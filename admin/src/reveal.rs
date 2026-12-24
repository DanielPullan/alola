//! Shows a folder or a file in Finder, Explorer or the like.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use alola::fetch::system_program;

use crate::pages::Content;
use crate::publish::Way;
use crate::publishing;
use crate::sites::Open;
use crate::trouble::{Trouble, odd_request};

/// The place that is meant: the site's folder, the one that it is published to, or a page.
pub fn place(site: &Open, what: &str, file: Option<&str>) -> Result<PathBuf, Trouble> {
    match (what, file) {
        ("site", None) => Ok(site.root.clone()),
        ("page", Some(file)) => Content::of(site)?.existing(file),
        ("out", None) => match publishing::way(site) {
            Some(Way::Folder { folder }) if folder.is_absolute() && folder.is_dir() => Ok(folder),
            _ => Err(Trouble::new(
                422,
                "The folder with the finished site isn't there.",
                "Look at where the site goes, in the settings.",
            )),
        },
        _ => Err(odd_request("what is site, out or page")),
    }
}

/// The program that shows a place. A file is only shown, never opened, and a folder never
/// counts as a program, whatever its name is.
fn command(place: &Path) -> anyhow::Result<Command> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // It isn't in the folder with the others.
        let mut command = Command::new(system_program(r"..\explorer")?);
        // It reads its arguments in a way of its own. No path here can have a quote in it.
        command.raw_arg(format!("/select,\"{}\"", place.display()));
        Ok(command)
    }
    #[cfg(not(windows))]
    if cfg!(target_os = "macos") {
        let mut command = Command::new(system_program("open")?);
        command.arg("-R").arg(place);
        Ok(command)
    } else {
        let mut command = Command::new(system_program("xdg-open")?);
        command.arg(match place.is_dir() {
            true => place,
            false => place.parent().unwrap_or(place),
        });
        Ok(command)
    }
}

/// Starts a program, which nobody has to wait for. No shell reads its arguments.
pub fn start(mut command: Command) -> std::io::Result<()> {
    command.stdin(Stdio::null());
    command.stdout(Stdio::null()).stderr(Stdio::null());
    let mut child = command.spawn()?;
    // Some end only with the window.
    std::thread::spawn(move || child.wait());
    Ok(())
}

pub fn reveal(place: &Path) -> Result<(), Trouble> {
    let started = command(place).and_then(|command| Ok(start(command)?));
    started.map_err(|e| {
        let error = format!("The folder can't be shown: {e:#}.");
        let hint = format!("It is {}.", alola::shown_path(place));
        Trouble::new(500, error, hint)
    })
}
