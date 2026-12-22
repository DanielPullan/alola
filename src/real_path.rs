//! Where a file or folder really is.

use std::io;
use std::path::{Path, PathBuf};

/// The place without links and `..`. It fails if nothing is there.
#[cfg(not(target_os = "wasi"))]
pub(crate) fn real_path(path: &Path) -> io::Result<PathBuf> {
    path.canonicalize()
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
