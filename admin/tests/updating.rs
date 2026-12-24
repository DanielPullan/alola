//! A newer version in the place of the app. The new program is the real one, and what stands
//! for GitHub is made up.

use std::env::consts::{ARCH, EXE_SUFFIX, OS};
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use alola::fetch::{Fetch, RELEASES, Wanted, sha256};
use alola::update::Version;
use alola_admin::guard::Secret;
use alola_admin::state::State;
use alola_admin::updating::{Message, Updates};
use anyhow::Result;
use serde_json::{Value, json};
use tempfile::TempDir;

/// The version that the real program says.
const NEW: &str = env!("CARGO_PKG_VERSION");
const ID: &str = "io.github.danielpullan.alola-admin";
const MAC: bool = cfg!(target_os = "macos");

struct Release {
    version: String,
    archive: Vec<u8>,
    sums: Option<String>,
}

impl Fetch for Release {
    fn get(&self, wanted: &[Wanted], folder: &Path) -> Result<()> {
        let name = archive_name(&self.version);
        let top = format!("{RELEASES}download/v{}/", self.version);
        assert_eq!(wanted[0].url, format!("{top}SHA256SUMS"));
        assert_eq!(wanted[1].url, format!("{top}{name}"));
        let hash = sha256(&mut &*self.archive)?;
        let sums = format!("{hash}  {name}\n");
        fs::write(folder.join("0"), self.sums.as_ref().unwrap_or(&sums))?;
        fs::write(folder.join("1"), &self.archive)?;
        Ok(())
    }

    fn leads_to(&self, _: &str) -> Result<String> {
        Ok(format!("{RELEASES}tag/v{}", self.version))
    }
}

/// Without the internet.
struct Nobody;

impl Fetch for Nobody {
    fn get(&self, _: &[Wanted], _: &Path) -> Result<()> {
        panic!("nothing should be fetched")
    }

    fn leads_to(&self, _: &str) -> Result<String> {
        anyhow::bail!("there is no connection")
    }
}

fn name(version: &str) -> String {
    let arch = if ARCH == "aarch64" { "arm64" } else { ARCH };
    format!("alola-admin-{version}-{OS}-{arch}")
}

fn archive_name(version: &str) -> String {
    let ending = if OS == "linux" { "tar.gz" } else { "zip" };
    format!("{}.{ending}", name(version))
}

/// What is replaced, and the program in it, below a folder.
fn places(folder: &Path) -> (PathBuf, PathBuf) {
    if MAC {
        let app = folder.join("Alola Admin.app");
        let program = app.join("Contents/MacOS/alola-admin");
        return (app, program);
    }
    let program = folder.join(format!("alola-admin{EXE_SUFFIX}"));
    (program.clone(), program)
}

/// The app with the real program. That of a Mac starts it itself here.
fn make(folder: &Path, id: &str) -> PathBuf {
    let (place, program) = places(folder);
    fs::create_dir_all(program.parent().unwrap()).unwrap();
    fs::copy(env!("CARGO_BIN_EXE_alola-admin"), &program).unwrap();
    if MAC {
        let about = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict>\
             <key>CFBundleExecutable</key><string>alola-admin</string>\
             <key>CFBundleIdentifier</key><string>{id}</string>\
             <key>CFBundlePackageType</key><string>APPL</string>\
             <key>LSUIElement</key><true/></dict></plist>"
        );
        fs::write(place.join("Contents/Info.plist"), about).unwrap();
        let mut sign = Command::new("codesign");
        sign.args(["--force", "--sign", "-", "--identifier", id])
            .arg(&place);
        assert!(sign.output().unwrap().status.success());
    }
    place
}

/// A release with the app, which `change` can spoil.
fn release(version: &str, id: &str, change: impl Fn(&Path)) -> Release {
    let dir = TempDir::new().unwrap();
    let folder = dir.path().join(name(version));
    fs::create_dir(&folder).unwrap();
    change(&make(&folder, id));
    let archive = dir.path().join(archive_name(version));
    let mut tar = match std::env::var_os("SystemRoot").filter(|_| cfg!(windows)) {
        Some(system) => Command::new(Path::new(&system).join("System32").join("tar.exe")),
        None => Command::new("tar"),
    };
    tar.args(["-a", "-c", "-f"]).arg(&archive);
    tar.arg("-C").arg(dir.path()).arg(name(version));
    assert!(tar.status().unwrap().success());
    Release {
        version: version.into(),
        archive: fs::read(archive).unwrap(),
        sums: None,
    }
}

struct Old {
    folder: TempDir,
    place: PathBuf,
    updates: Updates,
}

