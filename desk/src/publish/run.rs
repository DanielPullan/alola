//! Runs a program of the system. One that says nothing for too long is ended, and so is one
//! that the person stops. What it prints can't fill the memory.

use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, SyncSender, sync_channel};
use std::time::{Duration, Instant};

use super::{Trouble, not_started};

/// More than any site needs, for what is kept of the output, and of the messages.
const OUTPUT: usize = 64 * 1024 * 1024;
const MESSAGES: usize = 1024 * 1024;

/// Whether the person wants to stop.
#[derive(Debug, Clone, Default)]
pub(super) struct Stop(pub(super) Arc<AtomicBool>);

impl Stop {
    pub(super) fn is_set(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    pub(super) fn check(&self) -> Result<(), Trouble> {
        match self.is_set() {
            true => Err(Trouble::new(
                super::STOPPED,
                "Publishing was stopped.",
                "Publish again when you like. It goes on where it stopped.",
            )),
            false => Ok(()),
        }
    }
}

pub(super) struct Ran {
    pub(super) is_good: bool,
    pub(super) out: Vec<u8>,
    pub(super) errors: String,
}

/// `heard` gets each part of the output, and says how long the program may be silent from
/// then on. Before the first part it gets an empty one.
pub(super) fn run(
    command: &mut Command,
    name: &str,
    input: Option<String>,
    stop: &Stop,
    heard: &mut dyn FnMut(&[u8]) -> Duration,
) -> Result<Ran, Trouble> {
    stop.check()?;
    command.stdin(match input {
        Some(_) => Stdio::piped(),
        None => Stdio::null(),
    });
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(command, 0);
    let mut child = command.spawn().map_err(|e| not_started(name, &e))?;
    let (tell, parts) = sync_channel(64);
    if let (Some(input), Some(mut pipe)) = (input, child.stdin.take()) {
        // If it ends before it reads all of this, its message says why.
        std::thread::spawn(move || pipe.write_all(input.as_bytes()));
    }
    listen(child.stdout.take(), true, tell.clone());
    listen(child.stderr.take(), false, tell);
    let (mut out, mut errors) = (Vec::new(), Vec::new());
    let (mut last, mut patience) = (Instant::now(), heard(&[]));
    // A helper that lives on can keep the messages open, long after the program itself.
    let mut ended = None;
    loop {
        if ended.is_none() {
            let status = child.try_wait().map_err(|e| not_started(name, &e))?;
            ended = status.map(|status| (status, Instant::now()));
        }
        let is_late = ended.is_some_and(|(_, when)| when.elapsed() > Duration::from_secs(1));
        match parts.recv_timeout(Duration::from_millis(50)) {
            Ok((true, part)) => {
                patience = heard(&part);
                last = Instant::now();
                out.extend(part);
                if out.len() > OUTPUT {
                    if ended.is_none() {
                        end(&mut child);
                    }
                    return Err(Trouble::new(
                        "too_much",
                        format!(
                            "The program {name} says far more than it should, so it was ended."
                        ),
                        "Check the settings for publishing.",
                    ));
                }
            }
            Ok((false, part)) => {
                last = Instant::now();
                errors.extend(part);
                // The end says what went wrong.
                if errors.len() > MESSAGES {
                    errors.drain(..MESSAGES / 2);
                }
            }
            Err(RecvTimeoutError::Timeout) if is_late => break,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if ended.is_some() {
            // There is nothing left to end. Only a helper that talks on and on gets here late.
            if is_late {
                stop.check()?;
            }
            continue;
        }
        if let Err(stopped) = stop.check() {
            end(&mut child);
            return Err(stopped);
        }
        if last.elapsed() > patience {
            end(&mut child);
            return Err(Trouble::new(
                "no_answer",
                "The other side has said nothing for too long, so the app gave up.",
                "Check your connection to the internet, then try again. If it stays like this, ask \
                 your web host.",
            ));
        }
    }
    let status = match ended {
        Some((status, _)) => status,
        None => child.wait().map_err(|e| not_started(name, &e))?,
    };
    let is_good = status.success();
    let errors = String::from_utf8_lossy(&errors).into_owned();
    Ok(Ran {
        is_good,
        out,
        errors,
    })
}

fn listen(
    mut pipe: Option<impl Read + Send + 'static>,
    is_out: bool,
    tell: SyncSender<(bool, Vec<u8>)>,
) {
    std::thread::spawn(move || {
        let mut part = vec![0; 16 * 1024];
        while let Some(length) = pipe.as_mut().and_then(|pipe| pipe.read(&mut part).ok())
            && length > 0
            && tell.send((is_out, part[..length].to_vec())).is_ok()
        {}
    });
}

/// Ends it with all that it has started, such as the `ssh` of an `sftp`.
fn end(child: &mut Child) {
    #[cfg(unix)]
    if let Ok(group) = i32::try_from(child.id()) {
        // SAFETY: it only sends a signal. The child hasn't been waited for, so the number is
        // still its own.
        unsafe { libc::kill(-group, libc::SIGKILL) };
    }
    #[cfg(windows)]
    {
        let mut kill = Command::new("taskkill");
        let _ = kill
            .args(["/T", "/F", "/PID", &child.id().to_string()])
            .output();
    }
    let _ = child.kill();
    let _ = child.wait();
}
