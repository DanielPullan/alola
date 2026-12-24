//! `alola update`: puts the newest release in the place of this program. Alola only
//! looks for one when somebody types this. The app for writing updates itself with the same
//! parts, in `admin/src/updating.rs`.

use std::env::consts::{ARCH, OS};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use anyhow::{Context, Result, bail};

use crate::fetch::{
    Fetch, Private, RELEASES, Wanted, check_stopped, run_within, sha256, system_program,
};
use crate::owner;
use crate::real_path::{real_path, shown};
use crate::themes::keep_rights;

/// The most bytes that the list of hashes and the archive may have.
const SUMS_LIMIT: u64 = 64 * 1024;
const ARCHIVE_LIMIT: u64 = 100 * 1024 * 1024;

/// How long unpacking may take, and how long the new program to say its version.
const TAR_TIME: Duration = Duration::from_secs(120);
const TIME: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u32; 3]);

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let [major, minor, patch] = self.0;
        write!(f, "{major}.{minor}.{patch}")
    }
}

impl Version {
    /// Three numbers with dots between them, and nothing else.
    pub fn read(text: &str) -> Option<Version> {
        let number = |part: &str| {
            let is_number = part.bytes().all(|b| b.is_ascii_digit());
            let is_plain = part == "0" || !part.starts_with('0');
            part.parse().ok().filter(|_| is_number && is_plain)
        };
        let parts: Option<Vec<u32>> = text.split('.').map(number).collect();
        Some(Version(parts?.try_into().ok()?))
    }

    /// Where people can read what is new in it.
    pub fn notes(self) -> String {
        format!("{RELEASES}tag/v{self}")
    }
}

/// The version of the newest release.
pub fn newest(fetch: &dyn Fetch) -> Result<Version> {
    let place = fetch
        .leads_to(&format!("{RELEASES}latest"))
        .context("can't find out what the newest version is")?;
    let version = place.strip_prefix(&format!("{RELEASES}tag/v"));
    version
        .and_then(Version::read)
        .context("GitHub doesn't say what the newest version is")
}

/// Replaces `program`, which has the version `from`, with the newest one. Returns that,
/// or `None` if there is no newer one.
pub fn update(program: &Path, from: Version, fetch: &dyn Fetch) -> Result<Option<Version>> {
    // A link stays, and what it leads to changes.
    let program = &real_path(program).context("can't find out where this program is")?;
    if let Some(how) = managed(program) {
        bail!("{} isn't Alola's to change: {how}", shown(program));
    }
    let folder = program.parent().context("this program is in no folder")?;
    let to = newest(fetch)?;
    if to <= from {
        return Ok(None);
    }
    // Old systems have a group for `/usr/local` whose members are as good as root.
    others_cannot_change(&[folder, program])?;
    // Before the archive is fetched, as this fails where nothing can be written.
    let private = Private::inside(folder).map_err(|e| match e.kind() {
        io::ErrorKind::PermissionDenied => anyhow::anyhow!(not_allowed(program)),
        _ => anyhow::Error::new(e).context(format!("cannot write in {}", shown(folder))),
    })?;
    let new = get(to, private.path(), fetch).with_context(|| {
        format!(
            "can't get version {to}, and nothing has changed (hint: {} has it for you to download)",
            to.notes()
        )
    })?;
    keep_rights(&program.metadata()?, &File::open(&new)?)
        .context("can't give the new program its rights")?;
    check_version(&new, "alola", to, TIME)?;
    check_stopped(fetch)?;
    let swapped = match cfg!(windows) {
        true => {
            let aside = program.with_extension("old.exe");
            swap(&new, program, &aside, |from, to| fs::rename(from, to))
        }
        false => fs::rename(&new, program).map_err(Into::into),
    };
    swapped.with_context(|| format!("cannot replace {}", shown(program)))?;
    Ok(Some(to))
}

/// An error if this program runs as root and others could make it change something else.
pub fn others_cannot_change(paths: &[&Path]) -> Result<()> {
    owner::check(paths, owner::ALL)
}

fn not_allowed(program: &Path) -> String {
    let program = shown(program);
    match cfg!(windows) {
        true => format!(
            "you may not change {program} (hint: open the terminal as administrator, and type the \
             same again)"
        ),
        false => format!(
            "you may not change {program} (hint: sudo '{}' update)",
            program.replace('\'', r"'\''")
        ),
    }
}