/// An old version, which nothing starts.
fn old(fetch: impl Fetch + Send + Sync + 'static) -> Old {
    let folder = TempDir::new().unwrap();
    let (place, program) = places(folder.path());
    fs::create_dir_all(program.parent().unwrap()).unwrap();
    fs::write(&program, "old").unwrap();
    #[cfg(unix)]
    set_mode(&program, 0o755);
    let updates = Updates {
        program,
        version: Version::read("0.0.1").unwrap(),
        fetch: Box::new(fetch),
    };
    Old {
        folder,
        place,
        updates,
    }
}

#[cfg(unix)]
fn set_mode(file: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(file, fs::Permissions::from_mode(mode)).unwrap();
}

impl Old {
    fn is_as_before(&self) {
        assert_eq!(fs::read(&self.updates.program).unwrap(), b"old");
        let all = fs::read_dir(self.folder.path()).unwrap().count();
        assert_eq!(all, 1, "something was left behind");
    }

    fn refuses(&self) -> String {
        let trouble = self.updates.get().unwrap_err();
        self.is_as_before();
        format!("{} {}", trouble.error, trouble.hint)
    }
}

fn free_port() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let host = listener.local_addr().unwrap().to_string();
    (listener, host)
}

fn ask(message: &Message, method: &str, path: &str) -> (bool, Value) {
    let mut stream = TcpStream::connect(&message.host).unwrap();
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nX-Alola-Admin: {}\r\nContent-Length: 2\r\n\r\n{{}}",
        message.host, message.secret.text()
    )
    .unwrap();
    let mut all = String::new();
    stream.read_to_string(&mut all).unwrap();
    let (head, body) = all.split_once("\r\n\r\n").unwrap();
    (
        head.contains(" 200 "),
        serde_json::from_str(body).unwrap_or_default(),
    )
}

/// So that a program that is started uses the folder of the test, and never the person's.
fn state() -> (TempDir, State, std::sync::MutexGuard<'static, ()>) {
    static ONE: Mutex<()> = Mutex::new(());
    let one = ONE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let folder = TempDir::new().unwrap();
    // SAFETY: only these tests read or change it, one at a time.
    unsafe { std::env::set_var("ALOLA_ADMIN_STATE", folder.path()) };
    let state = State::at(folder.path().to_owned()).unwrap();
    (folder, state, one)
}

#[test]
fn the_new_version_goes_on_where_the_old_one_was() {
    let (folder, state, _one) = state();
    let site = folder.path().join("site");
    alola::starter::make(&site).unwrap();
    let old = old(release(NEW, ID, |_| {}));
    let ready = old.updates.get().unwrap().unwrap();
    assert_eq!(ready.version.to_string(), NEW);
    assert_eq!(fs::read(&old.updates.program).unwrap(), b"old");

    let (listener, host) = free_port();
    let message = Message {
        host,
        secret: Secret::new().unwrap(),
        sites: vec![site.to_str().unwrap().into()],
    };
    let swapped = ready.swap().unwrap();
    drop(listener);
    let child = swapped
        .hand_over(&state, &message, Duration::from_secs(60))
        .unwrap();
    assert_eq!(child.is_some(), OS == "linux");
    assert!(!state.taking_over().exists(), "the secret is still there");

    let start = Instant::now();
    let open = loop {
        let (is_fine, start_of_page) = ask(&message, "GET", "/api/start");
        if is_fine {
            break start_of_page["open"].clone();
        }
        assert!(start.elapsed() < Duration::from_secs(30));
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(open["folder"].as_str().unwrap().ends_with("site"), "{open}");
    assert!(ask(&message, "POST", "/api/quit").0);
    if let Some(mut child) = child {
        assert!(child.wait().unwrap().success());
    }
    let said = Command::new(&old.updates.program)
        .arg("--version")
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8(said.stdout).unwrap().trim_end(),
        format!("alola-admin {NEW}")
    );
    // On Windows the new one takes the old one away a moment later.
    let names: Vec<_> = fs::read_dir(old.folder.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| !path.ends_with("alola-admin.old.exe"))
        .collect();
    assert_eq!(names, [old.place]);
}

#[test]
fn a_new_version_that_does_not_start_leaves_the_old_one() {
    let (_folder, state, _one) = state();
    let old = old(release(NEW, ID, |_| {}));
    let swapped = old.updates.get().unwrap().unwrap().swap().unwrap();
    // Something else has the address, so it can't go on there.
    let (_listener, host) = free_port();
    let message = Message {
        host,
        secret: Secret::new().unwrap(),
        sites: Vec::new(),
    };
    let trouble = swapped
        .hand_over(&state, &message, Duration::from_secs(12))
        .unwrap_err();
    assert!(trouble.error.contains("you still have the old one"));
    assert!(!state.taking_over().exists());
    old.is_as_before();
}

