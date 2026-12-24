//! These need git, and a shell for what git must not run.
#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use tempfile::TempDir;
use xtask::fetch::{Fetcher, Limits};
use xtask::themes::{Theme, parse_themes};

const COMMIT: &str = "d4ec8df28356f1e034a97d37327b9aecb3129eed";

#[test]
fn reads_the_list() {
    let list = format!("# A comment\n\ndefault  https://example.com/a/b.git  {COMMIT}\n");
    assert_eq!(
        parse_themes(&list).unwrap(),
        [Theme {
            name: "default".into(),
            url: "https://example.com/a/b.git".into(),
            commit: COMMIT.into(),
            folder: None,
        }]
    );
    let list = format!("a https://example.com/b {COMMIT} themes/a\n");
    let folder = parse_themes(&list).unwrap().remove(0).folder;
    assert_eq!(folder.as_deref(), Some("themes/a"));
}

#[test]
fn refuses_what_is_not_safe_or_not_pinned() {
    for (line, reason) in [
        (
            format!("a https://x.org/a {COMMIT} more words"),
            "NAME URL COMMIT",
        ),
        ("a https://x.org/a".into(), "NAME URL COMMIT"),
        ("a https://x.org/a master".into(), "commit"),
        ("a https://x.org/a d4ec8df".into(), "commit"),
        (format!("../a https://x.org/a {COMMIT}"), "name"),
        (format!(".a https://x.org/a {COMMIT}"), "name"),
        (format!("a/b https://x.org/a {COMMIT}"), "name"),
        (format!("a http://x.org/a {COMMIT}"), "https"),
        (format!("a git://x.org/a {COMMIT}"), "https"),
        (format!("a file:///tmp/a {COMMIT}"), "https"),
        (format!("a ext::sh {COMMIT}"), "https"),
        (format!("a git@x.org:a {COMMIT}"), "https"),
        (format!("a --upload-pack=x {COMMIT}"), "https"),
        (format!("a https://me:pw@x.org/a {COMMIT}"), "https"),
        (format!("a https://x.org/a {COMMIT} ../b"), "folder"),
        (format!("a https://x.org/a {COMMIT} /b"), "folder"),
        (format!("a https://x.org/a {COMMIT} b/"), "folder"),
        (
            format!("a https://x.org/a {COMMIT}\nA https://x.org/b {COMMIT}"),
            "twice",
        ),
    ] {
        let error = parse_themes(&line).unwrap_err().to_string();
        assert!(error.contains(reason), "{line} gave {error}");
        assert!(error.contains("themes.txt:"), "{error}");
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args([
            "-c",
            "protocol.file.allow=always",
            "-c",
            "core.autocrlf=false",
        ])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?} {out:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// A repository on this machine. No test goes to the network.
struct Repo {
    dir: TempDir,
}

impl Repo {
    fn new() -> Repo {
        let dir = tempfile::tempdir().unwrap();
        git(dir.path(), &["init", "--quiet", "-b", "main"]);
        Repo { dir }
    }

    fn write(&self, name: &str, text: &str) -> &Repo {
        let path = self.dir.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
        self
    }

    fn commit(&self) -> String {
        git(self.dir.path(), &["add", "--all", "--force"]);
        git(self.dir.path(), &["commit", "--quiet", "-m", "x"]);
        git(self.dir.path(), &["rev-parse", "HEAD"])
    }

    fn theme(&self, commit: &str) -> Theme {
        Theme {
            name: "a".into(),
            url: format!("file://{}", self.dir.path().display()),
            commit: commit.into(),
            folder: None,
        }
    }
}

fn fetcher(cache: &Path) -> Fetcher {
    Fetcher {
        cache: cache.to_owned(),
        protocol: "file",
        limits: Limits::default(),
    }
}

fn names(dir: &Path) -> Vec<String> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, root, out);
            } else {
                out.push(path.strip_prefix(root).unwrap().to_owned());
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    let mut out: Vec<String> = out.iter().map(|p| p.display().to_string()).collect();
    out.sort();
    out
}

#[test]
fn takes_the_pinned_commit() {
    let (repo, cache) = (Repo::new(), tempfile::tempdir().unwrap());
    let old = repo
        .write("index.twig", "old")
        .write("css/a.css", "a")
        .commit();
    repo.write("index.twig", "new").commit();
    let fetched = fetcher(cache.path()).fetch(&repo.theme(&old)).unwrap();
    assert_eq!(names(&fetched.dir), ["css/a.css", "index.twig"]);
    assert_eq!(
        fs::read_to_string(fetched.dir.join("index.twig")).unwrap(),
        "old"
    );
    assert_eq!(fetched.left_out, [""; 0]);
    // It isn't fetched twice.
    fs::remove_dir_all(repo.dir.path()).unwrap();
    let again = fetcher(cache.path()).fetch(&repo.theme(&old)).unwrap();
    assert_eq!(again.dir, fetched.dir);
    // Nothing else stays behind.
    assert_eq!(fs::read_dir(cache.path()).unwrap().count(), 1);
}

