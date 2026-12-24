//! The program itself: how it ends from its page, and what a second start does.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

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
