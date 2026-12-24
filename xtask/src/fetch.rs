//! Fetches themes. They are other people's code, so nothing of them is run, and
//! git never writes their files: it only hands out what is in the commit.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};

use crate::themes::Theme;

/// What a theme may use at most.
#[derive(Debug, Clone)]
pub struct Limits {
    /// Bytes that git may write while it fetches.
    pub download: u64,
    /// Files in the theme, and their bytes.
    pub files: usize,
    pub bytes: u64,
    /// For each run of git.
    pub time: Duration,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            download: 50 << 20,
            files: 5000,
            bytes: 100 << 20,
            time: Duration::from_secs(120),
        }
    }
}

pub struct Fetcher {
    pub cache: PathBuf,
    /// The only protocol git may use. It is `https` but in tests.
    pub protocol: &'static str,
    pub limits: Limits,
}

/// A theme on this machine.
#[derive(Debug)]
pub struct Fetched {
    pub dir: PathBuf,
    /// Files which were not taken, and why.
    pub left_out: Vec<String>,
}

/// A file in the commit.
struct Entry {
    id: String,
    size: u64,
    path: String,
}

impl Fetcher {
    /// Gets a theme, unless it is here already.
    pub fn fetch(&self, theme: &Theme) -> Result<Fetched> {
        self.try_fetch(theme)
            .with_context(|| format!("can't fetch the theme \"{}\"", theme.name))
    }

    fn try_fetch(&self, theme: &Theme) -> Result<Fetched> {
        let mut place = format!("{}-{}", theme.name, theme.commit);
        if let Some(folder) = &theme.folder {
            // No name has a `+`, so no two folders get the same place.
            place += &format!("+{}", folder.replace('/', "+"));
        }
        let place = self.cache.join("themes").join(place);
        if !place.exists() {
            fs::create_dir_all(&self.cache)?;
            let work = WorkFolder::new(self.cache.join(format!("fetching-{}", theme.name)))?;
            self.fetch_into(theme, &work.0)?;
            fs::create_dir_all(self.cache.join("themes"))?;
            // Only now, so that half a theme is never taken for a whole one.
            fs::rename(work.0.join("theme"), &place)?;
        }
        let left_out = fs::read_to_string(place.join("left-out.txt"))?;
        Ok(Fetched {
            dir: place.join("files"),
            left_out: left_out.lines().map(str::to_owned).collect(),
        })
    }

    /// Gets the folder with the licences at the top of a theme's repository, unless it is
    /// here already.
    pub fn licences(&self, theme: &Theme) -> Result<PathBuf> {
        // A repository can have several themes.
        let address: String = theme
            .url
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '+' })
            .collect();
        let place = self.cache.join("licences");
        let place = place.join(format!("{address}-{}", theme.commit));
        if !place.exists() {
            fs::create_dir_all(place.parent().unwrap_or(&self.cache))?;
            let work = WorkFolder::new(self.cache.join(format!("fetching-{}", theme.name)))?;
            let git = self.commit_of(theme, &work.0)?;
            let list = git.run(&["ls-tree", "-l", "-z", &theme.commit])?;
            let list = String::from_utf8(list).context("a file name is not UTF-8")?;
            let mut entries = Vec::new();
            for line in list.split_terminator('\0') {
                let (about, path) = line.split_once('\t').context("git gave an odd line")?;
                let about: Vec<&str> = about.split_whitespace().collect();
                if let ["100644" | "100755", _, id, size] = about[..]
                    && is_licence(path)
                {
                    entries.push(Entry {
                        id: id.into(),
                        size: size.parse()?,
                        path: path.into(),
                    });
                }
            }
            let files = work.0.join("licences");
            fs::create_dir(&files)?;
            git.write_files(&entries, &files)?;
            fs::rename(files, &place)?;
        }
        Ok(place)
    }

    fn fetch_into(&self, theme: &Theme, work: &Path) -> Result<()> {
        let git = self.commit_of(theme, work)?;
        let (entries, left_out) = self.entries(&git, theme)?;
        let out = work.join("theme");
        fs::create_dir(&out)?;
        fs::write(out.join("left-out.txt"), left_out.join("\n"))?;
        let files = out.join("files");
        fs::create_dir(&files)?;
        git.write_files(&entries, &files)
    }

    /// Fetches the one commit.
    fn commit_of(&self, theme: &Theme, work: &Path) -> Result<Git<'_>> {
        let git = Git {
            repo: work.join("repo"),
            work: work.to_owned(),
            protocol: self.protocol,
            limits: &self.limits,
        };
        git.run(&["init", "--quiet", "--bare", "."])?;
        git.run(&[
            "fetch",
            "--quiet",
            "--depth=1",
            "--no-tags",
            "--no-recurse-submodules",
            "--no-auto-maintenance",
            "--",
            &theme.url,
            &theme.commit,
        ])?;
        Ok(git)
    }

    /// What to take from the commit, after checking it against the limits.
    fn entries(&self, git: &Git, theme: &Theme) -> Result<(Vec<Entry>, Vec<String>)> {
        // The type is asked for, so a commit can't be mixed up with a tag.
        let commit = format!("{}^{{commit}}", theme.commit);
        let list = git.run(&["ls-tree", "-r", "-l", "-z", "--full-tree", &commit])?;
        let list = String::from_utf8(list).context("a file name is not UTF-8")?;
        let (mut entries, mut left_out) = (Vec::new(), Vec::new());
        let mut bytes: u64 = 0;
        for line in list.split_terminator('\0') {
            let unreadable = || anyhow!("git gave a line which can't be read: {line:?}");
            let (about, path) = line.split_once('\t').ok_or_else(unreadable)?;
            let path = match &theme.folder {
                None => path,
                Some(folder) => {
                    let rest = path.strip_prefix(folder.as_str());
                    match rest.and_then(|rest| rest.strip_prefix('/')) {
                        Some(path) => path,
                        // The rest of the repository isn't the theme.
                        None => continue,
                    }
                }
            };
            let about: Vec<&str> = about.split_whitespace().collect();
            let [mode, _, id, size] = about[..] else {
                return Err(unreadable());
            };
            let safe = path.split('/').all(|part| {
                !["", ".", ".."].contains(&part)
                    && !part.eq_ignore_ascii_case(".git")
                    && !part.contains(['\\', ':'])
                    && !part.contains(char::is_control)
            });
            if !safe {
                bail!("the file name {path:?} is not safe");
            }
            let reason = match mode {
                "100644" | "100755" if is_php(path) => "a PHP file",
                "100644" | "100755" => {
                    let size = size.parse().map_err(|_| unreadable())?;
                    bytes = bytes.saturating_add(size);
                    entries.push(Entry {
                        id: id.into(),
                        size,
                        path: path.into(),
                    });
                    continue;
                }
                "120000" => "a link",
                "160000" => "a submodule",
                _ => "not a plain file",
            };
            left_out.push(format!("{path}: {reason}"));
        }
        let Limits {
            files, bytes: most, ..
        } = self.limits;
        if let (Some(folder), true) = (&theme.folder, entries.is_empty()) {
            bail!("it has no files in the folder {folder}");
        }
        if entries.len() > files {
            bail!("it has more than {files} files");
        }
        if bytes > most {
            bail!("its files have more than {most} bytes");
        }
        Ok((entries, left_out))
    }
}

