//! The public half of the key that `ssh` signs in with, for the person to give to a web
//! host. The private half is never opened.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use alola::fetch::system_program;

use crate::publish::{Sftp, Way};

/// No line of a public key is longer.
const LONGEST: u64 = 20_000;

/// Ways that such a line begins.
const KINDS: [&str; 5] = ["ssh-", "ecdsa-", "sk-ssh-", "sk-ecdsa-", "webauthn-sk-"];

/// The line of the `.pub` file beside a key.
fn beside(key: &Path) -> Option<String> {
    let mut name = key.file_name()?.to_owned();
    name.push(".pub");
    let file = File::open(key.with_file_name(name)).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    file.take(LONGEST).read_to_string(&mut text).ok()?;
    let line = text.trim();
    let is_one = !line.contains(char::is_control) && line.split(' ').count() >= 2;
    (is_one && KINDS.iter().any(|kind| line.starts_with(kind))).then(|| line.to_owned())
}

fn at_home(path: &str) -> Option<PathBuf> {
    match path.strip_prefix("~/") {
        Some(rest) => Some(std::env::home_dir()?.join(rest)),
        None => Some(path.into()),
    }
}

/// Those that `ssh` tries for this server, in its order. It prints them and connects to
/// nobody.
fn tried(way: &Sftp) -> Option<Vec<PathBuf>> {
    let name = if cfg!(windows) { r"OpenSSH\ssh" } else { "ssh" };
    let mut ssh = Command::new(system_program(name).ok()?);
    ssh.arg("-G");
    if let Some(user) = &way.user {
        ssh.arg("-l").arg(user);
    }
    ssh.arg("--").arg(&way.host);
    ssh.stdin(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    // No window of its own.
    std::os::windows::process::CommandExt::creation_flags(&mut ssh, 0x0800_0000);
    let printed = ssh.output().ok()?.stdout;
    let printed = String::from_utf8_lossy(&printed);
    let keys = printed
        .lines()
        .filter_map(|line| line.strip_prefix("identityfile "));
    Some(keys.filter_map(at_home).collect())
}

pub fn public_key(way: &Way) -> Option<String> {
    let Way::Sftp(way) = way else { return None };
    let keys = match &way.key {
        Some(key) => vec![at_home(key)?],
        None => tried(way)?,
    };
    keys.iter().find_map(|key| beside(key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_public_key_is_ever_read() {
        let folder = tempfile::tempdir().unwrap();
        let key = folder.path().join("id");
        let public = folder.path().join("id.pub");
        std::fs::write(&key, "-----BEGIN OPENSSH PRIVATE KEY-----\nsecret").unwrap();
        assert_eq!(beside(&key), None);
        for wrong in [
            "-----BEGIN OPENSSH PRIVATE KEY-----\nsecret",
            "ssh-ed25519 AAAA\n-----BEGIN OPENSSH PRIVATE KEY-----",
            "ssh-ed25519",
            "",
        ] {
            std::fs::write(&public, wrong).unwrap();
            assert_eq!(beside(&key), None, "{wrong}");
        }
        std::fs::write(&public, "ssh-ed25519 AAAA me\n").unwrap();
        assert_eq!(beside(&key).unwrap(), "ssh-ed25519 AAAA me");
        // A person may name the public one, and it still isn't taken for the private one.
        assert_eq!(beside(&public), None);
    }
}
