//! The command line, with a real process and a real socket.
#![cfg(unix)]

mod support;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use support::{folder, write};

/// Work for a page that takes a while, and ends with an error at last.
const SLOW: &str = "{% for a in 1..99999 %}{% for b in 1..99999 %}{% endfor %}{% endfor %}";

fn alola(dir: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_alola"));
    command.current_dir(dir).args(args);
    command.stdin(Stdio::null());
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    command
}

/// Stops the server also if the test fails.
struct Server {
    child: Child,
    address: String,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Server {
    fn start(dir: &Path, args: &[&str]) -> Server {
        Server::of(alola(dir, args))
    }

    fn of(mut command: Command) -> Server {
        let mut child = command.spawn().unwrap();
        let mut line = String::new();
        let stdout = child.stdout.as_mut().unwrap();
        BufReader::new(stdout).read_line(&mut line).unwrap();
        let address = line.trim().rsplit_once("http://").unwrap().1;
        let address = address.trim_end_matches('/').to_owned();
        Server { child, address }
    }

    /// Its log, line by line.
    fn log(&mut self) -> Receiver<String> {
        let stderr = BufReader::new(self.child.stderr.take().unwrap());
        let (lines, log) = channel();
        std::thread::spawn(move || {
            for line in stderr.lines().map_while(Result::ok) {
                let _ = lines.send(line);
            }
        });
        log
    }

    fn send(&self, request: &str) -> TcpStream {
        let mut stream = TcpStream::connect(&self.address).unwrap();
        let limit = Some(Duration::from_secs(60));
        stream.set_read_timeout(limit).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        stream
    }

    fn signal(&self, name: &str) {
        let id = self.child.id().to_string();
        let sent = Command::new("kill").args([name, &id]).status().unwrap();
        assert!(sent.success());
    }

    /// Whether it ended well, and what it wrote to stderr.
    fn end(mut self) -> (bool, String) {
        let mut log = String::new();
        let mut stderr = self.child.stderr.take().unwrap();
        stderr.read_to_string(&mut log).unwrap();
        (self.child.wait().unwrap().success(), log)
    }
}

fn read_all(mut stream: TcpStream) -> String {
    let mut text = Vec::new();
    // The end may be a reset, if the server didn't read everything.
    let _ = stream.read_to_end(&mut text);
    String::from_utf8_lossy(&text).into_owned()
}

fn error_of(output: Output) -> String {
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    String::from_utf8(output.stderr).unwrap()
}

#[test]
fn it_serves_and_stops() {
    let root = folder(&[
        ("config/config.yml", "odd_setting: 1"),
        ("themes/default/slow.twig", SLOW),
        ("content/slow.md", "---\nTemplate: slow\n---\n"),
        ("content/bad.md", "---\na: [\n---\n"),
    ]);
    for (signal, args) in [
        ("-TERM", vec!["serve", "--listen", "127.0.0.1:0"]),
        (
            "-INT",
            vec!["serve", "--root", "", "--listen", "127.0.0.1:0"],
        ),
    ] {
        let server = Server::start(root.path(), &args);
        let page = read_all(server.send("GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"));
        assert!(page.starts_with("HTTP/1.1 200 OK\r\n"), "{page}");
        assert!(page.ends_with("<p>Welcome</p>"), "{page}");
        let head = read_all(server.send("HEAD / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"));
        assert!(head.contains("content-length: 14\r\n"), "{head}");
        assert!(head.ends_with("\r\n\r\n"), "{head}");

        // The server neither waits for this body nor reads it all.
        let begun = "GET / HTTP/1.1\r\nHost: x\r\nContent-Length: 9999999999\r\n\r\nabc";
        let page = read_all(server.send(begun));
        assert!(page.ends_with("<p>Welcome</p>"), "{page}");

        let get = |url| format!("GET {url} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
        read_all(server.send(&get("/bad?a=1")));

        // More than can be made at once, so most still wait for their turn
        // when the first is done.
        let cpus = std::thread::available_parallelism().unwrap().get();
        let count = cpus.max(2) * 2;
        let mut slow: Vec<TcpStream> = (0..count).map(|_| server.send(&get("/slow"))).collect();
        // This request never ends.
        let unfinished = (signal == "-TERM").then(|| server.send("GET / HTTP/1.1\r\nHo"));
        read_all(slow.remove(0));
        let start = Instant::now();
        server.signal(signal);
        for slow in slow {
            let page = read_all(slow);
            assert!(page.starts_with("HTTP/1.1 500 "), "{page}");
            assert!(page.ends_with("</html>\n"), "{page}");
        }
        let address = server.address.clone();
        let (is_success, log) = server.end();
        assert!(is_success, "{log}");
        assert!(start.elapsed() < Duration::from_secs(20));
        assert!(TcpStream::connect(address).is_err());

        let lines: Vec<&str> = log.lines().collect();
        let count = |start: &str| lines.iter().filter(|l| l.starts_with(start)).count();
        assert_eq!(count("warning: "), 2, "{log}");
        assert!(log.contains("odd_setting"), "{log}");
        assert_eq!(count("/bad: error 500: content/bad.md:2"), 1, "{log}");
        assert_eq!(count("/slow: error 500: "), cpus.max(2) * 2, "{log}");
        let cut_off = usize::from(unfinished.is_some());
        assert_eq!(count("stopping: "), cut_off, "{log}");
        assert_eq!(count("/: "), 0, "{log}");
    }
}

/// The next line of the log with `part` in it.
fn wait_for_line(log: &Receiver<String>, part: &str) -> String {
    loop {
        let line = log.recv_timeout(Duration::from_secs(30));
        let line = line.unwrap_or_else(|e| panic!("no {part} in the log: {e}"));
        if line.contains(part) {
            return line;
        }
    }
}

#[test]
fn it_shows_changes_and_logs_them() {
    let root = folder(&[("config/config.yml", "odd_setting: 1")]);
    let args = ["serve", "--listen", "127.0.0.1:0"];
    let mut server = Server::start(root.path(), &args);
    let log = server.log();
    wait_for_line(&log, "odd_setting");
    let get = "GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n";

    write(root.path(), "content/new.md", "New");
    let line = wait_for_line(&log, "pages: 2");
    assert!(line.starts_with("reload: "), "{line}");

    // The old warning isn't logged again.
    write(
        root.path(),
        "themes/default/index.twig",
        "{{ a matches 'x' }}",
    );
    let line = wait_for_line(&log, "warning: ");
    assert!(line.contains("index.twig:1:"), "{line}");
    wait_for_line(&log, "stays in use");
    assert!(read_all(server.send(get)).ends_with("<p>Welcome</p>"));

    write(root.path(), "config/config.yml", "a: [");
    let line = wait_for_line(&log, "config.yml:1");
    assert!(line.starts_with("reload: failed"), "{line}");
    assert!(line.contains("which files are private"), "{line}");
    assert!(read_all(server.send(get)).ends_with("<p>Welcome</p>"));
}

/// Visitors must not be able to make the server miss an edit.
#[test]
fn a_reload_which_fails_for_a_while_is_tried_again() {
    let root = folder(&[("content/new.md", "Old")]);
    let mut command = Command::new("sh");
    let run = "ulimit -n 100 && exec \"$0\" serve --listen 127.0.0.1:0";
    command.args(["-c", run, env!("CARGO_BIN_EXE_alola")]);
    command.current_dir(root.path()).stdin(Stdio::null());
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut server = Server::of(command);
    let log = server.log();
    let idle: Vec<TcpStream> = (0..120)
        .map(|_| TcpStream::connect(&server.address).unwrap())
        .collect();
    // The server takes them all in before it can't open the page.
    std::thread::sleep(Duration::from_secs(1));
    write(root.path(), "content/new.md", "Edited");
    let line = wait_for_line(&log, "Too many open files");
    // Several more tries say nothing new.
    std::thread::sleep(Duration::from_secs(4));
    let more: Vec<String> = log.try_iter().collect();
    assert!(!more.contains(&line), "{line} {more:?}");
    drop(idle);
    wait_for_line(&log, "reload: done");
    let get = "GET /new HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n";
    let page = read_all(server.send(get));
    assert!(page.ends_with("<p>Edited</p>"), "{page}");
}

/// So many pages take a while to read.
#[test]
fn a_reload_holds_up_neither_requests_nor_the_stop() {
    let root = folder(&[]);
    for n in 0..20_000 {
        let page = "---\nTitle: One of many\nDate: 2020-01-01\n---\nx";
        write(root.path(), &format!("later/{n}.md"), page);
    }
    let mut server = Server::start(root.path(), &["serve", "--listen", "127.0.0.1:0"]);
    let log = server.log();
    let content = root.path().join("content");
    std::fs::rename(root.path().join("later"), content.join("more")).unwrap();
    let get = "GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n";
    let mut answers = 0;
    let line = loop {
        let start = Instant::now();
        assert!(read_all(server.send(get)).ends_with("<p>Welcome</p>"));
        assert!(start.elapsed() < Duration::from_secs(5));
        answers += 1;
        let mut lines = log.try_iter();
        if let Some(line) = lines.find(|line| line.contains("pages: 200")) {
            break line;
        }
        assert!(answers < 1_000_000, "it was never read again");
    };
    // The reload alone takes as long as many answers.
    assert!(answers > 50, "{answers}: {line}");
    // The next one has begun by then, or is about to.
    write(root.path(), "content/index.md", "Changed");
    std::thread::sleep(Duration::from_millis(400));
    let start = Instant::now();
    server.signal("-TERM");
    assert!(server.child.wait().unwrap().success());
    assert!(start.elapsed() < Duration::from_secs(4));
}

/// Then the pipe fills up. No request may wait for it.
#[test]
fn it_works_while_nobody_reads_its_log() {
    let root = folder(&[
        ("content/404.md", "---\na: [\n---\n"),
        ("assets/a.txt", "asset"),
    ]);
    let mut server = Server::start(root.path(), &["serve", "--listen", "127.0.0.1:0"]);
    let answer = |url: &str| {
        let get = format!("GET {url} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
        let stream = server.send(&get);
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        read_all(stream)
    };
    let long = format!("/{}", "a".repeat(7000));
    for n in 0..1000 {
        let page = answer(&long);
        assert!(page.starts_with("HTTP/1.1 500 "), "request {n}: {page}");
    }
    assert!(answer("/").ends_with("<p>Welcome</p>"));
    assert!(answer("/assets/a.txt").ends_with("asset"));
    server.signal("-TERM");
    let start = Instant::now();
    while server.child.try_wait().unwrap().is_none() {
        assert!(start.elapsed() < Duration::from_secs(8), "it still runs");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(server.child.wait().unwrap().success());
}

#[test]
fn the_help_says_that_it_needs_a_proxy() {
    let output = alola(Path::new("."), &["serve", "--help"])
        .output()
        .unwrap();
    let help = String::from_utf8(output.stdout).unwrap();
    assert!(help.contains("proxy such as nginx or Caddy"), "{help}");
}

#[test]
fn a_site_which_cannot_load_is_an_error() {
    let root = tempfile::tempdir().unwrap();
    let output = alola(root.path(), &["serve", "--listen", "127.0.0.1:0"]).output();
    let error = error_of(output.unwrap());
    assert!(error.contains("has no site"), "{error}");
}

#[test]
fn a_missing_site_folder_is_named() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "file", "a");
    for (root, part) in [("nowhere", "there is no folder"), ("file", "not a folder")] {
        let args = ["serve", "--root", root, "--listen", "127.0.0.1:0"];
        let error = error_of(alola(dir.path(), &args).output().unwrap());
        for part in [root, part, "--root"] {
            assert!(error.contains(part), "no {part} in {error}");
        }
        assert!(!error.contains("themes"), "{error}");
    }
}

#[test]
fn a_folder_without_root_gets_a_hint() {
    let stderr = |args: &[&str]| {
        let output = alola(Path::new("."), args).output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        String::from_utf8(output.stderr).unwrap()
    };
    let error = stderr(&["serve", "my site"]);
    assert!(error.contains("--root 'my site'"), "{error}");
    // A shell has to read the pasted words as the same folder.
    for name in ["Ann's site", "$HOME `a` \\ \"b\" & c;*", "'"] {
        let error = stderr(&["serve", name]);
        let (_, pasted) = error.split_once("use --root ").unwrap();
        let pasted = pasted.lines().next().unwrap();
        let echo = format!("printf %s {pasted}");
        let output = Command::new("sh").args(["-c", &echo]).output().unwrap();
        assert_eq!(String::from_utf8(output.stdout).unwrap(), name, "{error}");
    }
    let error = stderr(&["serve", "--rot", "a"]);
    assert!(!error.contains("--root '"), "{error}");
}

#[test]
fn a_port_in_use_is_an_error() {
    let taken = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = taken.local_addr().unwrap().to_string();
    let root = folder(&[]);
    let output = alola(root.path(), &["serve", "--listen", &address]).output();
    let error = error_of(output.unwrap());
    for part in [&*address, "another program", "--listen"] {
        assert!(error.contains(part), "no {part} in {error}");
    }
}

/// A web server follows it too, and Alola doesn't.
#[test]
fn an_htaccess_above_the_site_is_named_by_the_server() {
    let place = folder(&[
        (".htaccess", "Deny from all"),
        ("pico/content/index.md", "Welcome"),
        ("pico/themes/default/index.twig", "{{ content }}"),
    ]);
    let root = place.path().join("pico");
    let mut server = Server::start(&root, &["serve", "--root", "", "--listen", "127.0.0.1:0"]);
    let line = wait_for_line(&server.log(), "above the site");
    let file = place.path().canonicalize().unwrap().join(".htaccess");
    assert!(line.contains(&file.display().to_string()), "{line}");
}
