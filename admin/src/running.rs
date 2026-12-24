//! What a second start of the program finds: a file that says where the first one is. So it
//! shows the page of that one instead of starting another beside it.
//!
//! The file is in the app's own folder, and only the person can read it. It has a key that
//! is only for this. Neither side ever says the key: each shows that it knows it, by signing
//! a number that the second start has just made up. A program that listens there after the
//! first one has ended learns nothing from that.
//!
//! If the first one is an older version, the second takes its place: it gets the secret the
//! way the page does, asks the first one to end, and goes on at the same address.

use std::fs;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use alola::update::Version;
use serde_json::{Value, json};

use crate::files::write_private;
use crate::guard::Secret;
use crate::state::{State, site_id};
use crate::trouble::Trouble;
use crate::updating::Message;

/// Has the proof of a second start.
pub const HEADER: &str = "x-alola-again";

/// Both ends are on this computer.
const PATIENCE: Duration = Duration::from_secs(3);

/// How long a program that was asked to end may still answer.
const LAST_WORK: Duration = Duration::from_secs(10);

/// An answer is an address or a short sentence.
const LARGEST: u64 = 64 * 1024;

/// The file of this program, which goes when it ends.
#[derive(Debug)]
pub struct Running {
    file: PathBuf,
    text: String,
}

impl Running {
    pub fn say(state: &State, host: &str, key: &Secret) -> io::Result<Running> {
        let all = json!({ "host": host, "process": std::process::id(), "key": key.text() });
        let (file, text) = (state.running(), all.to_string());
        write_private(&file, text.as_bytes())?;
        Ok(Running { file, text })
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // Another program can have put its own there.
        if fs::read_to_string(&self.file).is_ok_and(|text| text == self.text) {
            let _ = fs::remove_file(&self.file);
        }
    }
}

/// What each side signs, so that neither can send back what it has heard.
fn words(side: &str, number: &str) -> String {
    format!("{side}\n{number}")
}

/// Whether a second start has shown that it knows the key.
pub fn is_shown(key: &Secret, host: &str, number: &str, given: &str) -> bool {
    let wanted = Secret::known(&key.proof(host, &words("second", number)));
    Secret::known(number).is_some() && wanted.is_some_and(|wanted| wanted.is(given))
}

/// What the first one answers to that, to show that it is the one.
pub fn sign(key: &Secret, host: &str, number: &str) -> String {
    key.proof(host, &words("first", number))
}

/// The address of the page of the program that is running already, if there is one. That
/// opens the folder first, if there is one.
pub fn ask(state: &State, folder: Option<&str>) -> Result<Option<String>, Trouble> {
    let Some((host, key)) = find(state) else {
        return Ok(None);
    };
    let number = Secret::new()?;
    let proof = key.proof(&host.to_string(), &words("second", number.text()));
    let head = format!(
        "POST /again?n={} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n{HEADER}: {proof}\r\n",
        number.text()
    );
    let Ok(answer) = send(host, &head, folder.unwrap_or("")) else {
        return Ok(None);
    };
    let Some((head, body)) = answer.split_once("\r\n\r\n") else {
        return Ok(None);
    };
    let own = sign(&key, &host.to_string(), number.text());
    let is_first = head.lines().any(|line| {
        let (name, value) = line.split_once(':').unwrap_or((line, ""));
        name.eq_ignore_ascii_case(HEADER) && value.trim() == own
    });
    if !is_first {
        return Ok(None);
    }
    if !head.starts_with("HTTP/1.1 200 ") {
        let trouble: Value = serde_json::from_str(body).unwrap_or_default();
        let text = |name: &str| trouble[name].as_str().unwrap_or_default();
        return Err(Trouble::new(500, text("error"), text("hint")));
    }
    let begins = format!("http://{host}/#once-");
    Ok(body.starts_with(&begins).then(|| body.to_owned()))
}

