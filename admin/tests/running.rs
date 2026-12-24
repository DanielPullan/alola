//! The program itself: how it ends from its page, and what a second start does.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use alola_admin::guard::Secret;
use alola_admin::running;
use serde_json::Value;

struct Program {
    child: Child,
    /// Such as `127.0.0.1:1234`.
    host: String,
    secret: String,
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn command(state: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_alola-admin"));
    command.arg("--no-browser").env("ALOLA_ADMIN_STATE", state);
    command.stdin(Stdio::null()).stdout(Stdio::piped());
    command
}

fn start(state: &Path) -> Program {
    let mut child = command(state).spawn().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let line = lines.find_map(|line| {
        let line = line.unwrap();
        line.trim().strip_prefix("http://").map(str::to_owned)
    });
    let line = line.expect("no address");
    let (host, secret) = line.split_once("/#").unwrap();
    Program {
        child,
        host: host.to_owned(),
        secret: secret.to_owned(),
    }
}

/// The first line of the answer, and the rest.
fn ask(host: &str, method: &str, path: &str, header: (&str, &str), body: &str) -> (String, String) {
    let mut stream = TcpStream::connect(host).unwrap();
    let (name, value) = header;
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n{name}: {value}\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut all = String::new();
    stream.read_to_string(&mut all).unwrap();
    let (first, rest) = all.split_once("\r\n").unwrap();
    (first.to_owned(), rest.to_owned())
}

fn ends_well(program: &mut Program) {
    let start = Instant::now();
    loop {
        if let Some(status) = program.child.try_wait().unwrap() {
            assert!(status.success(), "{status}");
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "it goes on");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_page_can_end_the_program() {
    let state = tempfile::tempdir().unwrap();
    let mut program = start(state.path());
    let file = state.path().join("running.json");
    assert!(file.exists());
    let (refused, _) = ask(
        &program.host,
        "POST",
        "/api/quit",
        ("X-Alola-Admin", "x"),
        "{}",
    );
    assert!(refused.contains(" 403 "), "{refused}");
    assert!(program.child.try_wait().unwrap().is_none());
    let secret = program.secret.clone();
    let (first, _) = ask(
        &program.host,
        "POST",
        "/api/quit",
        ("X-Alola-Admin", &secret),
        "{}",
    );
    assert!(first.contains(" 200 "), "{first}");
    ends_well(&mut program);
    assert!(!file.exists());
}

#[test]
fn a_second_start_leads_to_the_page_of_the_first() {
    let state = tempfile::tempdir().unwrap();
    let program = start(state.path());
    let file = state.path().join("running.json");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    let said = fs::read_to_string(&file).unwrap();
    assert!(
        !said.contains(&program.secret),
        "the secret of the app is in it"
    );

    let second = command(state.path()).output().unwrap();
    assert!(second.status.success());
    let text = String::from_utf8(second.stdout).unwrap();
    let address = text
        .split_whitespace()
        .find(|word| word.starts_with("http://"));
    let address = address.unwrap_or_else(|| panic!("no address: {text}"));
    let code = address
        .strip_prefix(&format!("http://{}/#once-", program.host))
        .unwrap_or_else(|| panic!("{address} isn't an address that works once"));
    let (first, rest) = ask(&program.host, "POST", "/code", ("X-Alola-Code", code), "");
    assert!(
        first.contains(" 200 ") && rest.ends_with(&program.secret),
        "{first}"
    );
    // The file still is the first one's.
    assert_eq!(fs::read_to_string(&file).unwrap(), said);

    // Nobody gets an address without knowing the key in the file.
    for proof in ["", "x", &"0".repeat(64)] {
        let (first, _) = ask(
            &program.host,
            "POST",
            "/again?n=1",
            ("X-Alola-Again", proof),
            "",
        );
        assert!(first.contains(" 403 "), "{first}");
    }
}

/// A program of another version, with the calls that every version has. It says who asked it to
/// end, and lets go of its address if it isn't publishing.
fn other_version(
    state: &Path,
    version: &'static str,
    is_publishing: bool,
) -> (String, Secret, std::thread::JoinHandle<bool>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let host = listener.local_addr().unwrap().to_string();
    let (key, secret) = (Secret::new().unwrap(), Secret::new().unwrap());
    let site = state.join("site");
    fs::create_dir_all(site.join("content")).unwrap();
    fs::create_dir_all(site.join("themes/plain")).unwrap();
    fs::write(site.join("themes/plain/index.twig"), "{{ content }}").unwrap();
    fs::create_dir_all(site.join("config")).unwrap();
    fs::write(site.join("config/config.yml"), "theme: plain\n").unwrap();
    fs::write(site.join("content/index.md"), "Hello").unwrap();
    let all = serde_json::json!({ "host": host, "process": 1, "key": key.text() });
    fs::write(state.join("running.json"), all.to_string()).unwrap();
    let (its, own) = (host.clone(), secret.clone());
    let answers = std::thread::spawn(move || {
        let mut is_asked = false;
        // It ends by itself if nobody comes any more.
        listener.set_nonblocking(true).unwrap();
        let (mut heard, mut patience) = (Instant::now(), Duration::from_secs(20));
        while heard.elapsed() < patience {
            let Ok((mut stream, _)) = listener.accept() else {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            };
            (heard, patience) = (Instant::now(), Duration::from_secs(2));
            stream.set_nonblocking(false).unwrap();
            let mut bytes = [0; 4096];
            let read = stream.read(&mut bytes).unwrap();
            let text = String::from_utf8_lossy(&bytes[..read]).into_owned();
            let is_let_in = text.contains(own.text());
            let (mut status, mut proof) = ("200 OK", String::new());
            let answer = if let Some(rest) = text.strip_prefix("POST /again?n=") {
                let number = rest.split_whitespace().next().unwrap();
                proof = running::sign(&key, &its, number);
                format!("http://{its}/#once-code")
            } else if text.starts_with("POST /code ") && text.contains("x-alola-code: code\r\n") {
                own.text().to_owned()
            } else if text.starts_with("GET /api/start ") && is_let_in {
                let open = serde_json::json!({ "id": "x", "folder": site });
                serde_json::json!({ "version": version, "open": open }).to_string()
            } else if text.starts_with("POST /api/quit ") && is_let_in {
                assert!(text.ends_with(r#"{"stop":false}"#), "{text}");
                is_asked = true;
                if is_publishing {
                    status = "409 Conflict";
                }
                "{}".to_owned()
            } else {
                panic!("it was asked for something else: {text}");
            };
            let length = answer.len();
            write!(stream, "HTTP/1.1 {status}\r\nx-alola-again: {proof}\r\nContent-Length: {length}\r\n\r\n{answer}").unwrap();
            if is_asked && !is_publishing {
                break;
            }
        }
        is_asked
    });
    (host, secret, answers)
}

#[test]
fn a_newer_version_goes_on_in_the_place_of_an_older_one() {
    let state = tempfile::tempdir().unwrap();
    let (host, secret, older) = other_version(state.path(), "0.4.0", false);
    let program = start(state.path());
    assert!(older.join().unwrap());
    // So the pages that are open go on working.
    assert_eq!((&program.host, &*program.secret), (&host, secret.text()));
    let secret = ("X-Alola-Admin", &*program.secret);
    let (first, rest) = ask(&host, "GET", "/api/start", secret, "");
    assert!(first.contains(" 200 "), "{first}");
    let page: Value = serde_json::from_str(rest.split_once("\r\n\r\n").unwrap().1).unwrap();
    assert_eq!(page["version"], env!("CARGO_PKG_VERSION"));
    let folder = page["open"]["folder"].as_str().unwrap();
    assert!(folder.ends_with("site"), "{folder}");
}

#[test]
fn it_leaves_alone_what_is_newer_or_publishes() {
    for (version, is_publishing, is_asked) in [
        (env!("CARGO_PKG_VERSION"), false, false),
        ("99.0.0", false, false),
        ("0.4.0", true, true),
    ] {
        let state = tempfile::tempdir().unwrap();
        let (host, _, other) = other_version(state.path(), version, is_publishing);
        let second = command(state.path()).output().unwrap();
        assert!(second.status.success());
        let text = String::from_utf8(second.stdout).unwrap();
        assert!(text.contains(&format!("http://{host}/#once-")), "{text}");
        assert_eq!(other.join().unwrap(), is_asked, "{version}");
    }
}

#[test]
fn a_file_that_was_left_behind_stops_nobody() {
    let state = tempfile::tempdir().unwrap();
    let mut program = start(state.path());
    let file = state.path().join("running.json");
    let said = fs::read_to_string(&file).unwrap();
    program.child.kill().unwrap();
    program.child.wait().unwrap();
    assert!(file.exists(), "it had no time to take it away");
    drop(start(state.path()));
    assert_ne!(fs::read_to_string(&file).unwrap(), said);

    // Another program listens there now. It answers, but can't prove anything, and is told
    // nothing of use.
    let other = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut left: Value = serde_json::from_str(&said).unwrap();
    left["host"] = other.local_addr().unwrap().to_string().into();
    let key = left["key"].as_str().unwrap().to_owned();
    fs::write(&file, left.to_string()).unwrap();
    let heard = std::thread::spawn(move || {
        let (mut stream, _) = other.accept().unwrap();
        let mut bytes = [0; 2048];
        let read = stream.read(&mut bytes).unwrap();
        let answer = "http://127.0.0.1:1/#once-x";
        let length = answer.len();
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\n\r\n{answer}"
        );
        String::from_utf8_lossy(&bytes[..read]).into_owned()
    });
    let program = start(state.path());
    assert!(program.secret.len() == 64);
    assert!(!heard.join().unwrap().contains(&key));

    // Nor does a file with something else in it.
    drop(program);
    for text in ["", "{}", "[1]", r#"{"host":"example.com:80","key":"x"}"#] {
        fs::write(&file, text).unwrap();
        drop(start(state.path()));
    }
}
