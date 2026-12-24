//! Puts the finished site where its readers get it: a folder, a server by SFTP, or a
//! Git repository.
//!
//! Nothing on the target is changed or removed that this app didn't put there, unless the
//! person says so. `Publisher` is all that the rest of the app needs:
//!
//! 1. `test` tries the way, and changes nothing that stays.
//! 2. `plan` says what `go` would do.
//! 3. `go` does just that, or stops if anything is no longer as the plan saw it.
//!
//! All of them wait for the network or the disk, so they belong on a thread of their own.

mod folder;
mod git;
mod list;
mod plan;
mod run;
mod sftp;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub use list::{List, Published};
pub use plan::{ByHand, Plan};
use run::Stop;

/// What went wrong, for the person.
#[derive(Debug, Clone, PartialEq)]
pub struct Trouble {
    /// For the page, which may offer something. See the codes below.
    pub code: &'static str,
    /// What is wrong.
    pub text: String,
    /// What to do.
    pub hint: String,
    /// The server's, with `NEW_SERVER` and `CHANGED_SERVER`.
    pub fingerprint: Option<String>,
}

/// The person has to compare the fingerprint, and then `Publisher::accept` takes it.
pub const NEW_SERVER: &str = "new_server";
/// The server isn't the one that was accepted. `accept` works here too, but the page should
/// make that hard.
pub const CHANGED_SERVER: &str = "changed_server";
/// Files were changed by hand, and nothing was sent. `Hand` says what to do with them.
pub const BY_HAND: &str = "by_hand";
/// Something changed since the plan. Make another.
pub const OLD_PLAN: &str = "old_plan";
/// The person stopped it. Another plan goes on.
pub const STOPPED: &str = "stopped";

impl Trouble {
    fn new(code: &'static str, text: impl Into<String>, hint: impl Into<String>) -> Trouble {
        Trouble {
            code,
            text: text.into(),
            hint: hint.into(),
            fingerprint: None,
        }
    }

    /// The form that the page gets.
    pub fn to_json(&self) -> Value {
        let mut value = json!({ "error": self.text, "hint": self.hint, "code": self.code });
        if let Some(fingerprint) = &self.fingerprint {
            value["fingerprint"] = json!(fingerprint);
        }
        value
    }

    /// A file or folder of this computer that can't be used. `what` is such as "write x".
    fn of_file(what: &str, error: &io::Error) -> Trouble {
        match error.kind() {
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => Trouble::new(
                "disk_full",
                format!("Can't {what}: the disk is full."),
                "Make some room, then publish again. It goes on where it stopped.",
            ),
            ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => Trouble::new(
                "no_right",
                format!("Can't {what}: you don't have the right to."),
                "Change the rights of the folder, or choose another one.",
            ),
            _ => Trouble::new(
                "file",
                format!("Can't {what}: {error}."),
                "Check that the folder is still there, then try again.",
            ),
        }
    }
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{} {}", self.text, self.hint)
    }
}

impl std::error::Error for Trouble {}

