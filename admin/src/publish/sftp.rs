//! A folder on a server, by the `sftp` of the system.
//!
//! No shell reads anything of this. `sftp` gets a file with commands and a file with
//! settings, both in a folder made for one run, where it also works. So the names of
//! local files, which could be anything, never stand in a command: the files have
//! numbers there. Names on the server are in quotes, and always start with `./` or `/`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use super::plan::{Going, Kind, Made, Place, Seen, There};
use super::run::{Ran, Stop, run};
use super::{
    CHANGED_SERVER, NEW_SERVER, NOT_EMPTY, Sftp, Tested, Tools, Trouble, make_private, program,
    setting, sum_of, write_whole,
};

const COMMANDS: &str = "commands";
const CONFIG: &str = "config";
/// The servers that the person accepted in the app.
const KNOWN: &str = "known_hosts";

/// What goes over one connection. It bounds what a run needs of the disk here.
const FILES: usize = 200;
const BYTES: u64 = 200 * 1024 * 1024;

/// In bytes a second. A file that takes longer than this counts as stuck. A connection that is
/// dead ends sooner, as `ssh` asks the server every 15 seconds.
const SLOWEST: u64 = 4 * 1024;

pub(super) struct Server<'a> {
    pub(super) way: &'a Sftp,
    pub(super) own: &'a Path,
    pub(super) tools: &'a Tools,
}

/// Makes sure that no setting can be anything else than what it is for.
pub(super) fn check(way: &Sftp) -> Result<(), Trouble> {
    let is_name = |text: &str, others: &str| {
        text.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
            && text
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || others.contains(c))
    };
    let is_ip6 = way.host.parse::<std::net::Ipv6Addr>().is_ok();
    if way.host.contains('@') {
        return Err(setting(
            "Write the server without the @ and what is before it. That is the user.",
        ));
    }
    if way.host.contains("://") || way.host.contains('/') {
        return Err(setting(
            "The server is only a name, such as example.com, without :// or /.",
        ));
    }
    if way.host.len() > 253 || !is_ip6 && !is_name(&way.host, ".-_") {
        let hint = if way.host.is_ascii() {
            ""
        } else {
            " Names with other letters have a form that starts with xn--."
        };
        return Err(setting(format!(
            "\"{}\" isn't the name of a server.{hint}",
            way.host.escape_debug()
        )));
    }
    if way.port == Some(0) {
        return Err(setting(
            "The port is a number from 1 to 65535. Most servers have 22.",
        ));
    }
    if let Some(user) = &way.user
        && (user.len() > 100 || !is_name(user, "._-@+"))
    {
        return Err(setting(format!(
            "\"{}\" isn't the name of a user.",
            user.escape_debug()
        )));
    }
    let folder = &way.folder;
    if folder.is_empty()
        || folder.len() > 200
        || folder.contains('\\')
        || folder.contains(char::is_control)
        || folder.split('/').any(|name| name == "..")
        || folder.starts_with('~') && folder != "~" && !folder.starts_with("~/")
    {
        return Err(setting(format!(
            "\"{}\" can't be the folder on the server. It looks like /var/www/site, or www/site if \
             it is where you arrive. For the place where you arrive itself, write a dot.",
            folder.escape_debug()
        )));
    }
    if let Some(key) = &way.key {
        let is_whole = key.starts_with("~/") || Path::new(key).is_absolute();
        if !is_whole || key.contains('"') || key.contains("${") || key.contains(char::is_control) {
            return Err(setting(
                "The key has to be the whole path of its file, without quotes.",
            ));
        }
    }
    Ok(())
}

/// The folder as the commands have it. It never starts with a `-`.
pub(super) fn base(folder: &str) -> String {
    let folder = folder.strip_prefix('~').map_or(folder, |rest| match rest {
        "" => ".",
        rest => rest.trim_start_matches('/'),
    });
    let is_top = folder.starts_with('/');
    let names = folder.split('/').filter(|name| !["", "."].contains(name));
    let names: Vec<&str> = names.collect();
    let start = if is_top { "" } else { "." };
    names
        .iter()
        .fold(start.to_owned(), |base, name| base + "/" + name)
}

/// A word of a command. In quotes, `sftp` takes `*`, `?` and `[` as they are. A `\` never
/// gets here.
pub(super) fn quoted(path: &str) -> String {
    format!("\"{}\"", path.replace('"', "\\\""))
}

