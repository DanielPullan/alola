//! `alola update`: the newest release in the place of a program.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;

use alola::fetch::{Fetch, Wanted, sha256};
use alola::update::{Version, newest, update};
use anyhow::{Result, bail};
use tempfile::TempDir;

const RELEASES: &str = "https://github.com/DanielPullan/alola/releases/";

/// Stands for GitHub, with a program that says which version it is.
struct Release {
    leads_to: String,
    archive: Vec<u8>,
    sums: Option<String>,
}

fn name(version: &str) -> String {
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        arch => arch,
    };
    format!("alola-{version}-{}-{arch}", std::env::consts::OS)
}

/// `says` is what `--version` prints. What `make` puts into the folder is packed too.
fn release(version: &str, says: &str, make: impl Fn(&Path)) -> Release {
    let dir = TempDir::new().unwrap();
    let name = name(version);
    let folder = dir.path().join(&name);
    fs::create_dir(&folder).unwrap();
    script(&folder.join("alola"), says);
    make(&folder);
    let archive = dir.path().join("a.tar.gz");
    let mut tar = Command::new("tar");
    tar.arg("-czf")
        .arg(&archive)
        .arg("-C")
        .arg(dir.path())
        .arg(&name);
    assert!(tar.status().unwrap().success());
    Release {
        leads_to: format!("{RELEASES}tag/v{version}"),
        archive: fs::read(archive).unwrap(),
        sums: None,
    }
}

fn plain(version: &str) -> Release {
    release(version, &format!("alola {version}"), |_| {})
}

fn script(file: &Path, says: &str) {
    fs::write(file, format!("#!/bin/sh\necho '{says}'\n")).unwrap();
    fs::set_permissions(file, fs::Permissions::from_mode(0o755)).unwrap();
}

impl Fetch for Release {
    fn get(&self, wanted: &[Wanted], folder: &Path) -> Result<()> {
        let (_, version) = self.leads_to.rsplit_once('v').unwrap();
        let archive = format!("{}.tar.gz", name(version));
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

/// A folder with an old program.
fn old() -> (TempDir, PathBuf) {
    let dir = TempDir::new().unwrap();
    let program = dir.path().join("alola");
    script(&program, "alola 0.2.9");
    fs::set_permissions(&program, fs::Permissions::from_mode(0o750)).unwrap();
    (dir, program)
}

fn version(text: &str) -> Version {
    Version::read(text).unwrap()
}

/// Tries it, and sees that the program and its folder are as before.
fn refused(fetch: &dyn Fetch) -> String {
    let (dir, program) = old();
    let before = fs::read(&program).unwrap();
    let error = update(&program, version("0.2.9"), fetch).unwrap_err();
    assert_eq!(fs::read(&program).unwrap(), before);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    format!("{error:#}")
}

#[test]
fn the_newest_takes_its_place() {
    let (dir, program) = old();
    let new = update(&program, version("0.2.9"), &plain("0.2.10")).unwrap();
    assert_eq!(new, Some(version("0.2.10")));
    let said = Command::new(&program).arg("--version").output().unwrap();
    assert_eq!(said.stdout, b"alola 0.2.10\n");
    let mode = program.metadata().unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o750);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn what_a_link_leads_to_changes() {
    let (dir, program) = old();
    let links = TempDir::new().unwrap();
    let link = links.path().join("alola");
    symlink(&program, &link).unwrap();
    update(&link, version("0.2.9"), &plain("0.3.0")).unwrap();
    assert!(link.symlink_metadata().unwrap().is_symlink());
    assert!(fs::read_to_string(&program).unwrap().contains("0.3.0"));
    drop(dir);
}

#[test]
fn it_never_goes_back() {
    for current in ["0.2.10", "0.2.11", "1.0.0"] {
        let (_dir, program) = old();
        let before = fs::read(&program).unwrap();
        let made = update(&program, version(current), &plain("0.2.10")).unwrap();
        assert_eq!(made, None, "{current}");
        assert_eq!(fs::read(&program).unwrap(), before);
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
        let mut release = plain("0.3.0");
        release.leads_to = place.into();
        assert!(newest(&release).is_err(), "{place}");
        refused(&release);
    }
}

#[test]
fn a_bad_download_changes_nothing() {
    let error = refused(&Broken);
    assert!(
        error.contains("transfer closed") && error.contains("nothing has changed"),
        "{error}"
    );

    let mut release = plain("0.3.0");
    release.sums = Some(format!("{}  {}.tar.gz\n", "0".repeat(64), name("0.3.0")));
    assert!(refused(&release).contains("SHA256SUMS"));
    release.sums = Some(String::new());
    assert!(refused(&release).contains("SHA256SUMS"));

    // Cut off, and the list agrees.
    let mut release = plain("0.3.0");
    release.archive.truncate(60);
    assert!(refused(&release).contains("unpack"));
}

#[test]
fn an_odd_program_is_not_taken() {
    let other = release("0.3.0", "alola 0.3.1", |_| {});
    assert!(refused(&other).contains("doesn't work here"));
    let link = release("0.3.0", "alola 0.3.0", |folder| {
        fs::rename(folder.join("alola"), folder.join("other")).unwrap();
        symlink("other", folder.join("alola")).unwrap();
    });
    assert!(refused(&link).contains("no program in it"));
    let folder = release("0.3.0", "alola 0.3.0", |folder| {
        fs::remove_file(folder.join("alola")).unwrap();
        fs::create_dir(folder.join("alola")).unwrap();
    });
    assert!(refused(&folder).contains("no program in it"));
    let none = release("0.3.0", "alola 0.3.0", |folder| {
        fs::remove_file(folder.join("alola")).unwrap();
    });
    assert!(refused(&none).contains("unpack"));
}

#[test]
fn a_folder_that_cannot_be_written_is_said_first() {
    let (dir, program) = old();
    let set_mode = |mode| fs::set_permissions(dir.path(), fs::Permissions::from_mode(mode));
    set_mode(0o555).unwrap();
    // root may write anywhere.
    if fs::write(dir.path().join("try"), "").is_err() {
        // With `Broken`, a download would say something else.
        let error = update(&program, version("0.2.9"), &Broken).unwrap_err();
        let error = format!("{error:#}");
        assert!(
            error.contains("hint: sudo '/") && error.contains("/alola' update"),
            "{error}"
        );
    }
    set_mode(0o755).unwrap();
}