#[test]
fn takes_only_the_folder_of_the_theme() {
    let (repo, cache) = (Repo::new(), tempfile::tempdir().unwrap());
    let commit = repo
        .write("README.md", "x")
        .write("themes/a/index.twig", "a")
        .write("themes/a/css/a.css", "a")
        .write("themes/ab/index.twig", "ab")
        .commit();
    let theme = |folder: &str| Theme {
        folder: Some(folder.into()),
        ..repo.theme(&commit)
    };
    let fetcher = fetcher(cache.path());
    let fetched = fetcher.fetch(&theme("themes/a")).unwrap();
    assert_eq!(names(&fetched.dir), ["css/a.css", "index.twig"]);
    // Another folder of the same commit is another theme.
    let fetched = fetcher.fetch(&theme("themes/ab")).unwrap();
    assert_eq!(names(&fetched.dir), ["index.twig"]);
    let error = format!("{:#}", fetcher.fetch(&theme("themes/b")).unwrap_err());
    assert!(error.contains("no files in the folder"), "{error}");
}

#[test]
fn takes_plain_files_only() {
    let (repo, cache) = (Repo::new(), tempfile::tempdir().unwrap());
    let other = Repo::new();
    other.write("x", "x").commit();
    repo.write("index.twig", "a\r\nb")
        .write("evil.php", "<?php")
        .write("inc/evil.PHTML", "<?php")
        // Git would run these, or change the files, if it were asked to.
        .write(
            ".gitattributes",
            "* text eol=lf filter=lfs ident export-ignore\n",
        )
        .write("id.txt", "$Id$");
    std::os::unix::fs::symlink("/etc/passwd", repo.dir.path().join("link")).unwrap();
    let url = format!("file://{}", other.dir.path().display());
    git(
        repo.dir.path(),
        &["submodule", "--quiet", "add", &url, "sub"],
    );
    let commit = repo.commit();
    let fetched = fetcher(cache.path()).fetch(&repo.theme(&commit)).unwrap();
    assert_eq!(
        names(&fetched.dir),
        [".gitattributes", ".gitmodules", "id.txt", "index.twig"]
    );
    let read = |name: &str| fs::read_to_string(fetched.dir.join(name)).unwrap();
    assert_eq!(
        (read("id.txt"), read("index.twig")),
        ("$Id$".into(), {
            // As the commit has it.
            let out = Command::new("git")
                .args(["cat-file", "blob", &format!("{commit}:index.twig")])
                .current_dir(repo.dir.path())
                .output()
                .unwrap();
            String::from_utf8(out.stdout).unwrap()
        })
    );
    assert_eq!(
        fetched.left_out,
        [
            "evil.php: a PHP file",
            "inc/evil.PHTML: a PHP file",
            "link: a link",
            "sub: a submodule"
        ]
    );
}

#[test]
fn does_not_run_hooks_or_settings() {
    let (repo, cache) = (Repo::new(), tempfile::tempdir().unwrap());
    let mark = cache.path().join("mark");
    let commit = repo.write("index.twig", "a").commit();
    for hook in ["post-checkout", "reference-transaction", "post-merge"] {
        let path = repo.dir.path().join(".git/hooks").join(hook);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, format!("#!/bin/sh\ntouch {}\n", mark.display())).unwrap();
        Command::new("chmod").arg("+x").arg(&path).status().unwrap();
    }
    fetcher(cache.path()).fetch(&repo.theme(&commit)).unwrap();
    assert!(!mark.exists());
}

fn error(fetcher: &Fetcher, theme: &Theme) -> String {
    let error = format!("{:#}", fetcher.fetch(theme).unwrap_err());
    let left = fs::read_dir(&fetcher.cache).map_or(0, |dir| dir.count());
    assert_eq!(left, 0, "something stayed behind: {error}");
    error
}

#[test]
fn only_https_outside_of_tests() {
    let (repo, cache) = (Repo::new(), tempfile::tempdir().unwrap());
    let commit = repo.write("index.twig", "a").commit();
    let mut fetcher = fetcher(cache.path());
    fetcher.protocol = "https";
    let message = error(&fetcher, &repo.theme(&commit));
    assert!(message.contains("'file' not allowed"), "{message}");
}

