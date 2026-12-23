//! The folder that an export goes into.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};

use super::names::fits_windows;
use crate::real_path::{real_path, shown};
use crate::windows;

pub(super) enum Written {
    Yes,
    /// Another file has this name, as the system sees it.
    Taken,
    /// Windows can't have a file with this name, or takes it for something else.
    Unfit,
}

/// What messages say of it.
pub(super) const UNFIT: &str = "Windows can't have a file with this name";

/// Writes files into one folder, and nowhere else.
pub(super) struct OutFolder {
    folder: PathBuf,
    /// What was made, in this order.
    made: Vec<PathBuf>,
    folders: HashSet<PathBuf>,
    /// How many bytes may still be written, if there is a limit.
    left: Option<u64>,
    /// Whether names have to be good for Windows, where `a:b` is a part of `a`.
    is_for_windows: bool,
    /// Whether only the owner may read what is made.
    #[cfg(unix)]
    pub(super) is_closed: bool,
}

impl OutFolder {
    pub(super) fn new(out: &Path, limit: Option<u64>) -> Result<OutFolder> {
        if let Some(why) = windows::refuses(out) {
            bail!("{}: {why}", shown(out));
        }
        let mut missing: Vec<&Path> = out
            .ancestors()
            .take_while(|path| !path.as_os_str().is_empty() && !path.exists())
            .collect();
        missing.reverse();
        let mut folder = OutFolder {
            folder: PathBuf::new(),
            made: Vec::new(),
            folders: HashSet::new(),
            left: limit,
            is_for_windows: cfg!(windows),
            #[cfg(unix)]
            is_closed: false,
        };
        for path in missing {
            match fs::create_dir(path) {
                Ok(()) => folder.made.push(path.to_owned()),
                // Such as `new/..`, or somebody else was faster.
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                Err(e) => {
                    folder.undo();
                    return Err(e).with_context(|| format!("cannot make {}", shown(out)));
                }
            }
        }
        match real_path(out) {
            Ok(real) => folder.folder = real,
            Err(e) => {
                folder.undo();
                return Err(e).with_context(|| format!("cannot use {}", shown(out)));
            }
        }
        Ok(folder)
    }

    /// Its real place.
    #[cfg(not(target_os = "wasi"))]
    pub(super) fn place(&self) -> &Path {
        &self.folder
    }

    /// Makes a folder that has nothing in it.
    #[cfg(not(target_os = "wasi"))]
    pub(super) fn make_folder(&mut self, name: &str) -> Result<()> {
        if self.is_unfit(name) {
            bail!("{name} can't be made, as {UNFIT}");
        }
        // The folders on the way to a file in it.
        self.path_of(&format!("{name}/file")).map(|_| ())
    }

    /// Makes a link to `target`, which is in this folder too. `name` and
    /// `target` are paths in it.
    #[cfg(unix)]
    pub(super) fn link(&mut self, name: &str, target: &str) -> Result<Written> {
        let Some(path) = self.path_of(name)? else {
            return Ok(Written::Taken);
        };
        let target = "../".repeat(name.matches('/').count()) + target;
        let target = if target.is_empty() { "." } else { &*target };
        match std::os::unix::fs::symlink(target, &path) {
            Ok(()) => self.made.push(path),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => return Ok(Written::Taken),
            Err(e) => return Err(cannot_write(name, e)),
        }
        Ok(Written::Yes)
    }

    fn is_unfit(&self, name: &str) -> bool {
        self.is_for_windows && !fits_windows(name)
    }

    fn create_dir(&self, path: &Path) -> std::io::Result<()> {
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        if self.is_closed {
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        }
        builder.create(path)
    }