/// Whether a file has the licence of what is beside it, by its name. The name is plain, as
/// it is used on other systems too.
pub fn is_licence(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").to_ascii_lowercase();
    ["licence", "license", "copying", "unlicense"].contains(&&*stem)
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

/// Neither Pico nor Alola needs them, and this way they are nowhere to be run.
fn is_php(path: &str) -> bool {
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    ["php", "phtml", "phar", "phps"].contains(&&*ext)
        || ext
            .strip_prefix("php")
            .is_some_and(|rest| rest.bytes().all(|b| b.is_ascii_digit()))
}

/// A folder that is gone afterwards, also after an error.
struct WorkFolder(PathBuf);

impl WorkFolder {
    fn new(path: PathBuf) -> Result<WorkFolder> {
        if path.exists() {
            fs::remove_dir_all(&path)?;
        }
        fs::create_dir(&path)?;
        Ok(WorkFolder(path))
    }
}

impl Drop for WorkFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Git<'a> {
    repo: PathBuf,
    /// Everything git writes goes here.
    work: PathBuf,
    protocol: &'static str,
    limits: &'a Limits,
}

impl Git<'_> {
    /// git without the settings, templates and helpers of this machine. The
    /// ones that a theme brings are never read.
    fn command(&self, args: &[&str]) -> Result<Command> {
        fs::create_dir_all(&self.repo)?;
        let mut command = Command::new("git");
        command
            .args(["-c", "core.hooksPath=/dev/null"])
            .args(["-c", "init.templateDir="])
            .args(["-c", "credential.helper="])
            .args(["-c", "fetch.fsckObjects=true"])
            .args(["-c", "gc.auto=0", "-c", "maintenance.auto=false"])
            .args(args)
            .current_dir(&self.repo)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", &self.work)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_ALLOW_PROTOCOL", self.protocol)
            .env("GIT_NO_LAZY_FETCH", "1")
            .env("GIT_LFS_SKIP_SMUDGE", "1");
        Ok(command)
    }

    /// Runs git to its end, and gives what it printed.
    fn run(&self, args: &[&str]) -> Result<Vec<u8>> {
        // Into files, which count towards the limit and never fill up as a
        // pipe does.
        let (out, err) = (self.work.join("out"), self.work.join("err"));
        let mut command = self.command(args)?;
        command
            .stdin(Stdio::null())
            .stdout(File::create(&out)?)
            .stderr(File::create(&err)?);
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let _running = interrupt::Running::new();
        let mut child = command.spawn().context("can't run git")?;
        let start = Instant::now();
        let status = loop {
            let status = child.try_wait()?;
            let limit = if self.size()? > self.limits.download {
                Some(format!("it is larger than {} bytes", self.limits.download))
            } else if status.is_none() && start.elapsed() >= self.limits.time {
                Some(format!("it took longer than {:?}", self.limits.time))
            } else if interrupt::is_asked() {
                Some("it was stopped".to_owned())
            } else {
                None
            };
            if let Some(limit) = limit {
                if status.is_none() {
                    stop_group(&mut child);
                }
                bail!("{limit}");
            }
            match status {
                Some(status) => break status,
                None => std::thread::sleep(Duration::from_millis(20)),
            }
        };
        if !status.success() {
            let message = fs::read(&err)?;
            // A server can put anything here, so it is made harmless.
            let message = String::from_utf8_lossy(&message);
            let lines: Vec<String> = message
                .lines()
                .take(10)
                .map(|line| line.chars().filter(|c| !c.is_control()).take(300).collect())
                .collect();
            bail!("git {} failed: {}", args[0], lines.join("; "));
        }
        Ok(fs::read(out)?)
    }

    fn size(&self) -> Result<u64> {
        let mut size = 0;
        let mut folders = vec![self.work.clone()];
        while let Some(folder) = folders.pop() {
            // git moves and removes files meanwhile.
            let Ok(entries) = fs::read_dir(folder) else {
                continue;
            };
            for entry in entries.flatten() {
                match entry.metadata() {
                    Ok(about) if about.is_dir() => folders.push(entry.path()),
                    Ok(about) => size += about.len(),
                    Err(_) => {}
                }
            }
        }
        Ok(size)
    }

    /// Writes files as they are in the commit. git's own checkout would follow
    /// the theme's `.gitattributes`.
    fn write_files(&self, entries: &[Entry], dir: &Path) -> Result<()> {
        let mut command = self.command(&["cat-file", "--batch"])?;
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = command.spawn().context("can't run git")?;
        let result = (|| {
            let mut ask = child.stdin.take().context("no input")?;
            let mut answers = BufReader::new(child.stdout.take().context("no output")?);
            // On a file system which takes `A` and `a` for the same file, one
            // would replace the other.
            let mut seen: HashMap<String, &str> = HashMap::new();
            for entry in entries {
                if let Some(other) = seen.insert(entry.path.to_lowercase(), &entry.path) {
                    bail!("{other} and {} differ only in case", entry.path);
                }
                writeln!(ask, "{}", entry.id)?;
                ask.flush()?;
                let mut head = String::new();
                answers.read_line(&mut head)?;
                if head.trim_end() != format!("{} blob {}", entry.id, entry.size) {
                    bail!("git can't give {}", entry.path);
                }
                let path = dir.join(&entry.path);
                fs::create_dir_all(path.parent().unwrap_or(dir))?;
                let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
                let copied = std::io::copy(&mut (&mut answers).take(entry.size), &mut file)?;
                let mut end = [0];
                answers.read_exact(&mut end)?;
                if copied != entry.size {
                    bail!("{} is cut off", entry.path);
                }
            }
            Ok(())
        })();
        let _ = child.kill();
        let _ = child.wait();
        result
    }
}