#[test]
fn a_message_works_once_and_not_for_long() {
    let folder = TempDir::new().unwrap();
    let state = State::at(folder.path().to_owned()).unwrap();
    let write = |host: &str, ago: u64| {
        let time = alola_admin::state::now() - ago;
        let all = json!({ "time": time, "host": host, "secret": "a".repeat(64), "sites": [] });
        fs::write(state.taking_over(), all.to_string()).unwrap();
    };
    write("127.0.0.1:1234", 0);
    assert!(Message::take(&state).is_some());
    assert!(Message::take(&state).is_none());
    for (host, ago) in [("127.0.0.1:1234", 200), ("0.0.0.0:1234", 0), ("x", 0)] {
        write(host, ago);
        assert!(Message::take(&state).is_none(), "{host}");
        assert!(!state.taking_over().exists());
    }
}

#[test]
fn a_bad_release_changes_nothing() {
    let mut wrong = release(NEW, ID, |_| {});
    wrong.sums = Some(format!("{}  {}\n", "0".repeat(64), archive_name(NEW)));
    let said = old(wrong).refuses();
    assert!(said.contains("SHA256SUMS") && said.contains("nothing has changed"));

    let mut cut = release(NEW, ID, |_| {});
    cut.archive.truncate(60);
    assert!(old(cut).refuses().contains("unpack"));

    // It says another version than it should have.
    let other = release("99.0.0", ID, |_| {});
    assert!(old(other).refuses().contains("doesn't work here"));

    if MAC {
        let other = release(NEW, "org.example.other", |_| {});
        assert!(old(other).refuses().contains("seal"));
        let changed = release(NEW, ID, |app| {
            let file = app.join("Contents/Info.plist");
            let text = fs::read_to_string(&file).unwrap();
            fs::write(file, text.replace("APPL", "BNDL")).unwrap();
        });
        assert!(old(changed).refuses().contains("seal"));
    }
}

#[test]
fn it_never_goes_back() {
    for version in ["0.0.1", "0.0.0"] {
        let release = Release {
            version: version.into(),
            archive: Vec::new(),
            sums: None,
        };
        let old = old(release);
        assert!(old.updates.get().unwrap().is_none(), "{version}");
        old.is_as_before();
    }
}

#[test]
fn what_is_not_its_own_to_change_is_left_alone() {
    let (_folder, state, _one) = state();
    let mut built = old(Nobody);
    assert!(built.updates.is_due(&state));
    let target = built.folder.path().join("target");
    let place = target.join(built.place.file_name().unwrap());
    fs::create_dir(&target).unwrap();
    fs::rename(&built.place, &place).unwrap();
    built.updates.program = places(&target).1;
    let said = built.refuses();
    assert!(said.contains("built from the sources"), "{said}");
    // So there is no use in looking for one.
    assert!(!built.updates.is_due(&state));

    if MAC {
        let mut moved = old(Nobody);
        let hidden = moved.folder.path().join("AppTranslocation");
        fs::create_dir(&hidden).unwrap();
        fs::rename(&moved.place, hidden.join("Alola Admin.app")).unwrap();
        moved.updates.program = places(&hidden).1;
        assert!(moved.refuses().contains("into Applications"));

        let folder = TempDir::new().unwrap();
        let mut bare = old(Nobody);
        bare.updates.program = folder.path().join("alola-admin");
        fs::write(&bare.updates.program, "old").unwrap();
        assert!(bare.updates.get().unwrap_err().hint.contains("Get the app"));
    }
    #[cfg(unix)]
    {
        // Said before anything is fetched. root may write anywhere.
        let old = old(Release {
            version: "99.0.0".into(),
            archive: Vec::new(),
            sums: None,
        });
        set_mode(old.folder.path(), 0o555);
        if fs::write(old.folder.path().join("try"), "").is_err() {
            let said = old.refuses();
            assert!(said.contains("may not change"), "{said}");
        }
        set_mode(old.folder.path(), 0o755);
    }
}

#[test]
fn it_looks_once_a_day_unless_told_not_to() {
    let (_folder, state, _one) = state();
    state.set_app("mode", "dark").unwrap();
    let offline = old(Nobody);
    assert!(offline.updates.look(&state).is_err());
    // A try without the internet counts too, and says nothing.
    assert!(!offline.updates.is_due(&state));
    assert!(offline.updates.to_json(&state)["newest"].is_null());

    let old = old(Release {
        version: "99.0.0".into(),
        archive: Vec::new(),
        sums: None,
    });
    let yesterday = alola_admin::state::now() - 24 * 60 * 60;
    state.set_app("looked", yesterday).unwrap();
    assert!(old.updates.is_due(&state));
    old.updates.look(&state).unwrap();
    let known = old.updates.to_json(&state);
    assert_eq!(known["newest"], "99.0.0");
    assert_eq!(known["notes"], format!("{RELEASES}tag/v99.0.0"));
    assert_eq!(known["looks"], true);
    old.is_as_before();

    state.set_app("looked", yesterday).unwrap();
    state.set_app("looks", false).unwrap();
    assert!(!old.updates.is_due(&state));
    assert_eq!(state.mode(), "dark");
}