    /// The place of a new file. This makes the folders on the way. `None` if one
    /// of them has the name of a file.
    fn path_of(&mut self, name: &str) -> Result<Option<PathBuf>> {
        let mut path = self.folder.clone();
        let mut parts = name.split('/').peekable();
        while let Some(part) = parts.next() {
            let mut components = Path::new(part).components();
            let is_plain = matches!(components.next(), Some(Component::Normal(same)) if same == part)
                && components.next().is_none();
            if !is_plain {
                bail!("{name} can't be the name of a file");
            }
            path.push(part);
            if parts.peek().is_some() && !self.folders.contains(&path) {
                match self.create_dir(&path) {
                    Ok(()) => self.made.push(path.clone()),
                    Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                        // It may be ours, with other capitals.
                        if !fs::symlink_metadata(&path)?.is_dir() {
                            return Ok(None);
                        }
                    }
                    Err(e) => return Err(cannot_write(name, e)),
                }
                self.folders.insert(path.clone());
            }
        }
        Ok(Some(path))
    }

    /// Writes a new file. It never replaces one, and follows no link.
    pub(super) fn write(&mut self, name: &str, from: &mut impl Read) -> Result<Written> {
        if self.is_unfit(name) {
            return Ok(Written::Unfit);
        }
        let Some(path) = self.path_of(name)? else {
            return Ok(Written::Taken);
        };
        let mut options = File::options();
        #[cfg(unix)]
        if self.is_closed {
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        }
        let mut file = match options.write(true).create_new(true).open(&path) {
            Ok(file) => file,
            Err(e) if matches!(e.kind(), ErrorKind::AlreadyExists | ErrorKind::IsADirectory) => {
                return Ok(Written::Taken);
            }
            Err(e) => return Err(cannot_write(name, e)),
        };
        self.made.push(path);
        // One more than there may be, to notice that there are more.
        let most = self.left.map_or(u64::MAX, |left| left.saturating_add(1));
        let length = std::io::copy(&mut from.take(most), &mut file)
            .and_then(|length| file.flush().map(|()| length))
            .map_err(|e| cannot_write(name, e))?;
        if let Some(left) = &mut self.left {
            *left = left.checked_sub(length).ok_or_else(|| {
                anyhow!(
                    "the export is too large, and stopped at {name} (hint: `alola build` on a \
                     computer of your own has no limit)"
                )
            })?;
        }
        Ok(Written::Yes)
    }

    /// Takes away what was made, the last first.
    pub(super) fn undo(&self) {
        for path in self.made.iter().rev() {
            // There is no one to tell if this fails, and the first error counts.
            let _ = fs::remove_file(path).or_else(|_| fs::remove_dir(path));
        }
    }
}

fn cannot_write(name: &str, error: std::io::Error) -> anyhow::Error {
    anyhow!("cannot write {name}: {error}")
}

/// Refuses a folder for the export that isn't empty, or that is in the site, as
/// it would become a part of it.
pub(super) fn check(root: &Path, out: &Path) -> Result<()> {
    match fs::read_dir(out) {
        Ok(mut entries) => {
            if entries.next().is_some() {
                bail!(
                    "{} is not empty (hint: --out needs a new folder)",
                    shown(out)
                );
            }
        }
        Err(e) if e.kind() == ErrorKind::NotFound && !out.is_symlink() => {}
        Err(e) => return Err(e).with_context(|| format!("cannot use {}", shown(out))),
    }
    let real = place_to_be(out).with_context(|| format!("cannot use {}", shown(out)))?;
    if real_path(root).is_ok_and(|root| real.starts_with(root)) {
        bail!(
            "{} is in the site's own folder (hint: --out needs a folder outside)",
            shown(out)
        );
    }
    Ok(())
}

/// The real place of a folder that may not be there yet.
pub(super) fn place_to_be(path: &Path) -> Result<PathBuf> {
    let mut missing = Vec::new();
    let mut there = match path.as_os_str().is_empty() {
        true => Path::new("."),
        false => path,
    };
    loop {
        match real_path(there) {
            Ok(real) => {
                return Ok(missing
                    .iter()
                    .rev()
                    .fold(real, |path, name| path.join(name)));
            }
            Err(e) if e.kind() != ErrorKind::NotFound || there.is_symlink() => return Err(e.into()),
            Err(_) => {}
        }
        let Some(Component::Normal(name)) = there.components().next_back() else {
            bail!("there is no such folder");
        };
        missing.push(name.to_owned());
        there = match there.parent() {
            Some(parent) if parent.as_os_str().is_empty() => Path::new("."),
            Some(parent) => parent,
            None => bail!("there is no such folder"),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_windows_reads_in_another_way_is_not_written() {
        let dir = tempfile::tempdir().unwrap();
        let mut out = OutFolder::new(&dir.path().join("out"), None).unwrap();
        out.is_for_windows = true;
        let mut write = |name: &str| out.write(name, &mut &b"x"[..]).unwrap();
        for name in ["a:b", "a/con.html", "tags/c: x/index.html", "a./b", "a "] {
            assert!(matches!(write(name), Written::Unfit), "{name}");
        }
        assert!(matches!(write("a/b.html"), Written::Yes));
        assert!(out.make_folder("aux").is_err());
        let made = fs::read_dir(dir.path().join("out")).unwrap().count();
        assert_eq!(made, 1);
    }
}
