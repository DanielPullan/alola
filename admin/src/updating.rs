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

#[cfg(windows)]
use crate::files::patiently;
use crate::files::{sync_folder, write_private};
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

/// How long after its start a program removes the one before it. Until `START` is over, that
/// one may have to come back.
pub const SETTLED: Duration = Duration::from_secs(120);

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

    /// Removes what the last update has left, if the program that runs now is the one in its
    /// place. Otherwise that may be the only good one.
    pub fn clear(&self) {
        let is_there = update::check_version(&self.program, PROGRAM, self.version, TIME).is_ok();
        if let Ok(place) = self.place()
            && is_there
        {
            remove(&beside(&place));
            Private::clear(place.parent().unwrap_or(&place));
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
        is_free(&beside(&place))?;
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
    /// Puts it in the place of the old one, which is kept beside it.
    pub fn swap(self) -> Result<Swapped, Trouble> {
        let old = beside(&self.place);
        is_free(&old)?;
        // After a power cut, a program in its place that isn't whole would be the only one.
        sync(&self.new);
        put(&self.new, &self.place, &old).map_err(|e| {
            let is_lost = self.place.symlink_metadata().is_err() && old.exists();
            match is_lost {
                true => now_at(&old, &self.place, &e),
                false => not_allowed(&self.place, &e),
            }
        })?;
        sync_folder(&self.place);
        Ok(Swapped {
            private: self.private,
            place: self.place,
            old,
        })
    }
}

/// The old program couldn't be put back, so the person has to know where it is.
fn now_at(old: &Path, place: &Path, e: &io::Error) -> Trouble {
    let (old, place) = (shown_path(old), shown_path(place));
    let error = format!("The new version didn't start, and the old one is now {old}: {e}.");
    let hint = format!("Quit Alola and rename that to {place}.");
    Trouble::new(500, error, hint)
}

/// Where the old program is until the new one has shown that it works. Nothing else ever
/// removes it from there.
fn beside(place: &Path) -> PathBuf {
    // Later versions look for this name too. Nobody calls a copy of their own that.
    match place.extension() {
        Some(ending) => place.with_extension(format!("before-update.{}", ending.display())),
        None => place.with_extension("before-update"),
    }
}

fn is_free(old: &Path) -> Result<(), Trouble> {
    if old.symlink_metadata().is_err() {
        return Ok(());
    }
    let error = format!("The last update has left {}.", shown_path(old));
    let hint = "The app removes it soon after its start. If it is still there in five minutes, \
                delete it yourself.";
    Err(Trouble::new(409, error, hint))
}

/// All of a program is on the disk after this, where the system can do that.
fn sync(place: &Path) {
    if place.is_dir() {
        for entry in fs::read_dir(place).into_iter().flatten().flatten() {
            sync(&entry.path());
        }
    }
    let file = fs::File::options()
        .read(true)
        .write(cfg!(windows))
        .open(place);
    let _ = file.and_then(|file| file.sync_all());
}

/// Both change places at once, so there is always a program.
#[cfg(target_os = "macos")]
fn exchange(one: &Path, other: &Path) -> io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let text = |path: &Path| CString::new(path.as_os_str().as_bytes());
    let (one, other) = (text(one)?, text(other)?);
    // SAFETY: both are texts with an end, and it keeps neither.
    match unsafe { libc::renamex_np(one.as_ptr(), other.as_ptr(), libc::RENAME_SWAP) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

#[cfg(target_os = "macos")]
fn put(new: &Path, place: &Path, old: &Path) -> io::Result<()> {
    fs::rename(new, old)?;
    exchange(old, place).inspect_err(|_| {
        let _ = fs::rename(old, new);
    })
}

/// The new one has gone to `bad` or nowhere after that.
#[cfg(target_os = "macos")]
fn put_back(place: &Path, old: &Path, bad: &Path) -> io::Result<()> {
    match exchange(old, place) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => fs::rename(old, place),
        done => done.map(|()| {
            let _ = fs::rename(old, bad);
        }),
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn put(new: &Path, place: &Path, old: &Path) -> io::Result<()> {
    fs::hard_link(place, old)?;
    fs::rename(new, place).inspect_err(|_| {
        let _ = fs::remove_file(old);
    })
}

#[cfg(all(unix, not(target_os = "macos")))]
fn put_back(place: &Path, old: &Path, _: &Path) -> io::Result<()> {
    fs::rename(old, place)
}

/// Windows can't replace a program that runs, and can rename it.
#[cfg(windows)]
fn put(new: &Path, place: &Path, old: &Path) -> io::Result<()> {
    patiently(|| fs::rename(place, old))?;
    patiently(|| fs::rename(new, place)).inspect_err(|_| {
        let _ = patiently(|| fs::rename(old, place));
    })
}

#[cfg(windows)]
fn put_back(place: &Path, old: &Path, bad: &Path) -> io::Result<()> {
    match patiently(|| fs::rename(place, bad)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    patiently(|| fs::rename(old, place))
}

/// The new version is in its place, and the old one is still there.
#[derive(Debug)]
pub struct Swapped {
    private: Private,
    place: PathBuf,
    old: PathBuf,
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
        if started.is_ok() {
            // On Windows it still runs, so the new one does this.
            remove(&self.old);
            return started;
        }
        let _ = fs::remove_file(state.taking_over());
        let bad = self.private.path().join("bad");
        put_back(&self.place, &self.old, &bad).map_err(|e| now_at(&self.old, &self.place, &e))?;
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
        #[cfg(target_os = "macos")]
        let mut app = InApp::new(&self.place);
        let mut child = self
            .command()
            .and_then(|mut command| Ok(command.spawn()?))
            .map_err(|e| failed(format!(": {e:#}")))?;
        let start = Instant::now();
        while !running::is_there(&message.host, &message.secret) {
            let is_over = child.try_wait().ok().flatten().is_some() || start.elapsed() > patience;
            #[cfg(target_os = "macos")]
            let is_over = is_over || app.has_ended();
            if is_over {
                #[cfg(target_os = "macos")]
                app.kill();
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

fn remove(program: &Path) {
    let _ = match program.is_dir() && cfg!(target_os = "macos") {
        true => fs::remove_dir_all(program),
        false => fs::remove_file(program),
    };
}

/// What the system starts for a Mac belongs to `open` and not to this program, so it is
/// known by where it is.
#[cfg(target_os = "macos")]
struct InApp {
    folder: PathBuf,
    before: Vec<i32>,
    /// Since when the app is there without its program.
    alone: Option<Instant>,
}

#[cfg(target_os = "macos")]
impl InApp {
    fn new(app: &Path) -> InApp {
        InApp {
            folder: app.join("Contents/MacOS"),
            before: InApp::all(),
            alone: None,
        }
    }

    /// All that runs.
    fn all() -> Vec<i32> {
        let mut ids = vec![0_i32; 32 * 1024];
        let size = i32::try_from(size_of_val(&*ids)).unwrap_or(0);
        // SAFETY: it writes at most `size` bytes, which are there.
        let count = unsafe { libc::proc_listallpids(ids.as_mut_ptr().cast(), size) };
        ids.truncate(usize::try_from(count).unwrap_or(0));
        ids
    }

    /// The programs of the app that weren't there before.
    fn new_ones(&self) -> Vec<(i32, PathBuf)> {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let place = |id: i32| {
            let mut text = [0_u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
            let size = libc::PROC_PIDPATHINFO_MAXSIZE as u32;
            // SAFETY: as above.
            let length = unsafe { libc::proc_pidpath(id, text.as_mut_ptr().cast(), size) };
            let length = usize::try_from(length).ok().filter(|length| *length > 0)?;
            Some((id, PathBuf::from(OsStr::from_bytes(&text[..length]))))
        };
        let ids = InApp::all().into_iter();
        let all = ids.filter(|id| !self.before.contains(id)).filter_map(place);
        all.filter(|(_, place)| place.starts_with(&self.folder))
            .collect()
    }

    /// Whether the program has ended, or never came, and only what has started it is left, with a message
    /// for the person.
    fn has_ended(&mut self) -> bool {
        let all = self.new_ones();
        if all.is_empty() || all.iter().any(|(_, place)| place.ends_with(PROGRAM)) {
            self.alone = None;
            return false;
        }
        let since = self.alone.get_or_insert_with(Instant::now);
        since.elapsed() > Duration::from_secs(10)
    }

    /// Ends all of it, so that it doesn't go on from a place that is about to go.
    fn kill(&self) {
        for (id, _) in self.new_ones() {
            // SAFETY: it only sends a signal, to what this program has let start.
            unsafe { libc::kill(id, libc::SIGKILL) };
        }
    }
}