/// How to update a program that something else has installed.
pub fn managed(program: &Path) -> Option<&'static str> {
    let path = format!("{}/", shown(program).to_lowercase());
    let is_in = |folders: &[&str]| folders.iter().any(|folder| path.contains(folder));
    let starts = |folders: &[&str]| folders.iter().any(|folder| path.starts_with(folder));
    let is_build = |folder: &Path| {
        // Cargo leaves this file in the folder for what it builds.
        folder.join("CACHEDIR.TAG").is_file() || folder.ends_with("target")
    };
    if is_in(&["/.cargo/bin/"]) {
        return Some(
            "Cargo has built it. In the folder with its sources, use `git pull` and then `cargo \
             install --locked --path .`",
        );
    }
    if program.ancestors().skip(1).any(is_build) {
        return Some("it was built from the sources, so build it again");
    }
    if is_in(&["/cellar/", "/homebrew/", "/linuxbrew/"]) {
        return Some("Homebrew has installed it. Use `brew upgrade alola`");
    }
    let is_packaged = starts(&[
        "/bin/",
        "/sbin/",
        "/usr/bin/",
        "/usr/sbin/",
        "/usr/lib/",
        "/usr/lib64/",
        "/opt/local/",
        "/nix/",
        "/gnu/",
        "/snap/",
    ]) || is_in(&["/scoop/", "/chocolatey/", "/windowsapps/", "/winget/"]);
    is_packaged.then_some("a package manager has installed it, so use that one")
}

/// How the archives name this system. `None` if there is none for it.
fn system(os: &str, arch: &str) -> Option<String> {
    let arch = match arch {
        "x86_64" => "x86_64",
        "aarch64" => "arm64",
        _ => return None,
    };
    // Macs only with Apple's chip.
    let made = matches!(os, "linux" | "windows") || (os, arch) == ("macos", "arm64");
    made.then(|| format!("{os}-{arch}"))
}

/// Gets the program into the private folder.
fn get(version: Version, private: &Path, fetch: &dyn Fetch) -> Result<PathBuf> {
    let ending = if OS == "windows" { "zip" } else { "tar.gz" };
    let file = format!("alola{}", std::env::consts::EXE_SUFFIX);
    let program = unpacked("alola", version, ending, &file, private, fetch)?;
    if !program.symlink_metadata()?.is_file() {
        bail!("the archive has no program in it");
    }
    Ok(program)
}

/// Gets the archive for this system of one of the programs, and unpacks `part` of it, a file
/// or a folder, into the private folder. It is no link.
pub fn unpacked(
    program: &str,
    version: Version,
    ending: &str,
    part: &str,
    private: &Path,
    fetch: &dyn Fetch,
) -> Result<PathBuf> {
    let system = system(OS, ARCH).context("there is no program for this system")?;
    let name = format!("{program}-{version}-{system}");
    let archive = format!("{name}.{ending}");
    let wanted = [("SHA256SUMS", SUMS_LIMIT), (&archive, ARCHIVE_LIMIT)];
    let wanted = wanted.map(|(file, most)| Wanted {
        url: format!("{RELEASES}download/v{version}/{file}"),
        most,
    });
    fetch.get(&wanted, private)?;
    let sums = fs::read_to_string(private.join("0")).context("can't read SHA256SUMS")?;
    let hash = sha256(&mut File::open(private.join("1"))?)?;
    if hash_of(&archive, &sums) != Some(&*hash) {
        bail!("{archive} isn't the file that SHA256SUMS names");
    }

    // Only this one part, in a folder with nothing else.
    let part = format!("{name}/{part}");
    let folder = private.join("unpacked");
    fs::create_dir(&folder)?;
    let mut tar = Command::new(system_program("tar")?);
    // The files belong to this user, whoever the archive names.
    tar.args(["-x", "-o"]);
    if ending == "tar.gz" {
        tar.arg("-z");
    }
    tar.args(["-f", "../1", &part]).current_dir(&folder);
    let output = run_within(&mut tar, "", TAR_TIME).context("cannot run tar")?;
    if !output.status.success() {
        bail!("tar can't unpack {archive}");
    }
    let place = folder.join(&part);
    if real_path(&place).ok() != Some(real_path(&folder)?.join(&part)) {
        bail!("{archive} has no program in it");
    }
    Ok(place)
}

/// The hash that a list such as that of `sha256sum` has for a file.
fn hash_of<'a>(file: &str, sums: &'a str) -> Option<&'a str> {
    let mut hashes = sums.lines().filter_map(|line| {
        let (hash, name) = line.split_once(' ')?;
        // A `*` stands for a file that isn't text.
        let name = name.strip_prefix([' ', '*'])?;
        (name == file).then_some(hash)
    });
    hashes.next().filter(|_| hashes.next().is_none())
}

/// Starts the new program, called `name`, before it takes the place of the old one.
pub fn check_version(program: &Path, name: &str, version: Version, time: Duration) -> Result<()> {
    let output = run_within(Command::new(program).arg("--version"), "", time);
    let output = output.context("the new program doesn't start, so the old one stays")?;
    let said = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() || said.trim_end() != format!("{name} {version}") {
        bail!("the new program doesn't work here, so the old one stays");
    }
    Ok(())
}