/// How a site gets to its readers.
#[derive(Debug, Clone, PartialEq)]
pub enum Way {
    Folder {
        folder: PathBuf,
    },
    Sftp(Sftp),
    Git {
        /// The one that the branch belongs to, or else `origin`.
        remote: Option<String>,
        /// If it is given, another branch is refused.
        branch: Option<String>,
        /// For each commit.
        message: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sftp {
    /// A name of the person's own `~/.ssh/config` is fine too.
    pub host: String,
    pub port: Option<u16>,
    pub user: Option<String>,
    /// On the server. It counts from where the server starts, unless it begins with `/`.
    pub folder: String,
    /// The file of the key, if it isn't one that `ssh` finds by itself.
    pub key: Option<String>,
    /// The site itself, for a server with `alola serve`, in place of plain files.
    pub site_itself: bool,
}

impl Way {
    pub fn from_json(value: &Value) -> Result<Way, Trouble> {
        let text = |name: &str| match &value[name] {
            Value::Null => Ok(None),
            Value::String(text) => Ok(Some(text.trim().to_owned()).filter(|text| !text.is_empty())),
            _ => Err(setting(format!("The setting \"{name}\" has to be text."))),
        };
        let needed = |name: &str, what: &str| {
            text(name)?.ok_or_else(|| setting(format!("{what} is missing.")))
        };
        match value["way"].as_str() {
            Some("folder") => Ok(Way::Folder {
                folder: needed("folder", "The folder")?.into(),
            }),
            Some("sftp") => {
                let port = match &value["port"] {
                    Value::Null => None,
                    Value::String(text) if text.trim().is_empty() => None,
                    Value::String(text) => Some(text.trim().parse().unwrap_or(0)),
                    port => Some(port.as_u64().and_then(|n| n.try_into().ok()).unwrap_or(0)),
                };
                let way = Sftp {
                    host: needed("host", "The name of the server")?,
                    port,
                    user: text("user")?,
                    folder: needed("folder", "The folder on the server")?,
                    key: text("key")?,
                    site_itself: match text("what")?.as_deref() {
                        None | Some("files") => false,
                        Some("site") => true,
                        Some(_) => return Err(setting("\"what\" is either files or site.")),
                    },
                };
                sftp::check(&way)?;
                Ok(Way::Sftp(way))
            }
            Some("git") => Ok(Way::Git {
                remote: text("remote")?,
                branch: text("branch")?,
                message: text("message")?,
            }),
            _ => Err(setting("No way of publishing is chosen yet.")),
        }
    }

    pub fn to_json(&self) -> Value {
        match self {
            Way::Folder { folder } => {
                json!({ "way": "folder", "folder": folder.to_string_lossy() })
            }
            Way::Sftp(way) => json!({
                "way": "sftp",
                "host": way.host,
                "port": way.port,
                "user": way.user,
                "folder": way.folder,
                "key": way.key,
                "what": if way.site_itself { "site" } else { "files" },
            }),
            Way::Git {
                remote,
                branch,
                message,
            } => {
                json!({ "way": "git", "remote": remote, "branch": branch, "message": message })
            }
        }
    }
}

fn setting(text: impl Into<String>) -> Trouble {
    Trouble::new(
        "settings",
        text,
        "Change it in the settings for publishing.",
    )
}

/// What to do with files on the target that were changed or put there by hand.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hand {
    /// Send nothing at all.
    Stop,
    /// Replace or remove them.
    Replace,
    /// Leave them as they are, and send the rest.
    Keep,
}

/// How far `Publisher::go` is.
#[derive(Debug, Clone, PartialEq)]
pub struct Progress {
    /// `sending`, `swapping`, `removing`, `committing` or `pushing`.
    pub step: &'static str,
    pub done: usize,
    pub of: usize,
    /// The file that comes next. Empty at the end.
    pub file: String,
}

impl Progress {
    pub fn to_json(&self) -> Value {
        json!({ "step": self.step, "done": self.done, "of": self.of, "file": self.file })
    }
}

/// A good test of the connection.
#[derive(Debug, Clone, PartialEq)]
pub struct Tested {
    pub text: String,
    /// What the person should know.
    pub notes: Vec<String>,
}

impl Tested {
    pub fn to_json(&self) -> Value {
        json!({ "text": self.text, "notes": self.notes })
    }
}

/// What `Publisher::go` did.
#[derive(Debug, Clone, PartialEq)]
pub struct Done {
    pub sent: usize,
    pub removed: usize,
    /// Changed by hand, and left alone.
    pub kept: usize,
    pub text: String,
}

impl Done {
    pub fn to_json(&self) -> Value {
        json!({ "sent": self.sent, "removed": self.removed, "kept": self.kept, "text": self.text })
    }
}

/// Mostly for tests, which must not touch the person's own settings of `ssh` and `git`.
#[derive(Debug, Clone)]
struct Tools {
    /// Takes the place of all settings and known servers of the person and the system.
    ssh_config: Option<PathBuf>,
    env: Vec<(&'static str, String)>,
    /// Lets Git push to a folder.
    #[cfg(test)]
    has_local_remotes: bool,
    /// How long a program may say nothing.
    silence: Duration,
    stop: Stop,
}

impl Default for Tools {
    fn default() -> Tools {
        Tools {
            ssh_config: None,
            env: Vec::new(),
            #[cfg(test)]
            has_local_remotes: false,
            silence: Duration::from_secs(60),
            stop: Stop::default(),
        }
    }
}

/// One way of publishing one site.
pub struct Publisher {
    way: Way,
    site: PathBuf,
    /// The app's own folder for this site. Nobody else writes there.
    own: PathBuf,
    tools: Tools,
}

impl Publisher {
    /// `own` is a folder of the app for this site alone, outside the site. It is made
    /// if need be, and keeps the lists and the accepted servers.
    pub fn new(way: Way, site: &Path, own: &Path) -> Result<Publisher, Trouble> {
        let whole = |path: &Path| {
            std::path::absolute(path).map_err(|e| Trouble::of_file("find the folder", &e))
        };
        let publisher = Publisher {
            way,
            site: whole(site)?,
            own: whole(own)?,
            tools: Tools::default(),
        };
        make_private(&publisher.own).map_err(|e| Trouble::of_file("make the app's folder", &e))?;
        Ok(publisher)
    }

