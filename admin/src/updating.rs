//! Puts a newer release in the place of this program and lets it go on in its place. It
//! uses the same parts as `alola update`.
//!
//! The page only says that it wants this. Which version, from where and into which place is
//! decided here. The old program waits until the new one has shown that it answers, and goes
//! on itself if it doesn't.

use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};
use std::{fmt, fs, io};

use alola::fetch::{Curl, Fetch, Private, run_within, system_program};
use alola::update::{self, Version};
use alola::{real_path, shown_path};
use serde_json::{Value, json};

use crate::files::write_private;
use crate::guard::Secret;
use crate::state::{State, now};
use crate::trouble::Trouble;
use crate::{NAME, running};

/// The name of the program, and of its archives.
const PROGRAM: &str = "alola-admin";

/// What the app for a Mac says it is. The same is in scripts/release.py.
const MAC_ID: &str = "io.github.danielpullan.alola-admin";

/// How long the new program may take to say its version, and to answer.
const TIME: Duration = Duration::from_secs(20);
pub const START: Duration = Duration::from_secs(60);

/// The option to leave the browser alone.
pub const QUIET: &str = "--no-browser";

/// How old the message to the new program may be, in seconds.
const FRESH: u64 = 120;

const DAY: u64 = 24 * 60 * 60;

/// What this program needs to update itself. Tests have others.
pub struct Updates {
    pub program: PathBuf,
    pub version: Version,
    pub fetch: Box<dyn Fetch + Send + Sync>,
}

impl fmt::Debug for Updates {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Updates({})", self.version)
    }
}

impl Updates {
    pub fn usual() -> Result<Updates, Trouble> {
        let cannot = |e| Trouble::new(500, format!("Can't find this program: {e}"), "");
        Ok(Updates {
            program: std::env::current_exe().map_err(cannot)?,
            version: Version::read(env!("CARGO_PKG_VERSION")).expect("a version"),
            fetch: Box::new(Curl),
        })
    }

    /// Asks GitHub for the newest version, and keeps what it says.
    pub fn look(&self, state: &State) -> Result<(), Trouble> {
        // Before that, so that a try without the internet counts too.
        state.set_app("looked", now())?;
        let newest = update::newest(&*self.fetch)?;
        state.set_app("newest", newest.to_string())
    }

    /// Whether to look without being asked: once a day, and only if this program could be
    /// updated here.
    pub fn is_due(&self, state: &State) -> bool {
        let looked = state.app()["looked"].as_u64().unwrap_or(0);
        state.looks() && now().abs_diff(looked) >= DAY && self.place().is_ok()
    }

    /// The newer version that is known of, for the page.
    pub fn to_json(&self, state: &State) -> Value {
        let newest = state.app()["newest"].as_str().and_then(Version::read);
        let newer = newest.filter(|newest| *newest > self.version);
        json!({
            "looks": state.looks(),
            "newest": newer.map(|version| version.to_string()),
            "notes": newer.map(Version::notes),
        })
    }

    /// What is replaced: the program, or the whole app on a Mac.
    fn place(&self) -> Result<PathBuf, Trouble> {
        let cannot = |hint: &str| {
            let error = format!("{NAME} can't update itself where it is now.");
            Err(Trouble::new(422, error, hint))
        };
        let program =
            real_path(&self.program).map_err(|e| Trouble::io("find", &self.program, &e))?;
        if shown_path(&program).contains("/AppTranslocation/") {
            return cannot(
                "macOS runs it from a hidden place, as it was never dragged into Applications. \
                 Quit it, drag it there in Finder, and start it there. If it is there already, \
                 drag it out and in again.",
            );
        }
        if update::managed(&program).is_some() {
            return cannot(
                "A package manager has put it there, or it was built from the sources. Update it \
                 the same way as you got it.",
            );
        }
        if !cfg!(target_os = "macos") {
            return Ok(program);
        }
        let app = program.ancestors().nth(3).unwrap_or(&program);
        let is_app = app.extension().is_some_and(|ending| ending == "app");
        match is_app && program.ends_with(format!("Contents/MacOS/{PROGRAM}")) {
            true => Ok(app.to_owned()),
            false => cannot("It isn't in its app. Get the app, and put it into Applications."),
        }
    }

