//! Where a file or folder really is.

use std::io;
use std::path::{Path, PathBuf};

#[cfg(not(target_os = "wasi"))]
use crate::windows;

/// The place without links and `..`. It fails if nothing is there.
#[cfg(not(target_os = "wasi"))]
pub(crate) fn real_path(path: &Path) -> io::Result<PathBuf> {
    path.canonicalize().map(windows::usual)
}

/// A path for messages, pages and reports. It has `/` on Windows too.
pub(crate) fn shown(path: impl AsRef<Path>) -> String {
    let path = path.as_ref().display().to_string();
    match cfg!(windows) {
        true => path.replace('\\', "/"),
        false => path,
    }
}

/// How many links a system follows one after the other, at most.
const LINK_LIMIT: usize = 40;

/// Every place that a link leads to, one after the other. The last one may not
/// be there. The folders in these are without links.
pub(crate) fn link_targets(path: &Path) -> Vec<PathBuf> {
    let mut targets = Vec::new();
    let mut next = path.to_owned();
    while targets.len() < LINK_LIMIT
        && let Ok(target) = next.read_link()
    {
        let target = next.parent().unwrap_or(path).join(target);
        let (Some(folder), Some(name)) = (target.parent(), target.file_name()) else {
            break;
        };
        let Ok(folder) = real_path(folder) else { break };
        next = folder.join(name);
        targets.push(next.clone());
    }
    targets
}

/// WASI can't tell, so this goes by the names. A link could lead anywhere, so
/// there may be none on the way.
#[cfg(target_os = "wasi")]
pub(crate) fn real_path(path: &Path) -> io::Result<PathBuf> {
    use std::path::Component;

    let mut real = PathBuf::from("/");
    for part in path.components() {
        match part {
            Component::Normal(name) => real.push(name),
            Component::ParentDir => {
                real.pop();
            }
            _ => continue,
        }
        // What is above the folders this program was given can't be seen.
        if real.is_symlink() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "this is a link, which is not followed here",
            ));
        }
    }
    real.metadata()?;
    Ok(real)
}
