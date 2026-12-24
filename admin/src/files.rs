//! Writes files so that there is always a whole one, and never takes the place of one
//! that nobody has asked about.

use std::fs::{self, File, Metadata, Permissions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

/// How long another program may have a file open, which on Windows stops all changes.
const PATIENCE: Duration = Duration::from_secs(2);

/// How the name of a file starts that isn't finished. The number of the program follows.
pub const NEW: &str = ".alola-new-";

/// The SHA-256 of a text, in hex.
pub fn hash(bytes: &[u8]) -> String {
    let hash = Sha256::digest(bytes);
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A new file beside the one that is meant. It is gone when this is dropped.
struct Beside {
    path: PathBuf,
    file: Option<File>,
}

impl Beside {
    /// Only the person can read it. Alola and Pico leave out what starts with a dot.
    fn new(target: &Path, bytes: &[u8]) -> io::Result<Beside> {
        static NUMBER: AtomicUsize = AtomicUsize::new(0);
        let folder = target.parent().unwrap_or(Path::new("."));
        let mut options = File::options();
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.write(true).create_new(true);
        loop {
            let number = NUMBER.fetch_add(1, Ordering::Relaxed);
            let path = folder.join(format!("{NEW}{}-{number}", std::process::id()));
            let mut file = match options.open(&path) {
                // One that was left behind.
                Err(e) if e.kind() == ErrorKind::AlreadyExists && number < 10_000 => continue,
                file => file?,
            };
            let written = file.write_all(bytes);
            let beside = Beside {
                path,
                file: Some(file),
            };
            return written.map(|()| beside);
        }
    }

    /// Windows can't rename a file that is open.
    fn finish(&mut self) -> io::Result<()> {
        match self.file.take() {
            Some(file) => file.sync_all(),
            None => Ok(()),
        }
    }
}

impl Drop for Beside {
    fn drop(&mut self) {
        self.file = None;
        let _ = fs::remove_file(&self.path);
    }
}

/// Tries again for a while if another program has the file open.
pub fn patiently<T>(work: impl Fn() -> io::Result<T>) -> io::Result<T> {
    let start = Instant::now();
    loop {
        match work() {
            Err(e) if cfg!(windows) && is_in_use(&e) && start.elapsed() < PATIENCE => {
                std::thread::sleep(Duration::from_millis(20));
            }
            done => return done,
        }
    }
}

/// Also for the numbers that Windows has for a file which is in use.
fn is_in_use(error: &io::Error) -> bool {
    error.kind() == ErrorKind::PermissionDenied || matches!(error.raw_os_error(), Some(32 | 33))
}

/// So that the name is on the disk too. Not every system can do it.
pub fn sync_folder(path: &Path) {
    if cfg!(unix)
        && let Some(folder) = path.parent()
        && let Ok(folder) = File::open(folder)
    {
        let _ = folder.sync_all();
    }
}

/// Puts a new text in the place of a file, which keeps its rights. `is_still_it` is asked
/// at the last moment. If it fails, or anything else does, the file is as it was.
pub fn replace<E: From<io::Error>>(
    path: &Path,
    bytes: &[u8],
    is_still_it: impl FnOnce() -> Result<(), E>,
) -> Result<(), E> {
    let about = path.metadata()?;
    if about.permissions().readonly() {
        let why = "the file is write-protected";
        return Err(io::Error::new(ErrorKind::PermissionDenied, why).into());
    }
    let mut new = Beside::new(path, bytes)?;
    if let Some(file) = &new.file {
        alola::themes::keep_rights(&about, file)?;
    }
    new.finish()?;
    is_still_it()?;
    patiently(|| fs::rename(&new.path, path))?;
    sync_folder(path);
    Ok(())
}

/// The rights that a new file gets from its folder.
#[cfg(unix)]
fn usual(folder: &Metadata) -> Option<Permissions> {
    use std::os::unix::fs::PermissionsExt;
    let mode = folder.permissions().mode() & 0o666;
    Some(Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn usual(_: &Metadata) -> Option<Permissions> {
    None
}

/// Makes a file. It is an error of the kind `AlreadyExists` if something is there.
pub fn place_new(path: &Path, bytes: &[u8], rights: Option<Permissions>) -> io::Result<()> {
    let folder = path.parent().unwrap_or(Path::new("."));
    let rights = match rights {
        Some(rights) => Some(rights),
        None => usual(&folder.metadata()?),
    };
    let mut new = Beside::new(path, bytes)?;
    if let (Some(rights), Some(file)) = (rights, &new.file) {
        file.set_permissions(rights)?;
    }
    new.finish()?;
    move_new(&new.path, path)
}

/// Gives a file another name. It is an error of the kind `AlreadyExists` if something has it.
pub fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    // A rename would take the place of what is there, and a second name never does.
    match fs::hard_link(from, to) {
        Ok(()) => {
            if let Err(e) = patiently(|| fs::remove_file(from)) {
                let _ = fs::remove_file(to);
                return Err(e);
            }
        }
        Err(e) if e.kind() == ErrorKind::AlreadyExists => return Err(e),
        // Some disks have no second names.
        Err(_) => {
            if to.symlink_metadata().is_ok() {
                return Err(ErrorKind::AlreadyExists.into());
            }
            patiently(|| fs::rename(from, to))?;
        }
    }
    sync_folder(to);
    Ok(())
}

/// For a name in which only capitals change, as some systems take both for the same.
pub fn respell(from: &Path, to: &Path) -> io::Result<()> {
    let is_same = match (from.canonicalize(), to.canonicalize()) {
        (Ok(from), Ok(to)) => from == to,
        _ => false,
    };
    match is_same {
        true => patiently(|| fs::rename(from, to)),
        false => move_new(from, to),
    }
}

/// Moves a file out of the way, to a place that is free, also on another disk.
pub fn move_away(from: &Path, to: &Path) -> io::Result<()> {
    if move_new(from, to).is_ok() {
        return Ok(());
    }
    let bytes = fs::read(from)?;
    place_new(to, &bytes, Some(from.metadata()?.permissions()))?;
    // Only what is safe in the other place goes.
    let gone = match fs::read(from)? == bytes {
        true => patiently(|| fs::remove_file(from)),
        false => Err(io::Error::other("the file has just changed")),
    };
    gone.inspect_err(|_| {
        let _ = fs::remove_file(to);
    })
}

/// Writes a file of the app itself, which only the person can read.
pub fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut new = Beside::new(path, bytes)?;
    new.finish()?;
    patiently(|| fs::rename(&new.path, path))?;
    sync_folder(path);
    Ok(())
}

/// Makes a folder of the app itself, and those above it.
pub fn private_folder(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}

/// The new text with the line ends of the old one, as a text field of a browser only knows
/// one kind. A text that has others comes from elsewhere and stays as it is.
pub fn with_line_ends(old: &str, new: &str) -> String {
    let mark = match old.starts_with('\u{feff}') && !new.starts_with('\u{feff}') {
        true => "\u{feff}",
        false => "",
    };
    if new.contains('\r') || !old.contains('\r') {
        return format!("{mark}{new}");
    }
    let old = lines(old.trim_start_matches('\u{feff}'));
    let ends = |wanted: &str| old.iter().filter(|(_, end)| *end == wanted).count();
    let mut usual = "\n";
    for end in ["\r", "\r\n"] {
        if ends(end) > ends(usual) {
            usual = end;
        }
    }
    let bare = new.trim_start_matches('\u{feff}');
    let new_lines = lines(bare);
    let own = own_lines(&old, &new_lines);
    let mut text = new[..new.len() - bare.len()].to_owned();
    for ((line, end), own) in new_lines.iter().zip(own) {
        text += line;
        text += match own.map_or("", |at| old[at].1) {
            _ if end.is_empty() => "",
            "" => usual,
            own => own,
        };
    }
    format!("{mark}{text}")
}

/// The most lines, those before times those after a change, that are compared one by one.
const MOST_COMPARED: usize = 9_000_000;

/// For each new line the old one that it was, also if its words have changed.
fn own_lines(old: &[(&str, &str)], new: &[(&str, &str)]) -> Vec<Option<usize>> {
    let same = |a: usize, b: usize| old[a].0 == new[b].0;
    let most = old.len().min(new.len());
    let first = (0..most).take_while(|at| same(*at, *at)).count();
    let from_end = |at: usize| (old.len() - 1 - at, new.len() - 1 - at);
    let last = (0..most - first)
        .take_while(|at| {
            let (a, b) = from_end(*at);
            same(a, b)
        })
        .count();
    let mut own = vec![None; new.len()];
    (0..first).for_each(|at| own[at] = Some(at));
    (0..last).for_each(|at| {
        let (a, b) = from_end(at);
        own[b] = Some(a);
    });
    let (rows, columns) = (old.len() - first - last, new.len() - first - last);
    // How many lines stay from here to the end, for each two places.
    let is_small = rows.saturating_mul(columns) <= MOST_COMPARED;
    let mut stay = vec![
        0_u32;
        if is_small {
            (rows + 1) * (columns + 1)
        } else {
            0
        }
    ];
    let at = |a: usize, b: usize| a * (columns + 1) + b;
    let mut pairs = Vec::new();
    if is_small {
        for a in (0..rows).rev() {
            for b in (0..columns).rev() {
                stay[at(a, b)] = match same(first + a, first + b) {
                    true => stay[at(a + 1, b + 1)] + 1,
                    false => stay[at(a + 1, b)].max(stay[at(a, b + 1)]),
                };
            }
        }
        let (mut a, mut b) = (0, 0);
        while a < rows && b < columns {
            if same(first + a, first + b) {
                pairs.push((a, b));
                (a, b) = (a + 1, b + 1);
            } else if stay[at(a + 1, b)] >= stay[at(a, b + 1)] {
                a += 1;
            } else {
                b += 1;
            }
        }
    }
    pairs.push((rows, columns));
    let (mut a, mut b) = (0, 0);
    for (next_a, next_b) in pairs {
        // As many lines as before, so each is the one that was there.
        if next_a - a == next_b - b {
            (0..next_b - b).for_each(|at| own[first + b + at] = Some(first + a + at));
        }
        if next_b < columns {
            own[first + next_b] = Some(first + next_a);
        }
        (a, b) = (next_a + 1, next_b + 1);
    }
    own
}

/// Each line with its end.
fn lines(text: &str) -> Vec<(&str, &str)> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(['\r', '\n']) {
        let end = if rest[at..].starts_with("\r\n") { 2 } else { 1 };
        found.push((&rest[..at], &rest[at..at + end]));
        rest = &rest[at + end..];
    }
    found.push((rest, ""));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_ends_stay() {
        for (old, new, wanted) in [
            ("a\nb\n", "a\nc\n", "a\nc\n"),
            ("a\r\nb\r\n", "a\nc\nd\n", "a\r\nc\r\nd\r\n"),
            ("a\rb", "a\nb\nc", "a\rb\rc"),
            ("a\r\nb\nc\r\nd\r\n", "a\nb\nx\nd\n", "a\r\nb\nx\r\nd\r\n"),
            ("a\r\nb\nc\r\nd", "a\nb\nc\nd", "a\r\nb\nc\r\nd"),
            ("\u{feff}a\r\nb", "a\nb!", "\u{feff}a\r\nb!"),
            ("\u{feff}a\nb", "\u{feff}a\nc", "\u{feff}a\nc"),
            ("a\r\nb", "x\r\ny\nz", "x\r\ny\nz"),
            ("a\r\nb", "", ""),
            ("a\r\na\na\r\n", "a\n", "a\r\n"),
            // Lines between two changes keep theirs.
            (
                "a\r\nb\nc\rd\r\ne\n",
                "A\nb\nc\nd\nE\n",
                "A\r\nb\nc\rd\r\nE\n",
            ),
            ("a\r\nb\nc\rd\r\ne\n", "A\n+\nb\nc\nE\n", "A\n+\nb\nc\rE\n"),
            (
                "a\nb\r\nc\n",
                "x\na\ny\nb\nz\nc\n!",
                "x\na\ny\nb\r\nz\nc\n!",
            ),
        ] {
            assert_eq!(with_line_ends(old, new), wanted, "{old:?} {new:?}");
        }
    }

    #[test]
    fn nothing_that_is_there_is_overwritten_and_nothing_stays_behind() {
        let folder = tempfile::tempdir().unwrap();
        let at = |name: &str| folder.path().join(name);
        place_new(&at("a"), b"one", None).unwrap();
        let taken = place_new(&at("a"), b"two", None).unwrap_err();
        assert_eq!(taken.kind(), ErrorKind::AlreadyExists);
        place_new(&at("b"), b"two", None).unwrap();
        let taken = move_new(&at("b"), &at("a")).unwrap_err();
        assert_eq!(taken.kind(), ErrorKind::AlreadyExists);
        assert_eq!(fs::read(at("a")).unwrap(), b"one");
        assert_eq!(fs::read(at("b")).unwrap(), b"two");
        // It changes at the last moment.
        let stopped: io::Result<()> = replace(&at("a"), b"new", || Err(io::Error::other("no")));
        assert!(stopped.is_err());
        assert_eq!(fs::read(at("a")).unwrap(), b"one");
        replace::<io::Error>(&at("a"), b"new", || Ok(())).unwrap();
        respell(&at("a"), &at("A")).unwrap();
        move_away(&at("b"), &at("c")).unwrap();
        let mut names: Vec<_> = fs::read_dir(folder.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        names.sort();
        assert_eq!(names, ["A", "c"]);
        assert_eq!(fs::read(at("A")).unwrap(), b"new");
    }

    #[cfg(unix)]
    #[test]
    fn rights_stay_and_the_files_of_the_app_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let mode = |path: &Path| path.metadata().unwrap().permissions().mode() & 0o777;
        let path = folder.path().join("a");
        fs::write(&path, "one").unwrap();
        for wanted in [0o640, 0o604, 0o755] {
            fs::set_permissions(&path, Permissions::from_mode(wanted)).unwrap();
            replace::<io::Error>(&path, b"two", || Ok(())).unwrap();
            assert_eq!(mode(&path), wanted);
        }
        fs::set_permissions(&path, Permissions::from_mode(0o444)).unwrap();
        assert!(replace::<io::Error>(&path, b"three", || Ok(())).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"two");
        let own = folder.path().join("own/deep");
        private_folder(&own).unwrap();
        write_private(&own.join("x"), b"x").unwrap();
        assert_eq!((mode(&own), mode(&own.join("x"))), (0o700, 0o600));
    }
}