/// Puts `new` in the place of `program`, which goes `aside` and comes back if the new one
/// can't take its place. Windows can't replace a program that runs, and can rename it.
pub fn swap(
    new: &Path,
    program: &Path,
    aside: &Path,
    rename: impl Fn(&Path, &Path) -> io::Result<()>,
) -> Result<()> {
    // That of the last update.
    match fs::remove_file(aside) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => {
            let text = "it may still run: stop each `alola serve` first";
            return Err(e).with_context(|| format!("cannot remove {}, as {text}", shown(aside)));
        }
        _ => {}
    }
    rename(program, aside)?;
    if let Err(e) = rename(new, program) {
        rename(aside, program)
            .with_context(|| format!("the old program is now {}: rename it back", shown(aside)))?;
        return Err(e.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_three_numbers() {
        let read = |text| Version::read(text).unwrap();
        assert!(read("0.2.10") > read("0.2.9"));
        assert!(read("1.0.0") > read("0.99.99"));
        assert_eq!(read("0.2.10").to_string(), "0.2.10");
        for text in [
            "",
            "1",
            "1.2",
            "1.2.3.4",
            "v1.2.3",
            "1.2.3-rc1",
            "1.2.x",
            "1..3",
            "+1.2.3",
            "1.2.03",
            "1.2.3 ",
            "1.2.99999999999",
            "../1.2.3",
        ] {
            assert_eq!(Version::read(text), None, "{text}");
        }
        assert!(Version::read(env!("CARGO_PKG_VERSION")).is_some());
    }

    #[test]
    fn a_hash_belongs_to_one_file() {
        let sums = "aa  a.zip\nbb *b.zip\ncc  x/a.zip\ndd  c.zip\nee  c.zip\n";
        assert_eq!(hash_of("a.zip", sums), Some("aa"));
        assert_eq!(hash_of("b.zip", sums), Some("bb"));
        for name in ["zip", "c.zip", "", " a.zip"] {
            assert_eq!(hash_of(name, sums), None, "{name}");
        }
    }

    #[test]
    fn programs_of_others_are_left_alone() {
        for (path, part) in [
            ("/opt/homebrew/bin/alola", "brew"),
            ("/usr/local/Cellar/alola/0.2.2/bin/alola", "brew"),
            ("/home/me/.cargo/bin/alola", "Cargo"),
            ("/home/me/alola/target/release/alola", "built"),
            ("/usr/bin/alola", "package"),
            ("/nix/store/x/bin/alola", "package"),
        ] {
            let how = managed(Path::new(path)).unwrap_or("");
            assert!(how.contains(part), "{path}: {how}");
        }
        for path in [
            "/usr/local/bin/alola",
            "/home/me/alola-try/alola",
            "/opt/alola/alola",
            "/app/alola",
        ] {
            assert_eq!(managed(Path::new(path)), None, "{path}");
        }
    }

    #[test]
    fn systems_have_the_names_of_the_archives() {
        assert_eq!(system("macos", "aarch64").as_deref(), Some("macos-arm64"));
        assert_eq!(
            system("windows", "x86_64").as_deref(),
            Some("windows-x86_64")
        );
        assert_eq!(system("macos", "x86_64"), None);
        assert_eq!(system("freebsd", "x86_64"), None);
        assert_eq!(system("linux", "arm"), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_program_that_hangs_is_not_taken() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("alola");
        fs::write(&program, "#!/bin/sh\nexec sleep 50\n").unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let start = std::time::Instant::now();
        let version = Version::read("1.0.0").unwrap();
        assert!(check_version(&program, "alola", version, Duration::from_millis(100)).is_err());
        assert!(start.elapsed() < Duration::from_secs(20));
    }

    #[test]
    fn a_swap_that_fails_leaves_the_old_program() {
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().join(name);
        let read = |name: &str| fs::read_to_string(path(name)).ok();
        fs::write(path("alola.exe"), "old").unwrap();
        fs::write(path("new"), "new").unwrap();
        fs::write(path("alola.old.exe"), "older").unwrap();
        let fails = |from: &Path, to: &Path| match from.ends_with("new") {
            true => Err(io::Error::other("no")),
            false => fs::rename(from, to),
        };
        let (new, program) = (path("new"), path("alola.exe"));
        let aside = path("alola.old.exe");
        assert!(swap(&new, &program, &aside, fails).is_err());
        assert_eq!(read("alola.exe").as_deref(), Some("old"));
        assert_eq!(read("alola.old.exe"), None);

        let rename = |from: &Path, to: &Path| fs::rename(from, to);
        swap(&new, &program, &aside, rename).unwrap();
        assert_eq!(read("alola.exe").as_deref(), Some("new"));
        assert_eq!(read("alola.old.exe").as_deref(), Some("old"));
    }
}