/// Ends the program that gave this address, if it is older than `own`, and returns what is
/// needed to go on in its place. The address is used up by that. Every version since the first
/// one has these calls.
pub fn take_over(state: &State, address: &str, own: Version) -> Option<Message> {
    let (host, code) = address.strip_prefix("http://")?.split_once("/#once-")?;
    let place = self::address(host)?;
    let secret = call(place, "POST /code", &format!("x-alola-code: {code}"), "")?;
    let secret = Secret::known(&secret)?;
    let start = |site: &str| -> Option<Value> {
        let headers = format!("x-alola-admin: {}\r\nx-alola-site: {site}", secret.text());
        serde_json::from_str(&call(place, "GET /api/start", &headers, "")?).ok()
    };
    let first = start("none")?;
    if Version::read(first["version"].as_str()?)? >= own {
        return None;
    }
    // It says only which one was opened last, unless it is asked about another one.
    let last = first["open"]["folder"].as_str();
    let mut sites = Vec::new();
    for site in state.recent() {
        let folder = site["folder"].as_str()?;
        let Ok(root) = alola::real_path(Path::new(folder)) else {
            continue;
        };
        let id = site_id(root.to_str().unwrap_or(""));
        let is_open = || start(&id).is_some_and(|start| start["open"]["id"] == *id);
        if Some(folder) != last && is_open() {
            sites.push(folder.to_owned());
        }
    }
    sites.extend(last.map(str::to_owned));
    let headers = format!(
        "x-alola-admin: {}\r\ncontent-type: application/json",
        secret.text()
    );
    // It says no while a site is on its way out.
    call(place, "POST /api/quit", &headers, r#"{"stop":false}"#)?;
    let asked = Instant::now();
    while TcpStream::connect_timeout(&place, PATIENCE).is_ok() {
        if asked.elapsed() > LAST_WORK {
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Some(Message {
        host: host.to_owned(),
        secret,
        sites,
    })
}

/// What the program answers, if it does what it is asked.
fn call(place: SocketAddr, what: &str, headers: &str, body: &str) -> Option<String> {
    let head = format!("{what} HTTP/1.1\r\nHost: {place}\r\nConnection: close\r\n{headers}\r\n");
    let answer = send(place, &head, body).ok()?;
    let (head, body) = answer.split_once("\r\n\r\n")?;
    head.starts_with("HTTP/1.1 200 ").then(|| body.to_owned())
}

/// Whether the program with this secret answers there, which it shows as it does to its page.
pub fn is_there(host: &str, secret: &Secret) -> bool {
    let (Some(place), Ok(number)) = (address(host), Secret::new()) else {
        return false;
    };
    let number = number.text();
    let head = format!("GET /proof?n={number} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n");
    send(place, &head, "").is_ok_and(|answer| {
        let body = answer.split_once("\r\n\r\n").map(|(_, body)| body);
        body == Some(&*secret.proof(host, number))
    })
}

/// An address on this computer.
pub fn address(host: &str) -> Option<SocketAddr> {
    let host: SocketAddr = host.parse().ok()?;
    (host.ip() == Ipv4Addr::LOCALHOST).then_some(host)
}

/// What the file says, if it can be true.
fn find(state: &State) -> Option<(SocketAddr, Secret)> {
    let all: Value = serde_json::from_slice(&fs::read(state.running()).ok()?).ok()?;
    let host = address(all["host"].as_str()?)?;
    let key = Secret::known(all["key"].as_str()?)?;
    Some((host, key))
}

fn send(host: SocketAddr, head: &str, body: &str) -> io::Result<String> {
    let mut stream = TcpStream::connect_timeout(&host, PATIENCE)?;
    stream.set_read_timeout(Some(PATIENCE))?;
    stream.set_write_timeout(Some(PATIENCE))?;
    let length = body.len();
    stream.write_all(format!("{head}Content-Length: {length}\r\n\r\n{body}").as_bytes())?;
    let mut answer = String::new();
    stream.take(LARGEST).read_to_string(&mut answer)?;
    Ok(answer)
}