    /// Gets the newest version and checks it. Nothing of the program changes. `None` if there
    /// is no newer one.
    pub fn get(&self) -> Result<Option<Ready>, Trouble> {
        let place = self.place()?;
        let version = update::newest(&*self.fetch)?;
        if version <= self.version {
            return Ok(None);
        }
        let folder = place.parent().unwrap_or(&place);
        update::others_cannot_change(&[folder, &place])?;
        // Before the archive is fetched, as this fails where nothing can be written.
        let private = Private::inside(folder).map_err(|e| not_allowed(&place, &e))?;
        let failed = |e: anyhow::Error| {
            let why = Trouble::from(e);
            let error = format!(
                "Nothing has changed, as the new version can't be used: {}.",
                why.error
            );
            let hint = match why.hint.is_empty() {
                true => "You can get it yourself.".to_owned(),
                false => format!("{}.", why.hint),
            };
            Trouble::new(422, error, hint)
        };
        let (ending, part) = match std::env::consts::OS {
            "macos" => ("zip", format!("{NAME}.app")),
            "windows" => ("zip", format!("{PROGRAM}.exe")),
            _ => ("tar.gz", PROGRAM.to_owned()),
        };
        let new = update::unpacked(
            PROGRAM,
            version,
            ending,
            &part,
            private.path(),
            &*self.fetch,
        )
        .map_err(failed)?;
        let mut program = new.clone();
        if cfg!(target_os = "macos") {
            check_seal(&new).map_err(failed)?;
            program.extend(["Contents", "MacOS", PROGRAM]);
        } else {
            let keep = || -> io::Result<()> {
                alola::themes::keep_rights(&place.metadata()?, &fs::File::open(&new)?)
            };
            keep().map_err(|e| failed(e.into()))?;
        }
        update::check_version(&program, PROGRAM, version, TIME).map_err(failed)?;
        Ok(Some(Ready {
            private,
            new,
            place,
            version,
        }))
    }
}

fn not_allowed(place: &Path, e: &io::Error) -> Trouble {
    let error = format!("{NAME} may not change {}: {e}.", shown_path(place));
    let hint = match cfg!(target_os = "macos") {
        true => {
            "Drag the app into Applications if it isn't there. If it is, allow it in the System \
             Settings, under Privacy & Security, App Management."
        }
        false => "Move the program into a folder of your own, and start it there.",
    };
    Trouble::new(422, error, hint)
}

/// The seal of the app for a Mac says that all of it is there and that it is this one.
fn check_seal(app: &Path) -> anyhow::Result<()> {
    let mut codesign = Command::new(system_program("codesign")?);
    codesign.args(["--verify", "--strict", "--deep"]);
    codesign.arg(format!("-R=identifier \"{MAC_ID}\"")).arg(app);
    let checked = run_within(&mut codesign, "", START)?;
    anyhow::ensure!(checked.status.success(), "its seal is broken");
    Ok(())
}

/// A newer version, checked and beside the old one.
#[derive(Debug)]
pub struct Ready {
    private: Private,
    new: PathBuf,
    place: PathBuf,
    pub version: Version,
}

impl Ready {
    /// Puts it in the place of the old one, which is kept.
    pub fn swap(self) -> Result<Swapped, Trouble> {
        // Windows can't delete what still runs, so there it can't be in the private folder.
        let aside = match cfg!(windows) {
            true => aside(&self.place),
            false => self.private.path().join("old"),
        };
        if cfg!(windows) && fs::remove_file(&aside).is_err() && aside.exists() {
            let error = "The version from before the last update still runs.";
            return Err(Trouble::new(422, error, "Start the computer again."));
        }
        let rename = |from: &Path, to: &Path| fs::rename(from, to);
        update::swap(&self.new, &self.place, &aside, rename).map_err(|e| {
            match e.downcast_ref::<io::Error>() {
                Some(e) => not_allowed(&self.place, e),
                None => e.into(),
            }
        })?;
        Ok(Swapped {
            private: self.private,
            place: self.place,
            aside,
        })
    }
}

fn aside(program: &Path) -> PathBuf {
    program.with_extension("old.exe")
}

/// The new version is in its place, and the old one is still there.
#[derive(Debug)]
pub struct Swapped {
    private: Private,
    place: PathBuf,
    aside: PathBuf,
}