/// A folder for one run, which is gone after it.
struct Stage(PathBuf);

impl Stage {
    fn new(own: &Path) -> Result<Stage, Trouble> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let trouble = |e| Trouble::of_file("use the app's folder", &e);
        // What a crash left. A run of today may still be going on.
        for entry in fs::read_dir(own).map_err(trouble)?.flatten() {
            let day = Duration::from_secs(24 * 60 * 60);
            let is_old = || {
                let time = entry.metadata().ok()?.modified().ok()?;
                Some(SystemTime::now().duration_since(time).ok()? > day)
            };
            if entry.file_name().to_string_lossy().starts_with("run-") && is_old() == Some(true) {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let time = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
        let time = time.map_or(0, |time| time.as_nanos());
        let stage = own.join(format!("run-{}-{number}-{time}", std::process::id()));
        make_private(&stage).map_err(trouble)?;
        Ok(Stage(stage))
    }

    fn write(&self, name: &str, text: &str) -> Result<(), Trouble> {
        fs::write(self.0.join(name), text).map_err(|e| Trouble::of_file("use the app's folder", &e))
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A run of `sftp` that stopped.
struct Broken {
    /// How many commands were done before.
    done: usize,
    trouble: Trouble,
}

impl From<Broken> for Trouble {
    fn from(broken: Broken) -> Trouble {
        broken.trouble
    }
}

impl From<Trouble> for Broken {
    fn from(trouble: Trouble) -> Broken {
        Broken { done: 0, trouble }
    }
}

impl Server<'_> {
    fn path(&self, path: &str) -> String {
        quoted(&format!("{}/{path}", base(&self.way.folder)))
    }

    fn address(&self) -> String {
        match self.way.host.contains(':') {
            true => format!("[{}]", self.way.host),
            false => self.way.host.clone(),
        }
    }

    /// The settings for `ssh`. The first of each counts, so ours come before the person's,
    /// but only for this server, and not for one on the way there.
    fn config(&self, is_first_look: bool) -> String {
        let way = self.way;
        let mut text = format!("Host {}\n", way.host);
        let mut add = |line: &str| {
            text.push_str(line);
            text.push('\n');
        };
        if is_first_look {
            // Writes down the key of the server, and then doesn't sign in.
            add("StrictHostKeyChecking accept-new");
            add("PreferredAuthentications none");
            add(&format!("UserKnownHostsFile {KNOWN}"));
            add("GlobalKnownHostsFile none");
        } else {
            add("StrictHostKeyChecking yes");
            let others = match self.tools.ssh_config {
                Some(_) => "",
                None => " ~/.ssh/known_hosts ~/.ssh/known_hosts2",
            };
            add(&format!("UserKnownHostsFile {KNOWN}{others}"));
        }
        for line in [
            "UpdateHostKeys no",
            "CheckHostIP no",
            "HashKnownHosts no",
            "ControlMaster no",
            "ControlPath none",
            "RemoteCommand none",
            "RequestTTY no",
            "PermitLocalCommand no",
            "LogLevel ERROR",
        ] {
            add(line);
        }
        if let Some(user) = &way.user {
            add(&format!("User {user}"));
        }
        if let Some(port) = way.port {
            add(&format!("Port {port}"));
        }
        if let Some(key) = &way.key {
            let key = match cfg!(windows) {
                true => key.replace('\\', "/"),
                false => key.replace('\\', "\\\\"),
            };
            add(&format!("IdentityFile \"{}\"", key.replace('%', "%%")));
            add("IdentitiesOnly yes");
        }
        add("Host *");
        for line in [
            "BatchMode yes",
            "ConnectTimeout 15",
            "ServerAliveInterval 15",
            "ServerAliveCountMax 3",
        ] {
            add(line);
        }
        match &self.tools.ssh_config {
            Some(config) => add(&format!("Include \"{}\"", config.display())),
            None => {
                // Without a path, it is the one in `~/.ssh`, on Windows too.
                add("Include config");
                if cfg!(unix) {
                    add("Include /etc/ssh/ssh_config");
                }
            }
        }
        text
    }

    fn stage(&self, is_first_look: bool) -> Result<Stage, Trouble> {
        let stage = Stage::new(self.own)?;
        stage.write(CONFIG, &self.config(is_first_look))?;
        if !is_first_look {
            match fs::copy(self.own.join(KNOWN), stage.0.join(KNOWN)) {
                Err(e) if e.kind() != ErrorKind::NotFound => {
                    return Err(Trouble::of_file("read the accepted servers", &e));
                }
                _ => {}
            }
        }
        Ok(stage)
    }

    /// Runs the commands one after another, and gives what each of them printed. It stops
    /// at the first that fails, but for those that start with a `-`. `each` hears how many
    /// are done. `sizes` says how much each of them moves, if it does.
    fn run(
        &self,
        stage: &Stage,
        commands: &[String],
        sizes: &[u64],
        each: &mut dyn FnMut(usize),
    ) -> Result<(Vec<Vec<String>>, String), Broken> {
        stage.write(COMMANDS, &(commands.join("\n") + "\n"))?;
        let mut sftp = program("sftp", self.tools);
        sftp.current_dir(&stage.0)
            .args(["-F", CONFIG, "-b", COMMANDS])
            .args(["--", &self.address()]);
        let mut printed: Vec<Vec<String>> = Vec::new();
        let mut rest = Vec::new();
        let result = run(&mut sftp, "sftp", None, &self.tools.stop, &mut |part| {
            rest.extend(part);
            while let Some(end) = rest.iter().position(|byte| *byte == b'\n') {
                let line: Vec<u8> = rest.drain(..=end).collect();
                let text = String::from_utf8_lossy(&line);
                let text = text.trim_end_matches(['\r', '\n']);
                // It prints each command before it starts with it.
                if text.starts_with("sftp> ") {
                    if !printed.is_empty() {
                        each(printed.len());
                    }
                    printed.push(Vec::new());
                } else if let Some(last) = printed.last_mut() {
                    last.push(text.to_owned());
                }
            }
            // It says nothing while a file is on its way.
            let at = printed.len().saturating_sub(1);
            let size = sizes.get(at).copied().unwrap_or(0);
            self.tools.silence + Duration::from_secs(size / SLOWEST)
        });
        let trouble = match result {
            Ok(ran) if ran.is_good && printed.len() == commands.len() => {
                each(commands.len());
                return Ok((printed, ran.errors));
            }
            Ok(ran) => self.trouble(stage, &ran.errors, printed.is_empty()),
            Err(trouble) => trouble,
        };
        Err(Broken {
            done: printed.len().saturating_sub(1),
            trouble,
        })
    }

    /// Runs commands of which none has to do with a file that is being changed.
    fn ask(&self, commands: &[String]) -> Result<(Vec<Vec<String>>, String), Trouble> {
        Ok(self.run(&self.stage(false)?, commands, &[], &mut |_| {})?)
    }

    /// What the messages of `sftp` and `ssh` mean.
    fn trouble(&self, stage: &Stage, errors: &str, is_connecting: bool) -> Trouble {
        let mut trouble = explained(errors, &self.way.host, is_connecting);
        match trouble.code {
            NEW_SERVER | CHANGED_SERVER => match self.first_look() {
                Ok((fingerprint, lines)) => {
                    // A key of another kind is no new server either.
                    let known = fs::read_to_string(self.own.join(KNOWN)).unwrap_or_default();
                    let is_same = |a: &str, b: &str| a.split(' ').next() == b.split(' ').next();
                    if known
                        .lines()
                        .any(|old| lines.lines().any(|new| is_same(old, new)))
                    {
                        trouble = changed_server(&self.way.host);
                    }
                    trouble.fingerprint = Some(fingerprint);
                }
                Err(other) => return other,
            },
            "sign_in" => {
                if let Some(better) = self.look_at_keys(stage) {
                    return better;
                }
            }
            _ => {}
        }
        trouble
    }

    /// The fingerprint of the server, and its lines for `known_hosts`.
    fn first_look(&self) -> Result<(String, String), Trouble> {
        let stage = self.stage(true)?;
        // It is refused, as it doesn't sign in. If there is no key then, that says why.
        let result = self.run_quietly(&stage);
        let known = stage.0.join(KNOWN);
        let lines = fs::read_to_string(&known).unwrap_or_default();
        if lines.trim().is_empty() {
            let errors = result?;
            return Err(explained(&errors, &self.way.host, true));
        }
        let mut keygen = program("ssh-keygen", self.tools);
        keygen
            .current_dir(&stage.0)
            .args(["-l", "-E", "sha256", "-f", KNOWN]);
        let printed = self.simply(&mut keygen, "ssh-keygen")?.out;
        let printed = String::from_utf8_lossy(&printed).into_owned();
        // Such as `256 SHA256:… example.com (ED25519)`.
        let mut words = printed.split_whitespace();
        match words.find(|word| word.starts_with("SHA256:")) {
            Some(word) => Ok((word.to_owned(), lines)),
            None => Err(Trouble::new(
                "connection",
                "The server's key can't be read.",
                "Connect to the server once with ssh in a terminal, then try again.",
            )),
        }
    }

    /// Only connects, and gives the messages.
    fn run_quietly(&self, stage: &Stage) -> Result<String, Trouble> {
        stage.write(COMMANDS, "pwd\n")?;
        let mut sftp = program("sftp", self.tools);
        sftp.current_dir(&stage.0)
            .args(["-F", CONFIG, "-b", COMMANDS, "--", &self.address()]);
        Ok(self.simply(&mut sftp, "sftp")?.errors)
    }

    fn simply(&self, command: &mut Command, name: &str) -> Result<Ran, Trouble> {
        run(command, name, None, &self.tools.stop, &mut |_| {
            self.tools.silence
        })
    }

    pub(super) fn accept(&self, fingerprint: &str) -> Result<(), Trouble> {
        let (found, lines) = self.first_look()?;
        if found != fingerprint {
            return Err(Trouble {
                fingerprint: Some(found),
                ..Trouble::new(
                    CHANGED_SERVER,
                    "The server has another fingerprint now than the one that you accepted.",
                    "Ask the people who run the server for the right one, and compare it.",
                )
            });
        }
        // Only this server's old keys go.
        let name = |line: &str| line.split(' ').next().unwrap_or("").to_owned();
        let new: Vec<String> = lines.lines().map(name).collect();
        let place = self.own.join(KNOWN);
        let old = match fs::read_to_string(&place) {
            Err(e) if e.kind() == ErrorKind::NotFound => String::new(),
            old => old.map_err(|e| Trouble::of_file("read the accepted servers", &e))?,
        };
        let mut all: Vec<&str> = old
            .lines()
            .filter(|line| !new.contains(&name(line)))
            .collect();
        all.extend(lines.lines());
        write_whole(&place, (all.join("\n") + "\n").as_bytes())
            .map_err(|e| Trouble::of_file("keep the accepted server", &e))
    }

    /// Why the server may have refused to sign in, as `ssh` says nothing of a key that it
    /// couldn't open.
    fn look_at_keys(&self, stage: &Stage) -> Option<Trouble> {
        let mut ssh = program("ssh", self.tools);
        ssh.current_dir(&stage.0)
            .args(["-F", CONFIG, "-G", "--", &self.way.host]);
        let printed = self.simply(&mut ssh, "ssh").ok()?.out;
        let printed = String::from_utf8_lossy(&printed).into_owned();
        let keys = printed
            .lines()
            .filter_map(|line| line.strip_prefix("identityfile "));
        let keys: Vec<PathBuf> = keys.map(at_home).filter(|key| key.is_file()).collect();
        if keys.is_empty() {
            return Some(Trouble::new(
                "no_key",
                "There is no key on this computer to sign in with.",
                "Make one in a terminal with ssh-keygen. Then give the server the file that ends in \
                 .pub: many web hosts have a page for it, under SSH keys.",
            ));
        }
        let is_locked = |key: &&PathBuf| {
            let mut keygen = program("ssh-keygen", self.tools);
            keygen.args(["-y", "-P", "", "-f"]).arg(key);
            let ran = self.simply(&mut keygen, "ssh-keygen");
            ran.is_ok_and(|ran| ran.errors.contains("incorrect passphrase"))
        };
        let locked = keys.iter().find(is_locked)?;
        let add = match cfg!(target_os = "macos") {
            true => "ssh-add --apple-use-keychain",
            false => "ssh-add",
        };
        Some(Trouble::new(
            "locked_key",
            format!(
                "The server didn't let you in. The key {} has a passphrase, and may not be open.",
                locked.display()
            ),
            format!(
                "Enter this in a terminal, with your passphrase after it asks, then try again: {add} \
                 \"{}\". The app never asks for it. If that is done already, the server doesn't know \
                 this key.",
                locked.display()
            ),
        ))
    }

    fn check_key(&self) -> Result<(), Trouble> {
        let Some(key) = &self.way.key else {
            return Ok(());
        };
        if key.ends_with(".pub") {
            return Err(setting(
                "This is the public half of the key, which is for the server. Here, choose the file \
                 without .pub.",
            ));
        }
        match at_home(key).is_file() {
            true => Ok(()),
            false => Err(setting(format!("The key {key} isn't there."))),
        }
    }

    pub(super) fn test(&self) -> Result<Tested, Trouble> {
        self.check_key()?;
        let seen = self.look(&BTreeSet::from([String::new()]))?;
        let stage = self.stage(false)?;
        stage.write("test", "")?;
        let name = format!(".alola-admin-test-{}", super::random());
        let (one, two) = (self.path(&name), self.path(&(name.clone() + "-2")));
        let commands = [
            format!("put \"test\" {one}"),
            format!("rename {one} {two}"),
            format!("rm {two}"),
        ];
        let result = self.run(&stage, &commands, &[], &mut |_| {});
        if let Err(broken) = result {
            if broken.done > 0 {
                let _ = self.ask(&[format!("-rm {one}"), format!("-rm {two}")]);
            }
            return Err(broken.trouble);
        }
        let mut notes = Vec::new();
        if !seen.is_empty() {
            notes.push(NOT_EMPTY.to_owned());
        }
        Ok(Tested {
            text: "The connection works, and the app can write into the folder.".into(),
            notes,
        })
    }

    /// Whether the server can put a file in place of another. Old servers can't.
    fn can_replace(&self) -> Result<bool, Trouble> {
        let stage = self.stage(false)?;
        stage.write("test", "")?;
        let name = format!(".alola-admin-test-{}", super::random());
        let (one, two) = (self.path(&name), self.path(&(name.clone() + "-2")));
        let commands = [
            format!("put \"test\" {one}"),
            format!("put \"test\" {two}"),
            format!("rename {one} {two}"),
        ];
        let result = self.run(&stage, &commands, &[], &mut |_| {});
        let _ = self.ask(&[format!("-rm {one}"), format!("-rm {two}")]);
        match result {
            Ok(_) => Ok(true),
            Err(broken) if broken.done == 2 => Ok(false),
            Err(broken) => Err(broken.trouble),
        }
    }
}

/// `~/` is the person's own folder.
fn at_home(path: &str) -> PathBuf {
    let home = std::env::home_dir().unwrap_or_default();
    path.strip_prefix("~/")
        .map_or(PathBuf::from(path), |rest| home.join(rest))
}

fn changed_server(host: &str) -> Trouble {
    Trouble::new(
        CHANGED_SERVER,
        format!("{host} isn't the server that you accepted: its key is another one."),
        "Somebody may be between you and the server, or it was set up anew. Ask the people who run it \
         before you do anything else.",
    )
}

/// The usual causes, one by one.
pub(super) fn explained(errors: &str, host: &str, is_connecting: bool) -> Trouble {
    let has = |part: &str| errors.to_lowercase().contains(part);
    let last = errors.lines().rev().find(|line| !line.trim().is_empty());
    let last = last
        .unwrap_or("it gave no reason")
        .trim()
        .trim_end_matches('.');
    let new = |code, text: String, hint: &str| Trouble::new(code, text, hint);
    let again = "Publish again. It goes on where it stopped.";
    if has("identification has changed") || has("revoked host key") {
        return changed_server(host);
    }
    if has("host key is known") || has("host key verification failed") {
        return new(
            NEW_SERVER,
            format!("The app doesn't know the server {host} yet."),
            "Compare the fingerprint with the one that your web host gives, and accept it if they \
             are the same.",
        );
    }
    if has("could not resolve hostname") {
        return new(
            "no_such_host",
            format!("There is no server with the name {host}, or you are offline."),
            "Check the name for a typing mistake, and your connection to the internet.",
        );
    }
    if has("connection refused") {
        return new(
            "refused",
            format!("{host} is there, but doesn't take connections for SFTP at this port."),
            "Check the port in the settings. Your web host may use another one than 22, or you may \
             have to turn on SSH or SFTP there.",
        );
    }
    if has("timed out") || has("no route to host") || has("network is unreachable") {
        return new(
            "no_answer",
            format!("{host} doesn't answer."),
            "Check your connection to the internet, the name and the port. A firewall may be in \
             between.",
        );
    }
    if has("unprotected private key file") || has("bad permissions") {
        return new(
            "open_key",
            "Other people on this computer can read your key, so it isn't used.".into(),
            match cfg!(windows) {
                true => {
                    "In the properties of the file, under Security, leave only yourself. Or move it \
                     into the folder .ssh of your user."
                }
                false => {
                    "Change the rights of the file, so that only you can read it: chmod 600 and its \
                     path."
                }
            },
        );
    }
    if has("invalid format") || has("error in libcrypto") {
        return new(
            "bad_key",
            "The file that you chose as the key isn't one that ssh can read.".into(),
            "Choose the private key, which has no ending. A key of PuTTY has to be exported as an \
             OpenSSH key first.",
        );
    }
    if has("permission denied (") || has("too many authentication failures") {
        return new(
            "sign_in",
            format!("{host} didn't let you in with your key."),
            "Check the user in the settings, and that the server has the public half of this key. \
             The app can't sign in with a password.",
        );
    }
    if has("no matching ") || has("unable to negotiate") {
        return new(
            "old_server",
            format!("{host} only knows old ways of encryption, which ssh here doesn't use."),
            "Ask your web host to update the server.",
        );
    }
    if has("subsystem request failed") || has("received message too long") {
        return new(
            "no_sftp",
            format!("{host} let you in, but it doesn't offer SFTP."),
            "Ask your web host to turn it on for you. If the server is yours, check that nothing in \
             its .bashrc prints text.",
        );
    }
    if has("no space left") || has("quota exceeded") || has("no space on") {
        return new(
            "disk_full",
            "The disk of the server is full, or your share of it.".into(),
            "Make some room there. Then publish again, and it goes on where it stopped.",
        );
    }
    if is_connecting
        || has("connection closed")
        || has("connection reset")
        || has("broken pipe")
        || has("connection to")
    {
        let hint = if is_connecting {
            "Try again. If it stays like this, connect with sftp in a terminal, which says more."
        } else {
            again
        };
        return new(
            "connection",
            format!("The connection to {host} broke: {last}."),
            hint,
        );
    }
    // What it was doing, and to which file. The lines before are of commands that may fail.
    let has = |part: &str| last.to_lowercase().contains(part);
    if has("permission denied") {
        return new(
            "no_right",
            format!("The server doesn't let you do this: {last}."),
            "Check that the folder in the settings is the right one, and that it belongs to this \
             user on the server.",
        );
    }
    if has("not found") || has("no such file") {
        return new(
            "no_folder",
            format!("This isn't on the server: {last}."),
            "Check the folder in the settings. The app doesn't make it.",
        );
    }
    if last.ends_with(": Failure") {
        return new(
            "server",
            format!("The server couldn't do this, and doesn't say why: {last}."),
            "Most often its disk is full, or your share of it. Make some room there, then publish \
             again. It goes on where it stopped.",
        );
    }
    new("server", format!("This went wrong: {last}."), again)
}

/// A line of `ls -l`, such as `-rw-r--r--    ? ann   users     4 Dec 24 11:35 ./a/b c`. The
/// names of the user and the group can have spaces.
pub(super) fn listed(line: &str) -> Option<(String, There)> {
    const MONTHS: &str = "Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec";
    let kind = match line.chars().next()? {
        '-' => Kind::File,
        'd' => Kind::Folder,
        _ => Kind::Other,
    };
    // Where each word starts and ends.
    let mut words: Vec<(usize, &str)> = Vec::new();
    let mut at = 0;
    for word in line.split(' ') {
        if !word.is_empty() {
            words.push((at, word));
        }
        at += word.len() + 1;
    }
    let is_time = |four: &&[(usize, &str)]| {
        let is_number = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
        let last = four[3].1;
        is_number(four[0].1)
            && MONTHS.split(' ').any(|month| month == four[1].1)
            && is_number(four[2].1)
            && (is_number(last) && last.len() >= 4
                || last
                    .split_once(':')
                    .is_some_and(|(h, m)| is_number(h) && is_number(m)))
    };
    let four = words.get(1..)?.windows(4).find(is_time)?;
    let name = line.get(four[3].0 + four[3].1.len() + 1..)?;
    let name = unescaped(name);
    let name = name.rsplit('/').next()?.to_owned();
    let there = There {
        kind,
        size: four[0].1.parse().ok()?,
        time: format!("{} {} {}", four[1].1, four[2].1, four[3].1),
    };
    Some((name, there))
}

/// `sftp` prints other letters than those of ASCII as `\303\251`, each byte by itself.
fn unescaped(name: &str) -> String {
    let bytes = name.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let digits = bytes
            .get(at + 1..at + 4)
            .and_then(|three| std::str::from_utf8(three).ok());
        let code = digits.and_then(|three| u8::from_str_radix(three, 8).ok());
        match (bytes[at], code) {
            (b'\\', Some(code)) => {
                out.push(code);
                at += 4;
            }
            (byte, _) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Files for one connection each.
fn parts<'a, T>(files: &'a [T], size: &dyn Fn(&T) -> u64) -> Vec<&'a [T]> {
    let mut parts = Vec::new();
    let (mut start, mut bytes) = (0, 0);
    for (at, path) in files.iter().enumerate() {
        let more = size(path);
        if at > start && (at - start >= FILES || bytes + more > BYTES) {
            parts.push(&files[start..at]);
            (start, bytes) = (at, 0);
        }
        bytes += more;
    }
    if start < files.len() {
        parts.push(&files[start..]);
    }
    parts
}

impl Place for Server<'_> {
    fn look(&self, folders: &BTreeSet<String>) -> Result<Seen, Trouble> {
        self.check_key()?;
        // The folder itself may be a link, which the dot follows.
        let command = |folder: &String| match &**folder {
            "" => format!("ls -lna {}", self.path(".")),
            folder => format!("-ls -lna {}", self.path(folder)),
        };
        let commands: Vec<String> = folders.iter().map(command).collect();
        let (printed, errors) = self.ask(&commands)?;
        let mut seen = Seen::new();
        let mut silent = Vec::new();
        for (folder, lines) in folders.iter().zip(printed) {
            let mut is_folder = false;
            for line in lines {
                let Some((name, there)) = listed(&line) else {
                    if line.trim().is_empty() {
                        continue;
                    }
                    return Err(Trouble::new(
                        "server",
                        format!("The app doesn't understand what the server lists: {line}"),
                        "Nothing was sent. Please report this, with the name of your web host.",
                    ));
                };
                match &*name {
                    "." => is_folder = true,
                    ".." => {}
                    _ => {
                        let path = match &**folder {
                            "" => name,
                            folder => format!("{folder}/{name}"),
                        };
                        seen.insert(path, there);
                    }
                }
            }
            if !is_folder {
                silent.push(folder);
            }
        }
        for folder in silent {
            if folder.is_empty() {
                continue;
            }
            // For a file, `ls` gave the file itself, as if it were in a folder of its name.
            let name = folder.rsplit('/').next().unwrap_or(folder);
            seen.remove(&format!("{folder}/{name}"));
            if seen
                .get(folder)
                .is_some_and(|there| there.kind == Kind::Folder)
            {
                let last = errors.lines().last().unwrap_or("");
                return Err(Trouble::new(
                    "no_right",
                    format!("The folder {folder} on the server can't be read. {last}"),
                    "Give this user the right to read it, on the server.",
                ));
            }
        }
        Ok(seen)
    }

    fn sums(&self, files: &[String], seen: &Seen) -> Result<BTreeMap<String, String>, Trouble> {
        let mut sums = BTreeMap::new();
        let size = |path: &String| seen.get(path).map_or(0, |there| there.size);
        for files in parts(files, &size) {
            let stage = self.stage(false)?;
            let commands = files.iter().enumerate();
            let commands = commands.map(|(at, path)| format!("get {} \"g{at}\"", self.path(path)));
            let sizes: Vec<u64> = files.iter().map(size).collect();
            self.run(&stage, &commands.collect::<Vec<_>>(), &sizes, &mut |_| {})?;
            for (at, path) in files.iter().enumerate() {
                let sum = sum_of(&stage.0.join(format!("g{at}")));
                let (sum, _) = sum.map_err(|e| Trouble::of_file(&format!("read {path}"), &e))?;
                sums.insert(path.clone(), sum);
            }
        }
        Ok(sums)
    }

    fn are_there(&self, paths: &[String]) -> Result<BTreeSet<String>, Trouble> {
        let list = |path: &String| format!("-ls -lna {}", self.path(path));
        let (printed, _) = self.ask(&paths.iter().map(list).collect::<Vec<_>>())?;
        let there = paths
            .iter()
            .zip(printed)
            .filter(|(_, lines)| !lines.is_empty());
        Ok(there.map(|(path, _)| path.clone()).collect())
    }

    fn make_folders(&self, folders: &[String]) -> Result<(), Trouble> {
        let make = |path: &String| format!("mkdir {}", self.path(path));
        self.ask(&folders.iter().map(make).collect::<Vec<_>>())?;
        Ok(())
    }

    fn send(
        &self,
        made: &Made,
        files: &[Going],
        done: &mut dyn FnMut(usize),
    ) -> Result<(), Trouble> {
        let mut before = 0;
        for files in parts(files, &|going| made.size(&going.path)) {
            let stage = self.stage(false)?;
            let (mut commands, mut sizes) = (Vec::new(), Vec::new());
            for (at, going) in files.iter().enumerate() {
                let path = &going.path;
                self.tools.stop.check()?;
                let name = format!("f{at}");
                let copy = File::create_new(stage.0.join(&name));
                let mut copy = copy.map_err(|e| Trouble::of_file(&format!("copy {path}"), &e))?;
                made.copy(path, &mut copy)?;
                // The file on the server gets the rights of this one.
                #[cfg(unix)]
                {
                    let rights = std::os::unix::fs::PermissionsExt::from_mode(0o644);
                    let result = copy.set_permissions(rights);
                    result.map_err(|e| Trouble::of_file(&format!("copy {path}"), &e))?;
                }
                let beside = self.path(&going.beside);
                sizes.push(made.size(path));
                commands.push(format!("put -f \"{name}\" {beside}"));
                if cfg!(windows) {
                    sizes.push(0);
                    commands.push(format!("-chmod 644 {beside}"));
                }
            }
            let each = commands.len() / files.len();
            self.run(&stage, &commands, &sizes, &mut |count| {
                if count % each == 0 {
                    done(before + count / each);
                }
            })?;
            before += files.len();
        }
        Ok(())
    }

    fn swap(&self, files: &[Going], done: &mut dyn FnMut(usize)) -> Result<(), Trouble> {
        let rename = |going: &Going| {
            format!(
                "rename {} {}",
                self.path(&going.beside),
                self.path(&going.path)
            )
        };
        let commands: Vec<String> = files.iter().map(rename).collect();
        let tools = Tools {
            stop: Stop::default(),
            ..self.tools.clone()
        };
        let this = Server {
            tools: &tools,
            ..*self
        };
        let stage = this.stage(false)?;
        let Err(broken) = this.run(&stage, &commands, &[], done) else {
            return Ok(());
        };
        if !["server", "no_right"].contains(&broken.trouble.code) || this.can_replace()? {
            return Err(broken.trouble);
        }
        // The old file goes first, and is missing for a moment. The new one is there in full.
        let rest = &files[broken.done..];
        let commands = rest.iter();
        let commands =
            commands.flat_map(|going| [format!("-rm {}", self.path(&going.path)), rename(going)]);
        this.run(&stage, &commands.collect::<Vec<_>>(), &[], &mut |count| {
            if count % 2 == 0 {
                done(broken.done + count / 2);
            }
        })?;
        Ok(())
    }

    fn rename_folder(&self, from: &str, to: &str) -> Result<(), Trouble> {
        let tools = Tools {
            stop: Stop::default(),
            ..self.tools.clone()
        };
        let this = Server {
            tools: &tools,
            ..*self
        };
        this.ask(&[format!("rename {} {}", self.path(from), self.path(to))])?;
        Ok(())
    }

    fn remove(
        &self,
        files: &[String],
        stop: &Stop,
        done: &mut dyn FnMut(usize),
    ) -> Result<(), Trouble> {
        let tools = Tools {
            stop: stop.clone(),
            ..self.tools.clone()
        };
        let this = Server {
            tools: &tools,
            ..*self
        };
        let remove = |path: &String| format!("rm {}", self.path(path));
        let commands: Vec<String> = files.iter().map(remove).collect();
        this.run(&this.stage(false)?, &commands, &[], done)?;
        Ok(())
    }

    fn remove_folders(&self, folders: &[String]) -> Result<(), Trouble> {
        // It fails if somebody else has something in it, and the folder stays.
        let remove = |path: &String| format!("-rmdir {}", self.path(path));
        self.ask(&folders.iter().map(remove).collect::<Vec<_>>())?;
        Ok(())
    }

    /// After half a year, `ls` says the year in place of the hour.
    fn is_same_time(&self, one: &str, other: &str) -> bool {
        let parts = |time: &str| {
            let (day, rest) = time.rsplit_once(' ').unwrap_or(("", time));
            (day.to_owned(), rest.contains(':'))
        };
        one == other || parts(one).0 == parts(other).0 && parts(one).1 != parts(other).1
    }
}
