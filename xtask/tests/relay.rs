//! The way into the container, with other programs in its place.

use std::fs;
use std::path::Path;

use xtask::pico::{Answer, HttpPico, PicoPages, Versions};
use xtask::relay::Relay;

fn ask(program: &str) -> anyhow::Result<Answer> {
    let relay = Relay::start(&["sh", "-c", program])?;
    HttpPico::new(relay.addr(), Versions::default())?.page("t", "/caf%C3%A9?a=1")
}

#[test]
fn hands_on_the_request_and_the_answer() {
    let answer = ask(
        r#"printf 'HTTP/1.1 404 Not Found\r\nX-Corpus: page\r\nConnection: close\r\n\r\n'; cat"#,
    )
    .unwrap();
    assert_eq!(answer.status, 404);
    let request = answer.body.to_lowercase();
    assert!(
        request.starts_with("get /caf%c3%a9?a=1 http/1.1\r\n"),
        "{request}"
    );
    assert!(request.contains("\r\nx-corpus-theme: t\r\n"), "{request}");
    assert!(request.ends_with("\r\n\r\n"), "{request}");
}

#[test]
fn a_large_page_arrives_whole() {
    let answer = ask(
        r#"cat >/dev/null; printf 'HTTP/1.1 200 OK\r\nX-Corpus: page\r\nConnection: close\r\n\r\n'
           i=0; while [ $i -lt 20000 ]; do echo 0123456789; i=$((i+1)); done"#,
    )
    .unwrap();
    assert_eq!(answer.body.len(), 220_000);
}

/// If PHP is gone, nothing answers. That is no empty page.
#[test]
fn no_answer_is_an_error() {
    assert!(ask("cat >/dev/null").is_err());
    assert!(ask("exit 1").is_err());
}

/// What keeps the themes locked up. README.md says why.
#[test]
fn the_container_stays_locked_up() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../corpus/docker-compose.yml");
    let text = fs::read_to_string(file).unwrap();
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    for line in [
        "network_mode: none",
        "read_only: true",
        "user: \"65534:65534\"",
        "cap_drop: [ALL]",
        "security_opt: [\"no-new-privileges:true\", \"seccomp=builtin\"]",
    ] {
        let count = lines.iter().filter(|&&l| l == line).count();
        // There is one container. Another one would need all of them too.
        assert_eq!(count, 1, "{line}");
    }
    for word in [
        "ports:",
        "networks:",
        "privileged",
        "cap_add",
        "docker.sock",
    ] {
        assert!(!text.contains(word), "{word}");
    }
    let mounts = lines.iter().filter(|line| line.contains("type: bind"));
    assert!(mounts.clone().count() > 0);
    assert!(mounts.clone().all(|line| line.contains("read_only: true")));
}