/// Stops git, which is still running, and the programs it started.
fn stop_group(child: &mut std::process::Child) {
    #[cfg(unix)]
    {
        let group = format!("-{}", child.id());
        let _ = Command::new("kill")
            .args(["-KILL", "--", &group])
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// git runs in a group of its own, so that all of it can be stopped. Then
/// Ctrl-C only reaches this program, which has to pass it on.
#[cfg(unix)]
mod interrupt {
    use std::sync::Once;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    static RUNNING: AtomicUsize = AtomicUsize::new(0);
    static ASKED: AtomicBool = AtomicBool::new(false);

    /// While there is one, a signal to stop only sets a mark.
    pub struct Running;

    impl Running {
        pub fn new() -> Running {
            static ONCE: Once = Once::new();
            RUNNING.fetch_add(1, Ordering::SeqCst);
            ONCE.call_once(|| {
                for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
                    let handler = on_signal as extern "C" fn(libc::c_int);
                    // SAFETY: `on_signal` only does what a handler may do.
                    unsafe { libc::signal(signal, handler as libc::sighandler_t) };
                }
            });
            Running
        }
    }

    impl Drop for Running {
        fn drop(&mut self) {
            RUNNING.fetch_sub(1, Ordering::SeqCst);
        }
    }

    extern "C" fn on_signal(signal: libc::c_int) {
        ASKED.store(true, Ordering::SeqCst);
        if RUNNING.load(Ordering::SeqCst) == 0 {
            // As if there were no handler.
            // SAFETY: both may be called in a handler.
            unsafe {
                libc::signal(signal, libc::SIG_DFL);
                libc::raise(signal);
            }
        }
    }

    pub fn is_asked() -> bool {
        ASKED.load(Ordering::SeqCst)
    }
}

#[cfg(not(unix))]
mod interrupt {
    pub struct Running;

    impl Running {
        pub fn new() -> Running {
            Running
        }
    }

    pub fn is_asked() -> bool {
        false
    }
}
