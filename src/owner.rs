//! What root may change. In a folder that somebody else can write to, that user can put
//! a link in the place of a file at any moment, and root would write to where it leads.

use std::path::Path;

use anyhow::Result;

/// The rights with which a group, or everybody, can write.
pub(crate) const GROUP: u32 = 0o020;
pub(crate) const ALL: u32 = 0o002;

/// An error if this program runs as root and somebody else can change one of `paths`.
/// `writable` are the rights that count for that. Those that aren't there are left out.
pub(crate) fn check(paths: &[&Path], writable: u32) -> Result<()> {
    #[cfg(unix)]
    if is_root() {
        return check_for(0, paths, writable);
    }
    let _ = (paths, writable);
    Ok(())
}

pub(crate) fn is_root() -> bool {
    // SAFETY: it only gives a number, and can't fail.
    #[cfg(unix)]
    return unsafe { libc::geteuid() } == 0;
    #[cfg(not(unix))]
    false
}

/// The same for the user with this number, whose files count as safe, as those of root do.
#[cfg(unix)]
fn check_for(user: u32, paths: &[&Path], writable: u32) -> Result<()> {
    use std::io;
    use std::os::unix::fs::MetadataExt;

    use crate::real_path::{real_path, shown};

    /// In such a folder, as in `/tmp`, nobody can rename what is somebody else's.
    const STICKY: u32 = 0o1000;
    for path in paths {
        let real = match real_path(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            real => real?,
        };
        // Whoever can write to a folder above can swap the whole of it.
        for (up, place) in real.ancestors().enumerate() {
            let about = place.symlink_metadata()?;
            let name = shown(place);
            let owner = about.uid();
            if owner != 0 && owner != user {
                anyhow::bail!(
                    "{name} belongs to another user, who could make root change other files \
                     (hint: as that user, start the same with sudo -u '#{owner}')"
                );
            }
            let mode = about.mode();
            if mode & writable != 0 && (up == 0 || mode & STICKY == 0) {
                anyhow::bail!(
                    "others can write to {name}, and could make root change other files (hint: \
                     start the same without sudo, as a user who may write there)"
                );
            }
        }
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs::{self, Permissions};
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};

    use super::*;

    #[test]
    fn what_others_can_change_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let me = dir.path().metadata().unwrap().uid();
        let path = |name: &str| dir.path().join(name);
        fs::create_dir_all(path("site/config")).unwrap();
        fs::write(path("site/config/a.yml"), "").unwrap();
        symlink(path("site"), path("link")).unwrap();
        let set_mode = |name: &str, mode| {
            fs::set_permissions(path(name), Permissions::from_mode(mode)).unwrap();
        };
        let all = [path("site"), path("link/config/a.yml"), path("site/none")];
        // The folder itself too, as some systems let the group write to what is new.
        for name in ["", "site", "site/config"] {
            set_mode(name, 0o755);
        }
        set_mode("site/config/a.yml", 0o644);
        let is_fine = |user, writable| {
            let paths: Vec<&Path> = all.iter().map(|path| &**path).collect();
            check_for(user, &paths, writable).is_ok()
        };
        assert!(is_fine(me, GROUP | ALL));
        // To somebody else, none of this is safe.
        assert!(me == 0 || !is_fine(me + 1, GROUP | ALL));
        for name in ["site", "site/config", "site/config/a.yml"] {
            let before = path(name).metadata().unwrap().permissions();
            set_mode(name, 0o775);
            assert!(!is_fine(me, GROUP | ALL), "{name}");
            assert!(is_fine(me, ALL), "{name}");
            set_mode(name, 0o757);
            assert!(!is_fine(me, ALL), "{name}");
            fs::set_permissions(path(name), before).unwrap();
        }
        // As in `/tmp`, but not for what is to be written to.
        set_mode("site/config", 0o1777);
        assert!(is_fine(me, GROUP | ALL));
        let config = path("site/config");
        assert!(check_for(me, &[&config], ALL).is_err());
    }
}