#[test]
fn a_commit_that_is_not_there() {
    let (repo, cache) = (Repo::new(), tempfile::tempdir().unwrap());
    repo.write("index.twig", "a").commit();
    let message = error(&fetcher(cache.path()), &repo.theme(COMMIT));
    assert!(message.contains("theme \"a\""), "{message}");
}

#[test]
fn has_limits() {
    let repo = Repo::new();
    let noise: String = (0..200_000_u64)
        .map(|n| char::from(b' ' + (n.wrapping_mul(6364136223846793005) >> 40) as u8 % 90))
        .collect();
    let commit = repo.write("index.twig", &noise).write("b", "b").commit();
    for (limits, reason) in [
        (
            Limits {
                files: 1,
                ..Limits::default()
            },
            "more than 1 files",
        ),
        (
            Limits {
                bytes: 1000,
                ..Limits::default()
            },
            "more than 1000 bytes",
        ),
        (
            Limits {
                download: 1000,
                ..Limits::default()
            },
            "larger than 1000 bytes",
        ),
        (
            Limits {
                time: Duration::ZERO,
                ..Limits::default()
            },
            "took longer than",
        ),
    ] {
        let cache = tempfile::tempdir().unwrap();
        let mut fetcher = fetcher(cache.path());
        fetcher.limits = limits;
        let start = Instant::now();
        let message = error(&fetcher, &repo.theme(&commit));
        assert!(message.contains(reason), "{message}");
        assert!(start.elapsed() < Duration::from_secs(20));
    }
}

/// Not a test by itself. `ctrl_c_stops_git_too` runs it in another process.
#[test]
#[ignore = "only for ctrl_c_stops_git_too"]
fn fetches_without_end() {
    let Ok(url) = std::env::var("XTASK_TEST_URL") else {
        return;
    };
    let cache = tempfile::tempdir().unwrap();
    let mut fetcher = fetcher(cache.path());
    fetcher.protocol = "http";
    let theme = Theme {
        name: "a".into(),
        url,
        commit: COMMIT.into(),
        folder: None,
    };
    fetcher.fetch(&theme).unwrap();
}

/// git has to go when the harness does. It runs apart from it, so the terminal
/// doesn't stop it.
#[cfg(unix)]
#[test]
fn ctrl_c_stops_git_too() {
    use std::io::Read;
    // A server which takes the request and never answers.
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/a", server.local_addr().unwrap());
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "fetches_without_end", "--ignored"])
        .env("XTASK_TEST_URL", url)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let (mut git, _) = server.accept().unwrap();
    let pid = child.id().to_string();
    let sent = Command::new("kill").args(["-INT", &pid]).status().unwrap();
    assert!(sent.success());
    let start = Instant::now();
    let status = loop {
        match child.try_wait().unwrap() {
            Some(status) => break status,
            None if start.elapsed() > Duration::from_secs(20) => {
                child.kill().unwrap();
                panic!("it goes on");
            }
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    };
    assert!(!status.success());
    // The connection only ends if git does.
    git.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let end = git.read_to_end(&mut Vec::new());
    assert!(end.is_ok(), "git is still there: {end:?}");
}

#[test]
fn a_licence_can_be_at_the_top_of_the_repository() {
    let (repo, cache) = (Repo::new(), tempfile::tempdir().unwrap());
    let none = repo.write("themes/a/index.twig", "x").commit();
    let one = repo
        .write("License.md", "MIT")
        .write("docs/COPYING", "no")
        .write("LICENSES.csv", "no")
        .commit();
    let two = repo.write("COPYING", "GPL").commit();
    std::os::unix::fs::symlink("index.twig", repo.dir.path().join("LICENSE")).unwrap();
    let link = repo.commit();
    let fetcher = fetcher(cache.path());
    let licence = |commit: &str| {
        let theme = Theme {
            folder: Some("themes/a".into()),
            ..repo.theme(commit)
        };
        let found = fetcher.licences(&theme).unwrap();
        // The second time it comes from the cache.
        assert_eq!(fetcher.licences(&theme).unwrap(), found);
        names(&found)
    };
    assert_eq!(licence(&none), [""; 0]);
    assert_eq!(licence(&one), ["License.md"]);
    assert_eq!(licence(&two), ["COPYING", "License.md"]);
    // A link is no file.
    assert_eq!(licence(&link), ["COPYING", "License.md"]);
}