    /// Another thread can set this flag, and `test`, `plan` and `go` then end soon with the
    /// code `STOPPED`. Once `go` has begun to swap files, it finishes that first. The caller
    /// clears the flag before the next run.
    pub fn stop_with(&mut self, flag: Arc<AtomicBool>) {
        self.tools.stop = Stop(flag);
    }

    /// Whether `plan` wants the finished site, as `alola::export::build` makes it.
    pub fn needs_build(&self) -> bool {
        match &self.way {
            Way::Folder { .. } => true,
            Way::Sftp(way) => !way.site_itself,
            Way::Git { .. } => false,
        }
    }

    pub fn test(&self) -> Result<Tested, Trouble> {
        match &self.way {
            Way::Folder { folder } => self.folder(folder)?.test(),
            Way::Sftp(way) => self.sftp(way)?.test(),
            Way::Git { .. } => self.git().test(),
        }
    }

    /// Takes the server with this fingerprint for the right one from now on. It asks the
    /// server again, so nothing but the shown key can be accepted.
    pub fn accept(&self, fingerprint: &str) -> Result<(), Trouble> {
        match &self.way {
            Way::Sftp(way) => self.sftp(way)?.accept(fingerprint),
            _ => Ok(()),
        }
    }

    /// What would be done. `built` is the finished site if `needs_build`. It has to stay
    /// as it is until `go` is over.
    pub fn plan(&self, built: Option<&Path>) -> Result<Plan, Trouble> {
        let made = match built {
            _ if matches!(self.way, Way::Git { .. }) => return self.git().plan(),
            Some(built) if self.needs_build() => plan::Made::files(built, &self.tools.stop)?,
            None if self.needs_build() => {
                return Err(Trouble::new(
                    "not_built",
                    "The site hasn't been made yet.",
                    "Try again. If that doesn't help, it is a mistake in the app.",
                ));
            }
            _ => plan::Made::site(&self.site, &self.tools.stop)?,
        };
        let target = self.target();
        let (last, broken) = List::load(&self.own, &target);
        let mut plan = match &self.way {
            Way::Folder { folder } => plan::plan(&self.folder(folder)?, made, &last, target),
            Way::Sftp(way) => plan::plan(&self.sftp(way)?, made, &last, target),
            Way::Git { .. } => self.git().plan(),
        }?;
        if broken {
            plan.problems.push(
                "The app's list of what it published can't be read, so old files of the site stay \
                 where they are."
                    .into(),
            );
        }
        Ok(plan)
    }

    /// Does what the plan says. A run that broke is continued by another plan and `go`.
    pub fn go(
        &self,
        plan: &Plan,
        hand: Hand,
        step: &mut dyn FnMut(&Progress),
    ) -> Result<Done, Trouble> {
        let target = self.target();
        if plan.target != target {
            return Err(old_plan("The settings for publishing have changed."));
        }
        let mut lock = fs::OpenOptions::new();
        let lock = lock.write(true).create(true).truncate(false);
        let lock = lock.open(self.own.join("lock"));
        let lock = lock.map_err(|e| Trouble::of_file("use the app's folder", &e))?;
        if let Err(fs::TryLockError::WouldBlock) = lock.try_lock() {
            return Err(Trouble::new(
                "busy",
                "This site is being published already.",
                "Wait until that is over.",
            ));
        }
        let _lock = Locked(lock);
        let (mut list, _) = List::load(&self.own, &target);
        match &self.way {
            Way::Folder { folder } => plan::go(
                &self.folder(folder)?,
                plan,
                &mut list,
                hand,
                &self.tools.stop,
                step,
            ),
            Way::Sftp(way) => plan::go(
                &self.sftp(way)?,
                plan,
                &mut list,
                hand,
                &self.tools.stop,
                step,
            ),
            Way::Git { .. } => self.git().go(plan, &mut list, step),
        }
    }

    /// What was published the last time, by the way that is chosen now.
    pub fn last(&self) -> List {
        List::load(&self.own, &self.target()).0
    }

    fn folder(&self, folder: &Path) -> Result<folder::Folder, Trouble> {
        folder::Folder::new(folder, &self.site, &self.tools.stop)
    }

    fn sftp<'a>(&'a self, way: &'a Sftp) -> Result<sftp::Server<'a>, Trouble> {
        sftp::check(way)?;
        Ok(sftp::Server {
            way,
            own: &self.own,
            tools: &self.tools,
        })
    }

