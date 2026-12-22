//! The way into Pico's container. It has no network, so no port can lead to it.
//! `docker exec` can, and this makes an address of this machine out of that.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{Context, Result, bail};

/// The name that Docker gives the container of `corpus/docker-compose.yml`.
pub const CONTAINER: &str = "alola-corpus-pico-1";

/// Runs in the container. It hands on what it reads, and then the answer.
const PIPE: &str = "exec 3<>/dev/tcp/127.0.0.1/8080 && cat >&3 && cat <&3";

/// In seconds. The program in the container goes on if the one here is killed, so
/// this ends it. It is longer than the harness waits for a page.
const PIPE_LIMIT: &str = "60";

/// The largest request, which only has a few headers.
const REQUEST_LIMIT: usize = 16 << 10;

/// Listens while there is one, on an address that only this machine has.
pub struct Relay {
    addr: SocketAddr,
}

impl Relay {
    /// To the container with this name, which has to be there.
    pub fn to_container(name: &str) -> Result<Relay> {
        let mut check = Command::new("docker");
        check.args(["exec", name, "true"]).stdin(Stdio::null());
        let check = check.output().context("can't run docker")?;
        if !check.status.success() {
            let reason = String::from_utf8_lossy(&check.stderr);
            bail!(
                "Pico's container isn't there; see corpus/README.md for how to start it: {}",
                reason.trim().replace(char::is_control, " ")
            );
        }
        Relay::start(&[
            "docker", "exec", "-i", name, "timeout", PIPE_LIMIT, "bash", "-c", PIPE,
        ])
    }

    /// Starts this program for each request. It gets the request, and has to
    /// print the answer.
    pub fn start(program: &[&str]) -> Result<Relay> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let addr = listener.local_addr()?;
        let program: Vec<String> = program.iter().map(|&part| part.to_owned()).collect();
        // One after the other, as PHP's own server takes them too. It ends with
        // this process.
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                // Without an answer the connection just ends, and the harness
                // stops at that.
                let _ = answer(stream, &program);
            }
        });
        Ok(Relay { addr })
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }
}

fn answer(mut stream: TcpStream, program: &[String]) -> Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut request = Vec::new();
    let mut part = [0; 1024];
    // Only GET is ever sent, so the request ends with its headers.
    while !request.ends_with(b"\r\n\r\n") {
        let count = stream.read(&mut part)?;
        if count == 0 || request.len() > REQUEST_LIMIT {
            bail!("not a request");
        }
        request.extend_from_slice(&part[..count]);
    }
    let (name, args) = program.split_first().context("no program")?;
    let mut child = Command::new(name)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut hand_on = || -> Result<()> {
        // It is dropped at once, which tells the program that this is all.
        child
            .stdin
            .take()
            .context("no input")?
            .write_all(&request)?;
        std::io::copy(&mut child.stdout.take().context("no output")?, &mut stream)?;
        Ok(())
    };
    let result = hand_on();
    if result.is_err() {
        let _ = child.kill();
    }
    child.wait()?;
    result
}
