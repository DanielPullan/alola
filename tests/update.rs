//! `alola update`: the newest release in the place of a program.

mod support;

use std::env::consts::{ARCH, EXE_SUFFIX, OS};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use alola::fetch::{Fetch, Wanted, sha256};
use alola::update::{Version, newest, update};
use anyhow::{Result, bail};
use tempfile::TempDir;

const RELEASES: &str = "https://github.com/DanielPullan/alola/releases/";

/// The version of the program that these tests come with.
const NEW: &str = env!("CARGO_PKG_VERSION");

/// Stands for GitHub.
struct Release {
    leads_to: String,
    archive: Vec<u8>,
    sums: Option<String>,
}

fn name(version: &str) -> String {
    let arch = match ARCH {
        "aarch64" => "arm64",
        arch => arch,
    };
    format!("alola-{version}-{OS}-{arch}")
}

fn archive_name(version: &str) -> String {
    let ending = if cfg!(windows) { "zip" } else { "tar.gz" };
    format!("{}.{ending}", name(version))
}

/// A program that says it has this version. Windows runs no scripts, so there it is
/// Alola itself, which always says `NEW`.
fn program(file: &Path, version: &str) {
    if cfg!(windows) {
        fs::copy(env!("CARGO_BIN_EXE_alola"), file).unwrap();
        return;
    }
    fs::write(file, format!("#!/bin/sh\necho 'alola {version}'\n")).unwrap();
    #[cfg(unix)]
    set_mode(file, 0o755);
}

#[cfg(unix)]
fn set_mode(file: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(file, fs::Permissions::from_mode(mode)).unwrap();
}

/// What GitHub says if it has no archive that anybody should get to.
fn only_leads_to(place: &str) -> Release {
    Release {
        leads_to: place.into(),
        archive: Vec::new(),
        sums: None,
    }
}

/// A release whose program says it is `says`. `make` can change the packed folder.
fn release(version: &str, says: &str, make: impl Fn(&Path)) -> Release {
    let dir = TempDir::new().unwrap();
    let name = name(version);
    let folder = dir.path().join(&name);
    fs::create_dir(&folder).unwrap();
    program(&folder.join(format!("alola{EXE_SUFFIX}")), says);
    make(&folder);
    let archive = dir.path().join(archive_name(version));
    let mut tar = match std::env::var_os("SystemRoot").filter(|_| cfg!(windows)) {
        Some(system) => Command::new(Path::new(&system).join("System32").join("tar.exe")),
        None => Command::new("tar"),
    };
    // The ending says how to pack it.
    tar.args(["-a", "-c", "-f"]).arg(&archive);
    tar.arg("-C").arg(dir.path()).arg(&name);
    assert!(tar.status().unwrap().success());
    Release {
        archive: fs::read(archive).unwrap(),
        ..only_leads_to(&format!("{RELEASES}tag/v{version}"))
    }
}

fn plain(version: &str) -> Release {
    release(version, version, |_| {})
}

impl Fetch for Release {
    fn get(&self, wanted: &[Wanted], folder: &Path) -> Result<()> {
        let (_, version) = self.leads_to.rsplit_once('v').unwrap();
        let archive = archive_name(version);
        let top = format!("{RELEASES}download/v{version}/");
        let urls: Vec<&str> = wanted.iter().map(|file| &*file.url).collect();
        assert_eq!(
            urls,
            [format!("{top}SHA256SUMS"), format!("{top}{archive}")]
        );
        let hash = sha256(&mut &*self.archive).unwrap();
        let sums = format!("{}  other.tar.gz\n{hash}  {archive}\n", "0".repeat(64));
        fs::write(folder.join("0"), self.sums.as_ref().unwrap_or(&sums))?;
        fs::write(folder.join("1"), &self.archive)?;
        Ok(())
    }

    fn leads_to(&self, url: &str) -> Result<String> {
        assert_eq!(url, format!("{RELEASES}latest"));
        Ok(self.leads_to.clone())
    }
}

struct Broken;

impl Fetch for Broken {
    fn get(&self, _: &[Wanted], _: &Path) -> Result<()> {
        bail!("curl: (18) transfer closed")
    }

    fn leads_to(&self, _: &str) -> Result<String> {
        Ok(format!("{RELEASES}tag/v0.3.0"))
    }
}

/// A folder with an old program, which nothing runs.
fn old() -> (TempDir, PathBuf) {
    let dir = TempDir::new().unwrap();
    let program = dir.path().join(format!("alola{EXE_SUFFIX}"));
    fs::write(&program, "old").unwrap();
    #[cfg(unix)]
    set_mode(&program, 0o755);
    (dir, program)
}

fn says(program: &Path) -> String {
    let said = Command::new(program).arg("--version").output().unwrap();
    String::from_utf8(said.stdout)
        .unwrap()
        .trim_end()
        .to_owned()
}

fn count(dir: &Path) -> usize {
    fs::read_dir(dir).unwrap().count()
}

fn version(text: &str) -> Version {
    Version::read(text).unwrap()
}

/// Tries it, and sees that the program and its folder are as before.
fn refused(fetch: &dyn Fetch) -> String {
    let (dir, program) = old();
    let error = update(&program, version("0.0.1"), fetch).unwrap_err();
    assert_eq!(fs::read(&program).unwrap(), b"old");
    assert_eq!(count(dir.path()), 1);
    format!("{error:#}")
}

struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Linux doesn't start a file as long as a process that another test starts has it open.
fn start(command: &mut Command) -> Running {
    for _ in 0..100 {
        match command.spawn() {
            Ok(child) => return Running(child),
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
    panic!("{command:?} should start");
}

/// Windows lets nobody replace or delete a program that runs.
#[test]
fn a_program_that_runs_is_replaced() {
    let (dir, program) = old();
    fs::copy(env!("CARGO_BIN_EXE_alola"), &program).unwrap();
    let site = support::folder(&[]);
    let mut serve = Command::new(&program);
    serve.args(["serve", "--listen", "127.0.0.1:0", "--root"]);
    serve
        .arg(site.path())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut running = start(&mut serve);

    let release = plain(NEW);
    let new = update(&program, version("0.0.1"), &release).unwrap();
    assert_eq!(new, Some(version(NEW)));
    assert_eq!(says(&program), format!("alola {NEW}"));
    assert!(
        running.0.try_wait().unwrap().is_none(),
        "it should still run"
    );
    let aside = dir.path().join("alola.old.exe");
    assert_eq!(aside.exists(), cfg!(windows));
    assert_eq!(count(dir.path()), if cfg!(windows) { 2 } else { 1 });
    if cfg!(windows) {
        // Once more is only possible when the old one has ended.
        let error = update(&program, version("0.0.1"), &release).unwrap_err();
        let error = format!("{error:#}");
        assert!(error.contains("may still run"), "{error}");
        assert_eq!(says(&program), format!("alola {NEW}"));
        assert_eq!(count(dir.path()), 2);
    }
    drop(running);
    // Windows can take a moment to let go of it.
    let mut again = update(&program, version("0.0.1"), &release);
    for _ in 0..50 {
        if again.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
        again = update(&program, version("0.0.1"), &release);
    }
    assert_eq!(again.unwrap(), Some(version(NEW)));
    assert_eq!(says(&program), format!("alola {NEW}"));
}

#[cfg(unix)]
#[test]
fn rights_stay() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, program) = old();
    set_mode(&program, 0o750);
    update(&program, version("0.0.1"), &plain(NEW)).unwrap();
    assert_eq!(says(&program), format!("alola {NEW}"));
    let mode = program.metadata().unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o750);
    assert_eq!(count(dir.path()), 1);
}

#[cfg(unix)]
#[test]
fn what_a_link_leads_to_changes() {
    let (_dir, program) = old();
    let links = TempDir::new().unwrap();
    let link = links.path().join("alola");
    std::os::unix::fs::symlink(&program, &link).unwrap();
    update(&link, version("0.0.1"), &plain(NEW)).unwrap();
    assert!(link.symlink_metadata().unwrap().is_symlink());
    assert_eq!(says(&program), format!("alola {NEW}"));
}

#[test]
fn it_never_goes_back() {
    let newest = only_leads_to(&format!("{RELEASES}tag/v0.2.10"));
    for current in ["0.2.10", "0.2.11", "1.0.0"] {
        let (_dir, program) = old();
        let made = update(&program, version(current), &newest).unwrap();
        assert_eq!(made, None, "{current}");
        assert_eq!(fs::read(&program).unwrap(), b"old");
    }
}

#[test]
fn odd_versions_are_not_taken() {
    for place in [
        "",
        "https://github.com/DanielPullan/alola/releases",
        "https://github.com/DanielPullan/alola/releases/tag/v9.9.9-beta",
        "https://github.com/DanielPullan/alola/releases/tag/9.9.9",
        "https://github.com/DanielPullan/alola/releases/tag/v9.9.9/../x",
        "https://example.org/DanielPullan/alola/releases/tag/v9.9.9",
    ] {
        let release = only_leads_to(place);
        assert!(newest(&release).is_err(), "{place}");
        refused(&release);
    }
}

#[test]
fn a_bad_download_changes_nothing() {
    let error = refused(&Broken);
    for part in ["transfer closed", "nothing has changed"] {
        assert!(error.contains(part), "{error}");
    }

    let mut release = plain(NEW);
    release.sums = Some(format!("{}  {}\n", "0".repeat(64), archive_name(NEW)));
    assert!(refused(&release).contains("SHA256SUMS"));
    release.sums = Some(String::new());
    assert!(refused(&release).contains("SHA256SUMS"));

    // Cut off, and the list agrees.
    release.sums = None;
    release.archive.truncate(60);
    assert!(refused(&release).contains("unpack"));
}

#[test]
fn an_odd_program_is_not_taken() {
    let other = release("99.0.0", "99.0.1", |_| {});
    assert!(refused(&other).contains("doesn't work here"));
    let file = |folder: &Path| folder.join(format!("alola{EXE_SUFFIX}"));
    let folder = release("99.0.0", "99.0.0", |folder| {
        fs::remove_file(file(folder)).unwrap();
        fs::create_dir(file(folder)).unwrap();
    });
    assert!(refused(&folder).contains("no program in it"));
    let none = release("99.0.0", "99.0.0", |folder| {
        fs::remove_file(file(folder)).unwrap();
    });
    assert!(refused(&none).contains("unpack"));
    #[cfg(unix)]
    {
        let link = release("99.0.0", "99.0.0", |folder| {
            fs::rename(folder.join("alola"), folder.join("other")).unwrap();
            std::os::unix::fs::symlink("other", folder.join("alola")).unwrap();
        });
        assert!(refused(&link).contains("no program in it"));
    }
}

#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_written_is_said_first() {
    let (dir, program) = old();
    set_mode(dir.path(), 0o555);
    // root may write anywhere.
    if fs::write(dir.path().join("try"), "").is_err() {
        // With `Broken`, a download would say something else.
        let error = update(&program, version("0.0.1"), &Broken).unwrap_err();
        let error = format!("{error:#}");
        for part in ["hint: sudo '/", "/alola' update"] {
            assert!(error.contains(part), "{error}");
        }
    }
    set_mode(dir.path(), 0o755);
}
