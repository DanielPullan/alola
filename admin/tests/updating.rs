//! A newer version in the place of the app. The new program is the real one, and what stands
//! for GitHub is made up.

use std::env::consts::{ARCH, EXE_SUFFIX, OS};
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use alola::fetch::{Fetch, RELEASES, Wanted, sha256};
use alola::update::Version;
use alola_admin::api::Servers;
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

fn sign(app: &Path, id: &str) {
    let mut sign = Command::new("codesign");
    sign.args(["--force", "--sign", "-", "--identifier", id]);
    assert!(sign.arg(app).output().unwrap().status.success());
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
        sign(&place, id);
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
        let all = names(self.folder.path());
        assert_eq!(all.len(), 1, "something was left behind: {all:?}");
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
        .filter(|path| !path.ends_with("alola-admin.before-update.exe"))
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
    assert!(said.contains("SHA256SUMS") && said.contains("Nothing has changed"));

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

fn names(folder: &Path) -> Vec<PathBuf> {
    let all = fs::read_dir(folder).unwrap();
    let mut all: Vec<_> = all.map(|entry| entry.unwrap().path()).collect();
    all.sort();
    all
}

#[test]
fn the_old_version_is_never_lost() {
    let (_folder, state, _one) = state();
    let (_listener, host) = free_port();
    let message = Message {
        host,
        secret: Secret::new().unwrap(),
        sites: Vec::new(),
    };
    let release = || release(NEW, ID, |_| {});
    // The new one has gone from its place, as a virus scanner does it.
    let gone = old(release());
    let swapped = gone.updates.get().unwrap().unwrap().swap().unwrap();
    let elsewhere = TempDir::new().unwrap();
    fs::rename(&gone.place, elsewhere.path().join("new")).unwrap();
    swapped
        .hand_over(&state, &message, Duration::from_secs(5))
        .unwrap_err();
    gone.is_as_before();

    // Nothing can be renamed any more. root always can.
    #[cfg(unix)]
    {
        let stuck = old(release());
        let swapped = stuck.updates.get().unwrap().unwrap().swap().unwrap();
        set_mode(stuck.folder.path(), 0o555);
        let can_write = fs::write(stuck.folder.path().join("try"), "").is_ok();
        let trouble = swapped
            .hand_over(&state, &message, Duration::from_secs(5))
            .unwrap_err();
        set_mode(stuck.folder.path(), 0o755);
        if !can_write {
            let ending = if MAC {
                "before-update.app"
            } else {
                "before-update"
            };
            let left = stuck.place.with_extension(ending);
            let program = match MAC {
                true => left.join("Contents/MacOS/alola-admin"),
                false => left.clone(),
            };
            assert_eq!(fs::read(program).unwrap(), b"old");
            assert!(trouble.error.contains(&*alola::shown_path(&left)));
            // So that it stays the one that it is.
            assert!(stuck.updates.get().is_err());
        }
    }
}

#[test]
fn what_an_update_has_left_goes() {
    let (_folder, _state, _one) = state();
    let mut old = old(Nobody);
    let folder = old.folder.path();
    let folder_of = |name: &str, hours: u64| {
        let path = folder.join(name);
        fs::create_dir(&path).unwrap();
        fs::write(path.join("1"), "").unwrap();
        // Windows gives no folder another time that easily.
        #[cfg(unix)]
        {
            let time = std::time::SystemTime::now() - Duration::from_secs(hours * 60 * 60);
            fs::File::open(&path).unwrap().set_modified(time).unwrap();
        }
        let _ = hours;
        path
    };
    let (dead, alive) = (
        folder_of(".alola-new-1-0", 2),
        folder_of(".alola-new-2-0", 0),
    );
    let other = folder_of("other", 2);
    let ending = match OS {
        "macos" => "before-update.app",
        "windows" => "before-update.exe",
        _ => "before-update",
    };
    let left = old.place.with_extension(ending);
    fs::write(&left, "").unwrap();
    // Not while something else is in its place, as this may be the only good one.
    old.updates.clear();
    assert!(dead.exists() && left.exists());
    make(old.folder.path(), ID);
    old.updates.version = Version::read(NEW).unwrap();
    old.updates.clear();
    assert_eq!(dead.exists(), cfg!(windows));
    assert!(alive.exists() && other.exists() && old.place.exists() && !left.exists());
}

/// Takes its time when it is told to.
struct Slow(Release, Arc<AtomicU64>);

impl Fetch for Slow {
    fn get(&self, wanted: &[Wanted], folder: &Path) -> Result<()> {
        self.0.get(wanted, folder)
    }

    fn leads_to(&self, url: &str) -> Result<String> {
        std::thread::sleep(Duration::from_millis(self.1.load(Ordering::SeqCst)));
        self.0.leads_to(url)
    }
}

fn send(message: &Message, path: &str) -> TcpStream {
    let mut stream = TcpStream::connect(&message.host).unwrap();
    write!(
        stream,
        "POST {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nX-Alola-Admin: {}\r\nContent-Length: 2\r\n\r\n{{}}",
        message.host,
        message.secret.text()
    )
    .unwrap();
    stream
}

#[test]
fn the_swap_waits_for_nothing_long_and_needs_nobody_who_listens() {
    let (_folder, state, _one) = state();
    let slow = Arc::new(AtomicU64::new(0));
    let old = old(Slow(release(NEW, ID, |_| {}), slow.clone()));
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let servers = Servers::with(state, old.updates, None);
    let servers = runtime.block_on(servers).unwrap();
    let app = servers.app.clone();
    runtime.spawn(servers.run());
    let page = Message {
        host: app.guard.host.clone(),
        secret: app.guard.secret.clone(),
        sites: Vec::new(),
    };
    let program = places(old.folder.path()).1;
    // Another window asks for the same, or the app is at something else that takes long.
    for path in ["/api/update", "/api/update/look"] {
        slow.store(0, Ordering::SeqCst);
        assert!(ask(&page, "POST", "/api/update").0);
        slow.store(5000, Ordering::SeqCst);
        let mut other = send(&page, path);
        std::thread::sleep(Duration::from_millis(300));
        let start = Instant::now();
        let (is_fine, said) = ask(&page, "POST", "/api/update/go");
        assert!(!is_fine && said["code"] == "busy", "{path}: {said}");
        assert!(start.elapsed() < Duration::from_secs(4));
        assert!(ask(&page, "GET", "/api/start").0, "{path}: it is closed");
        assert_eq!(fs::read(&program).unwrap(), b"old");
        other.read_to_string(&mut String::new()).unwrap();
    }
    // The page goes away while it asks.
    slow.store(1000, Ordering::SeqCst);
    let other = send(&page, "/api/update/look");
    std::thread::sleep(Duration::from_millis(300));
    let go = send(&page, "/api/update/go");
    std::thread::sleep(Duration::from_millis(200));
    drop(go);
    let told = async { tokio::time::timeout(Duration::from_secs(8), app.told_to_end()).await };
    assert!(runtime.block_on(told).is_ok(), "nobody was told");
    assert_ne!(fs::read(&program).unwrap(), b"old");
    drop(other);
}

/// Says its version, takes the address and answers nothing. With another name, it is what
/// starts the program and shows for ever that this has stopped.
#[cfg(target_os = "macos")]
const HANGS: &str = r#"
#include <arpa/inet.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>
int main(int n, char **v) {
  if (n > 1 && !strcmp(v[1], "--version")) { puts("alola-admin VERSION"); return 0; }
  alarm(90);
  char path[2000], text[4000] = {0};
  if (strstr(v[0], "/alola-admin")) {
    snprintf(path, sizeof path, "%s/taking-over.json", getenv("ALOLA_ADMIN_STATE"));
    FILE *file = fopen(path, "r");
    if (!file) return 3;
    fread(text, 1, sizeof text - 1, file);
    struct sockaddr_in at = {0};
    at.sin_family = AF_INET;
    at.sin_port = htons(atoi(strstr(text, "127.0.0.1:") + 10));
    at.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    int s = socket(AF_INET, SOCK_STREAM, 0);
    if (bind(s, (void *)&at, sizeof at) || listen(s, 5)) return 4;
  }
  snprintf(path, sizeof path, "%s/process", getenv("ALOLA_ADMIN_STATE"));
  FILE *file = fopen(path, "w");
  fprintf(file, "%d", getpid());
  fclose(file);
  pause();
}
"#;

#[cfg(target_os = "macos")]
#[test]
fn a_new_version_that_hangs_is_ended() {
    // The first is given up after its time, and the second because its program isn't there.
    for (is_alone, patience) in [(false, 6), (true, 50)] {
        let (folder, state, _one) = state();
        let (code, made) = (folder.path().join("a.c"), folder.path().join("a"));
        fs::write(&code, HANGS.replace("VERSION", NEW)).unwrap();
        let clang = Command::new("clang")
            .arg("-o")
            .arg(&made)
            .arg(&code)
            .status();
        assert!(clang.unwrap().success());
        let old = old(release(NEW, ID, |app| {
            fs::copy(&made, app.join("Contents/MacOS/alola-admin")).unwrap();
            if is_alone {
                fs::copy(&made, app.join("Contents/MacOS/starter")).unwrap();
                let file = app.join("Contents/Info.plist");
                let about = fs::read_to_string(&file).unwrap();
                fs::write(file, about.replace(">alola-admin<", ">starter<")).unwrap();
            }
            sign(app, ID);
        }));
        let swapped = old.updates.get().unwrap().unwrap().swap().unwrap();
        let (listener, host) = free_port();
        drop(listener);
        let message = Message {
            host,
            secret: Secret::new().unwrap(),
            sites: Vec::new(),
        };
        let start = Instant::now();
        swapped
            .hand_over(&state, &message, Duration::from_secs(patience))
            .unwrap_err();
        assert!(start.elapsed() < Duration::from_secs(30));
        old.is_as_before();
        let process = fs::read_to_string(folder.path().join("process")).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        let there = Command::new("ps").args(["-p", &process]).output().unwrap();
        assert!(!there.status.success(), "{process} still runs");
        TcpListener::bind(&message.host).unwrap();
    }
}