    fn git(&self) -> git::Git<'_> {
        git::Git { of: self }
    }

    /// The place that a list belongs to. Another key or port is still the same place.
    fn target(&self) -> String {
        match &self.way {
            Way::Folder { folder } => format!("folder {}", folder.display()),
            // Without what goes up, so that a change of that takes the old files away.
            Way::Sftp(way) => format!(
                "sftp {}@{} {}",
                way.user.as_deref().unwrap_or(""),
                way.host,
                sftp::base(&way.folder),
            ),
            Way::Git { remote, branch, .. } => format!(
                "git {} {}",
                remote.as_deref().unwrap_or(""),
                branch.as_deref().unwrap_or("")
            ),
        }
    }
}

/// Ends the lock by itself. A program that another thread is just starting can still have
/// the file open, so closing it here isn't enough.
struct Locked(File);

impl Drop for Locked {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// Writes the workflow for GitHub Pages into the repository of a site, and gives its place.
/// `daily` also makes the site anew each morning, for posts with a date to come. A file that
/// is there already stays, and is an error.
pub fn add_pages_file(publisher: &Publisher, daily: bool) -> Result<PathBuf, Trouble> {
    publisher.git().add_pages_file(daily)
}

fn old_plan(text: &str) -> Trouble {
    Trouble::new(
        OLD_PLAN,
        text,
        "Look at the changes once more, then publish.",
    )
}

/// A program of the system, which can't ask anything.
fn program(name: &str, tools: &Tools) -> Command {
    let mut command = Command::new(name);
    command.env("LC_ALL", "C").env("TZ", "UTC");
    command.env("SSH_ASKPASS_REQUIRE", "never");
    command.envs(tools.env.iter().map(|(name, value)| (name, value)));
    #[cfg(windows)]
    {
        // No window of its own.
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    }
    command
}

/// If a program couldn't be started.
fn not_started(name: &str, error: &io::Error) -> Trouble {
    if error.kind() != ErrorKind::NotFound {
        return Trouble::new(
            "no_program",
            format!("The program {name} can't be started: {error}."),
            "Check that it works in a terminal.",
        );
    }
    let hint = match (name, cfg!(windows), cfg!(target_os = "macos")) {
        ("git", true, _) => "Install Git for Windows from git-scm.com, then start the app again.",
        ("git", _, true) => {
            "Open Terminal, enter xcode-select --install, and try again after that."
        }
        ("git", ..) => "Install the package git, then try again.",
        (_, true, _) => {
            "In the settings of Windows, under Optional features, add OpenSSH Client. Then start \
             the app again."
        }
        _ => "Install the OpenSSH client (often the package openssh-client), then try again.",
    };
    Trouble::new(
        "no_program",
        format!("The program {name} isn't on this computer."),
        hint,
    )
}

fn hex(bytes: impl AsRef<[u8]>) -> String {
    bytes.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// The SHA-256 of a file, and how long it is.
fn sum_of(path: &Path) -> io::Result<(String, u64)> {
    pour(&mut File::open(path)?, None)
}

/// The same, and copies it on the way.
fn pour(file: &mut File, mut to: Option<&mut File>) -> io::Result<(String, u64)> {
    let mut hash = Sha256::new();
    let mut part = vec![0; 64 * 1024];
    let mut size = 0;
    loop {
        let length = file.read(&mut part)?;
        if length == 0 {
            return Ok((hex(hash.finalize()), size));
        }
        hash.update(&part[..length]);
        if let Some(to) = &mut to {
            to.write_all(&part[..length])?;
        }
        size += length as u64;
    }
}

/// A folder that only this person can look into.
fn make_private(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}

/// Writes beside the file, and then swaps.
fn write_whole(path: &Path, text: &[u8]) -> io::Result<()> {
    let mut beside = path.as_os_str().to_owned();
    beside.push(OsStr::new(".new"));
    let beside = PathBuf::from(beside);
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&beside)?;
    file.write_all(text)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&beside, path)
}

/// For names that nobody can know before.
fn random() -> String {
    use std::hash::{BuildHasher, RandomState};
    format!("{:016x}", RandomState::new().hash_one(()))
}

/// The first few names, for a sentence.
fn some_of(names: &[String]) -> String {
    let shown = names.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
    match names.len().saturating_sub(3) {
        0 => shown,
        more => format!("{shown} and {more} more"),
    }
}

/// By path, and with the SHA-256 of what was published: see `Plan::sources`.
pub type Sources = BTreeMap<String, String>;

const NOT_EMPTY: &str = "There are files in this folder already. The app leaves alone what it \
                         didn't put there, and asks if one is in the way.";
