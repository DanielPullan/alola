//! Gets files from GitHub with the system's `curl`, for `alola theme` and `alola
//! update`. Nothing else in Alola uses the network.
//!
//! What comes back is anybody's, so whoever asks for a file compares it with a hash.

use std::fs::{self, DirBuilder, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};

/// The only places that anything comes from.
pub(crate) const THEMES: &str = "https://raw.githubusercontent.com/";
pub const RELEASES: &str = "https://github.com/DanielPullan/alola/releases/";

/// For all files of one call.
const TIME: Duration = Duration::from_secs(10 * 60);

/// For a question without files.
const SHORT_TIME: Duration = Duration::from_secs(60);

/// Where curl writes what went wrong.
const ERRORS: &str = "errors";

/// A file to get, and the most bytes that it may have.
pub struct Wanted {
    pub url: String,
    pub most: u64,
}

/// Tests have one of their own, without the network.
pub trait Fetch {
    /// Puts the files into `folder`. The first is called `0`, the next one `1`, and so on.
    fn get(&self, wanted: &[Wanted], folder: &Path) -> Result<()>;

    /// Where this address redirects to.
    fn leads_to(&self, url: &str) -> Result<String>;

    /// Whether somebody has pressed Ctrl-C.
    fn is_stopped(&self) -> bool {
        STOPPED.load(Ordering::SeqCst)
    }
}