impl Swapped {
    /// Starts the new one, which goes on at the same address with the same secret. If it
    /// doesn't answer there, the old one comes back into its place. Nobody else may listen at
    /// the address any more. Returns the new program if it has to be waited for.
    pub fn hand_over(
        self,
        state: &State,
        message: &Message,
        patience: Duration,
    ) -> Result<Option<Child>, Trouble> {
        let started = self.start(state, message, patience);
        if started.is_err() {
            let _ = fs::remove_file(state.taking_over());
            let failed = self.private.path().join("failed");
            fs::rename(&self.place, failed)
                .and_then(|()| fs::rename(&self.aside, &self.place))
                .map_err(|e| Trouble::io("put the old version back to", &self.place, &e))?;
        }
        started
    }

    fn start(
        &self,
        state: &State,
        message: &Message,
        patience: Duration,
    ) -> Result<Option<Child>, Trouble> {
        let failed = |why: String| {
            let error =
                format!("The new version didn't start, so you still have the old one{why}.");
            Trouble::new(500, error, "Your texts are all there.")
        };
        message.write(state).map_err(|e| failed(format!(": {e}")))?;
        let mut child = self
            .command()
            .and_then(|mut command| Ok(command.spawn()?))
            .map_err(|e| failed(format!(": {e:#}")))?;
        let start = Instant::now();
        while !running::is_there(&message.host, &message.secret) {
            let ended = child.try_wait().ok().flatten();
            if ended.is_some() || start.elapsed() > patience {
                let _ = child.kill();
                let _ = child.wait();
                return Err(failed(String::new()));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if cfg!(target_os = "macos") {
            // It only waits for the end of the app.
            let _ = child.kill();
            let _ = child.wait();
        }
        // On Linux both have the same terminal, which closes with the first of them.
        Ok((!cfg!(any(windows, target_os = "macos"))).then_some(child))
    }

    fn command(&self) -> anyhow::Result<Command> {
        let mut command = Command::new(&self.place);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            use std::process::Stdio;
            /// A window of its own, as that of the old one closes.
            const CREATE_NEW_CONSOLE: u32 = 0x10;
            command.creation_flags(CREATE_NEW_CONSOLE);
            command.stdin(Stdio::null());
            command.stdout(Stdio::null()).stderr(Stdio::null());
        }
        if cfg!(target_os = "macos") {
            // Another one with the same name, that of the old version, still runs. The
            // browser stays in front. And it ends when the app does.
            command = Command::new(system_program("open")?);
            command.args(["-n", "-g", "-W"]).arg(&self.place);
        }
        if std::env::args().any(|word| word == QUIET) {
            if cfg!(target_os = "macos") {
                command.arg("--args");
            }
            command.arg(QUIET);
        }
        Ok(command)
    }
}

/// What the old program leaves for the new one, in a file that only the person can read and
/// that is there for a moment. So the pages that are open go on working.
pub struct Message {
    /// Such as `127.0.0.1:1234`.
    pub host: String,
    pub secret: Secret,
    /// The folders of the open sites, the last one at the end.
    pub sites: Vec<String>,
}

impl Message {
    fn write(&self, state: &State) -> io::Result<()> {
        let all = json!({
            "time": now(), "host": self.host, "secret": self.secret.text(), "sites": self.sites,
        });
        write_private(&state.taking_over(), all.to_string().as_bytes())
    }

    /// The one that has just been left, which is gone by that.
    pub fn take(state: &State) -> Option<Message> {
        let file = state.taking_over();
        let text = fs::read(&file).ok()?;
        fs::remove_file(&file).ok()?;
        let all: Value = serde_json::from_slice(&text).ok()?;
        let sites = all["sites"].as_array()?.iter();
        let is_fresh = now().abs_diff(all["time"].as_u64()?) < FRESH;
        is_fresh.then_some(Message {
            host: running::address(all["host"].as_str()?)?.to_string(),
            secret: Secret::known(all["secret"].as_str()?)?,
            sites: sites
                .filter_map(|site| Some(site.as_str()?.to_owned()))
                .collect(),
        })
    }
}

/// Removes the old program, which Windows only allows once it has ended.
pub fn clear() {
    if !cfg!(windows) {
        return;
    }
    let Ok(program) = std::env::current_exe() else {
        return;
    };
    std::thread::spawn(move || {
        for _ in 0..20 {
            std::thread::sleep(Duration::from_secs(1));
            match fs::remove_file(aside(&program)) {
                Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {}
                _ => return,
            }
        }
    });
}