/// The hash of all that `from` has, as `sha256sum` writes it.
pub fn sha256(from: &mut impl Read) -> io::Result<String> {
    let mut hash = Sha256::new();
    let mut part = vec![0; 64 * 1024];
    loop {
        match from.read(&mut part)? {
            0 => break,
            length => hash.update(&part[..length]),
        }
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// A program of the system. One in the current folder is never taken, nor one beside
/// Alola, as that can be a folder for downloads.
pub fn system_program(name: &str) -> Result<PathBuf> {
    let found = if cfg!(windows) {
        let system = std::env::var_os("SystemRoot").map(PathBuf::from);
        system.map(|system| system.join("System32").join(format!("{name}.exe")))
    } else {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut folders = std::env::split_paths(&path).filter(|folder| folder.is_absolute());
        folders.find_map(|folder| Some(folder.join(name)).filter(|file| file.is_file()))
    };
    found
        .filter(|file| file.is_absolute() && file.is_file())
        .with_context(|| format!("this needs the program {name}, and the system has none"))
}

/// How the name of such a folder starts.
const PRIVATE: &str = ".alola-new-";

/// A new folder that only the user can look into. It is gone when this is dropped.
#[derive(Debug)]
pub struct Private(PathBuf);

impl Private {
    /// In the folder `place`, so that what is in it can be renamed to there.
    pub fn inside(place: &Path) -> io::Result<Private> {
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut builder = DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        let mut number = 0;
        loop {
            let path = place.join(format!("{PRIVATE}{}-{number}", std::process::id()));
            match builder.create(&path) {
                Ok(()) => return Ok(Private(path)),
                // An earlier one that couldn't be removed.
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists && number < 9 => number += 1,
                Err(e) => return Err(e),
            }
        }
    }

    /// Removes what was left behind in the folder `place` when a program was stopped. A
    /// download takes minutes, so nobody needs what is an hour old.
    pub fn clear(place: &Path) {
        for entry in fs::read_dir(place).into_iter().flatten().flatten() {
            let is_ours = entry.file_name().to_string_lossy().starts_with(PRIVATE);
            // The entry itself, and never what a link leads to.
            let is_old = entry.metadata().is_ok_and(|about| {
                let age = about.modified().ok().and_then(|time| time.elapsed().ok());
                about.is_dir() && age.is_some_and(|age| age > Duration::from_secs(60 * 60))
            });
            if is_ours && is_old {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Private {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

static STOPPED: AtomicBool = AtomicBool::new(false);

/// From now on Ctrl-C only sets a mark, so that nothing half done stays behind.
#[cfg(feature = "server")]
pub fn stop_in_order() {
    std::thread::spawn(|| {
        let mut runtime = tokio::runtime::Builder::new_current_thread();
        if let Ok(runtime) = runtime.enable_all().build()
            && runtime.block_on(tokio::signal::ctrl_c()).is_ok()
        {
            STOPPED.store(true, Ordering::SeqCst);
        }
    });
}

pub(crate) fn check_stopped(fetch: &dyn Fetch) -> Result<()> {
    if fetch.is_stopped() {
        bail!("stopped, and nothing has changed");
    }
    Ok(())
}

/// The system's curl.
pub struct Curl;

impl Fetch for Curl {
    fn get(&self, wanted: &[Wanted], folder: &Path) -> Result<()> {
        get(&system_program("curl")?, wanted, folder, TIME)
    }

    fn leads_to(&self, url: &str) -> Result<String> {
        leads_to(&system_program("curl")?, url, SHORT_TIME)
    }
}

fn leads_to(curl: &Path, url: &str, time: Duration) -> Result<String> {
    let mut command = command(curl);
    command.args(["--head", "--write-out", "\n%{redirect_url}"]);
    let output = run_within(
        &mut command,
        &format!("url = \"{}\"\n", checked(url)?),
        time,
    )
    .context("cannot run curl")?;
    if !output.status.success() {
        bail!(failure(output.status.code(), &output.stderr));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    Ok(text.lines().last().unwrap_or("").to_owned())
}

/// Runs a program that says little, and stops it if it takes too long.
pub fn run_within(command: &mut Command, input: &str, time: Duration) -> Result<Output> {
    command.stdin(Stdio::piped());
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = Running(command.spawn()?);
    tell(&mut child.0, input);
    let start = Instant::now();
    let status = loop {
        let status = child.0.try_wait()?;
        check_stopped(&Curl)?;
        if let Some(status) = status {
            break status;
        }
        if start.elapsed() > time {
            bail!("it takes too long");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    if let Some(mut pipe) = child.0.stdout.take() {
        pipe.read_to_end(&mut stdout)?;
    }
    if let Some(mut pipe) = child.0.stderr.take() {
        pipe.read_to_end(&mut stderr)?;
    }
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

/// curl with what is the same for each call. What to get follows on its input.
fn command(curl: &Path) -> Command {
    let mut command = Command::new(curl);
    command
        // First, or it would read the user's own settings.
        .arg("-q")
        .args(["--proto", "=https", "--proto-redir", "=https", "--tlsv1.2"])
        .args(["--fail", "--silent", "--show-error"])
        .args(["--connect-timeout", "20", "--max-time", "300"])
        .args(["--retry", "2", "--retry-max-time", "60"])
        .args(["--max-redirs", "5"])
        .args(["--config", "-"])
        .stdin(Stdio::piped());
    command
}

/// The address, if it is one of ours. Then it has nothing that means something in
/// curl's settings.
fn checked(url: &str) -> Result<&str> {
    let is_ours = [THEMES, RELEASES].iter().any(|top| url.starts_with(top));
    let is_plain = |b: u8| b.is_ascii_alphanumeric() || b":/._-+@".contains(&b);
    if !is_ours || !url.bytes().all(is_plain) || url.contains("..") {
        bail!("Alola doesn't get anything from {url:?}");
    }
    Ok(url)
}

/// curl may end before it has read this. Its status says so.
fn tell(child: &mut Child, settings: &str) {
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(settings.as_bytes());
    }
}

/// What it means that curl ended with `code`. Its own words are for people who know curl, and
/// a server can have a part in them, so only the number of the answer is taken from those.
fn failure(code: Option<i32>, said: &[u8]) -> String {
    let said = String::from_utf8_lossy(said);
    let answer = said.split("returned error: ").nth(1).unwrap_or("");
    let answer: String = answer.chars().take_while(char::is_ascii_digit).collect();
    let text = match code {
        Some(22) if answer == NOT_THERE => "GitHub doesn't have it (404)",
        Some(22) => {
            let number = match answer.len() {
                3 => format!(" ({answer})"),
                _ => String::new(),
            };
            return format!("GitHub refused it{number} (hint: try again in a few minutes)");
        }
        Some(5..=7) => {
            "GitHub can't be reached (hint: look at your internet connection, then try again)"
        }
        Some(16 | 18 | 28 | 52 | 55 | 56 | 92 | 95 | 96) => {
            "the connection to GitHub broke (hint: look at your internet connection, then try again)"
        }
        Some(35 | 60 | 77) => {
            "there is no safe connection to GitHub (hint: look at the clock of this computer, and \
             at a proxy or virus scanner that may be in between)"
        }
        Some(23) => "a file can't be written (hint: the disk may be full)",
        Some(63) => "a file there is larger than it should be",
        Some(code) => {
            return format!(
                "getting it from GitHub failed, with curl's error {code} (hint: try again in a few \
                 minutes)"
            );
        }
        None => "curl was stopped by something else (hint: try again)",
    };
    text.to_owned()
}

/// What GitHub answers if a file isn't there.
const NOT_THERE: &str = "404";

/// Stops the program if it still runs.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn get(curl: &Path, wanted: &[Wanted], folder: &Path, time: Duration) -> Result<()> {
    // The names of the files are numbers, so no name can mean something to curl.
    let mut settings = String::new();
    for (at, file) in wanted.iter().enumerate() {
        settings += &format!("url = \"{}\"\noutput = \"{at}\"\n", checked(&file.url)?);
    }
    let most = wanted.iter().map(|file| file.most).max().unwrap_or(0);
    let mut command = command(curl);
    command
        .args(["--location", "--fail-early", "--max-filesize"])
        .arg(most.to_string())
        .current_dir(folder)
        .stdout(Stdio::null())
        .stderr(File::create(folder.join(ERRORS)).context("cannot write")?);
    if wanted.len() > 1 && can_get_several(curl) {
        command.args(["--parallel", "--parallel-max", "6"]);
    }
    let mut child = Running(command.spawn().context("cannot start curl")?);
    tell(&mut child.0, &settings);
    let start = Instant::now();
    let is_too_large = || {
        let mut all = wanted.iter().enumerate();
        // curl only knows the size of a file if the server names it.
        all.find(|(at, file)| {
            let size = folder
                .join(at.to_string())
                .metadata()
                .map(|about| about.len());
            size.is_ok_and(|size| size > file.most)
        })
    };
    let status = loop {
        let status = child.0.try_wait().context("cannot run curl")?;
        check_stopped(&Curl)?;
        if let Some((_, file)) = is_too_large() {
            bail!("{} is larger than it should be", file.url);
        }
        if let Some(status) = status {
            break status;
        }
        if start.elapsed() > time {
            bail!("it takes too long");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    if !status.success() {
        let said = fs::read(folder.join(ERRORS)).unwrap_or_default();
        bail!(failure(status.code(), &said));
    }
    Ok(())
}

/// Whether this curl has `--parallel`, which came with 7.66.
fn can_get_several(curl: &Path) -> bool {
    let output = run_within(Command::new(curl).args(["-q", "--version"]), "", SHORT_TIME);
    let said = output.map(|output| output.stdout).unwrap_or_default();
    let said = String::from_utf8_lossy(&said);
    let mut numbers = said.split_whitespace().nth(1).unwrap_or("").split('.');
    let mut next = || numbers.next().and_then(|number| number.parse::<u32>().ok());
    next().zip(next()) >= Some((7, 66))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_are_those_of_sha256sum() {
        let hash = sha256(&mut &b"abc"[..]).unwrap();
        assert!(hash.starts_with("ba7816bf8f01cfea") && hash.ends_with("b410ff61f20015ad"));
    }

    #[test]
    fn only_our_places_are_asked() {
        assert!(checked("https://raw.githubusercontent.com/a/b/c/x@2+.css").is_ok());
        assert!(checked("https://github.com/DanielPullan/alola/releases/latest").is_ok());
        for url in [
            "http://raw.githubusercontent.com/a",
            "https://raw.githubusercontent.com.example.org/a",
            "https://example.org/",
            "https://github.com/DanielPullan/other/releases/latest",
            "https://raw.githubusercontent.com/a\"\noutput = \"x",
            "https://raw.githubusercontent.com/a/../b",
            "https://raw.githubusercontent.com/{a,b}",
            "https://raw.githubusercontent.com/[1-9]",
            "file:///etc/passwd",
        ] {
            assert!(checked(url).is_err(), "{url}");
        }
    }

    #[test]
    fn a_private_folder_is_gone_afterwards() {
        let dir = tempfile::tempdir().unwrap();
        let (one, two) = (Private::inside(dir.path()), Private::inside(dir.path()));
        let (one, two) = (one.unwrap(), two.unwrap());
        assert_ne!(one.path(), two.path());
        fs::write(one.path().join("a"), "x").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = one.path().metadata().unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }
        drop((one, two));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    /// Programs that stand for curl.
    #[cfg(unix)]
    mod with_a_script {
        use super::*;

        type Ran = (Result<()>, tempfile::TempDir);

        fn run(script: &str, most: u64, time: Duration) -> Ran {
            run_as("8.5.0", script, most, time)
        }

        fn run_as(number: &str, script: &str, most: u64, time: Duration) -> Ran {
            use std::os::unix::fs::PermissionsExt;
            let dir = tempfile::tempdir().unwrap();
            let (curl, folder) = (dir.path().join("curl"), dir.path().join("in"));
            let version = "if [ \"$2\" = --version ]; then echo 'curl VERSION (x)'; exit; fi";
            let version = version.replace("VERSION", number);
            fs::write(&curl, format!("#!/bin/sh\n{version}\n{script}\n")).unwrap();
            fs::set_permissions(&curl, fs::Permissions::from_mode(0o755)).unwrap();
            fs::create_dir(&folder).unwrap();
            // Linux refuses it as long as a process that another test starts has it open.
            let mut tries = 0..100;
            while Command::new(&curl)
                .args(["-q", "--version"])
                .output()
                .is_err()
            {
                tries.next().expect("the script should start");
                std::thread::sleep(Duration::from_millis(10));
            }
            let wanted = ["a", "b"].map(|name| Wanted {
                url: format!("{THEMES}{name}"),
                most,
            });
            (get(&curl, &wanted, &folder, time), dir)
        }

        /// What it says a page leads to.
        fn leads(script: &str, time: Duration) -> Result<String> {
            let (_, dir) = run(script, 5, Duration::ZERO);
            leads_to(&dir.path().join("curl"), &format!("{RELEASES}latest"), time)
        }

        #[test]
        fn a_question_ends_too() {
            let script = "cat > /dev/null; echo HTTP/2 302; echo; echo https://example.org/x";
            assert_eq!(leads(script, LONG).unwrap(), "https://example.org/x");
            let start = Instant::now();
            let error = leads("exec sleep 50", Duration::from_millis(100)).unwrap_err();
            assert!(format!("{error:#}").contains("too long"), "{error:#}");
            assert!(start.elapsed() < Duration::from_secs(20));
            assert!(
                leads("echo curl: no >&2; exit 6", LONG)
                    .unwrap_err()
                    .to_string()
                    .starts_with("GitHub can't be reached (hint: ")
            );
        }

        const LONG: Duration = Duration::from_secs(60);

        #[test]
        fn curl_gets_fixed_arguments() {
            let script = "echo \"$@\" > arguments; cat > settings; : > 0; : > 1";
            for (version, is_parallel) in [("7.61.1", false), ("7.66.0", true), ("8.5.0", true)] {
                let (result, dir) = run_as(version, script, 9, LONG);
                result.unwrap();
                let read = |name: &str| fs::read_to_string(dir.path().join("in").join(name));
                let arguments = read("arguments").unwrap();
                let start = "-q --proto =https --proto-redir =https --tlsv1.2 --fail ";
                assert!(arguments.starts_with(start), "{arguments}");
                assert!(arguments.contains("--max-filesize 9"), "{arguments}");
                assert!(arguments.contains("--retry-max-time 60"), "{arguments}");
                assert_eq!(arguments.contains("--parallel"), is_parallel, "{arguments}");
                let wanted = format!(
                    "url = \"{THEMES}a\"\noutput = \"0\"\nurl = \"{THEMES}b\"\noutput = \"1\"\n"
                );
                assert_eq!(read("settings").unwrap(), wanted);
            }
        }

        #[test]
        fn it_stops_what_is_too_large_or_too_slow() {
            let start = Instant::now();
            let (result, _dir) = run("echo 0123456789 > 1; exec sleep 50", 5, LONG);
            let error = result.unwrap_err().to_string();
            assert!(error.contains("b is larger"), "{error}");
            // Also if it is done by then.
            assert!(run("echo 0123456789 > 0", 5, LONG).0.is_err());
            let (result, _dir) = run("exec sleep 50", 5, Duration::from_millis(100));
            assert!(result.unwrap_err().to_string().contains("too long"));
            assert!(start.elapsed() < Duration::from_secs(20));
        }

        #[test]
        fn it_says_what_went_wrong_without_the_words_of_curl() {
            for (script, wanted) in [
                (
                    "echo 'curl: (22) The requested URL returned error: 404' >&2; exit 22",
                    "GitHub doesn't have it (404)",
                ),
                (
                    "echo 'curl: (22) The requested URL returned error: 503' >&2; exit 22",
                    "GitHub refused it (503) (hint: try",
                ),
                (
                    "echo 'curl: (56) process_pending_input: nghttp2_session_mem_recv() returned \
                     -902' >&2; exit 56",
                    "the connection to GitHub broke (hint: look",
                ),
                (
                    "exit 3",
                    "getting it from GitHub failed, with curl's error 3 ",
                ),
            ] {
                let error = run(script, 5, LONG).0.unwrap_err().to_string();
                assert!(error.starts_with(wanted), "{error}");
                assert!(
                    !error.contains("curl: ") && !error.contains("nghttp2"),
                    "{error}"
                );
            }
        }
    }
}
