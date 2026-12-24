//! Makes sites and renders templates with the real environment.
#![allow(dead_code)]

pub mod twig_cases;

use std::fs;
use std::io;
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use alola::site::{PageRequest, PageResponse, Site};
use alola::theme::ThemeEnv;
use minijinja::{Value, context};
use serde_json::Value as Json;
use tempfile::TempDir;

use twig_cases::{BASE_SITE, SMALL_SITE, VARIABLES};

/// Makes a site of these files. It needs a theme, so it gets an empty one.
pub fn folder(files: &[(&str, &str)]) -> TempDir {
    let root = tempfile::tempdir().unwrap();
    for (name, text) in BASE_SITE.iter().chain(files) {
        write(root.path(), name, text);
    }
    root
}

pub fn write(root: &Path, name: &str, text: &str) {
    let path = root.join(name);
    patiently(|| {
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(&path, text)
    });
}

/// Changes something on the disk. Windows refuses to move or delete what another
/// program has open, and even a folder with such a file in it. Here that is the site
/// being read, or a virus scanner, so it passes.
pub fn patiently(change: impl Fn() -> io::Result<()>) {
    let start = Instant::now();
    while let Err(e) = change() {
        let may_pass = cfg!(windows) && start.elapsed() < Duration::from_secs(20);
        assert!(may_pass, "{e}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The time that something may take, given for Linux and macOS. Files are much slower
/// on Windows. That nothing takes far too long is seen on the others.
pub fn at_most(seconds: f64) -> Duration {
    let slower = if cfg!(windows) { 5.0 } else { 1.0 };
    Duration::from_secs_f64(seconds * slower)
}

/// A path as Alola writes it, with `/` on every system.
pub fn shown(path: &Path) -> String {
    let path = path.display().to_string();
    match cfg!(windows) {
        true => path.replace('\\', "/"),
        false => path,
    }
}

pub fn site(files: &[(&str, &str)]) -> Site {
    let root = folder(files);
    Site::load(root.path()).unwrap_or_else(|e| panic!("{e:#}"))
}

/// A request to the host `x`, with a query after a `?`.
pub fn request(url: &str) -> PageRequest {
    let (path, query) = match url.split_once('?') {
        Some((path, query)) => (path, Some(query.to_owned())),
        None => (url, None),
    };
    PageRequest {
        path: path.into(),
        query,
        host: "x".into(),
        https: false,
    }
}

pub fn get(site: &Site, url: &str) -> PageResponse {
    site.handle(&request(url))
}

/// The variables that the tests use besides Pico's.
pub fn variables() -> Value {
    value(serde_json::from_str(VARIABLES).unwrap())
}

fn value(json: Json) -> Value {
    match json {
        Json::Null => Value::from(()),
        Json::Bool(b) => b.into(),
        Json::Number(n) => match n.as_i64() {
            Some(n) => n.into(),
            None => n.as_f64().unwrap().into(),
        },
        Json::String(s) => s.into(),
        Json::Array(list) => list.into_iter().map(value).collect(),
        Json::Object(map) => Value::from_pairs(map.into_iter().map(|(k, v)| (k, value(v)))),
    }
}

/// A site with a few pages, for templates that need one.
pub fn small_site() -> &'static Site {
    static SITE: OnceLock<Site> = OnceLock::new();
    SITE.get_or_init(|| site(SMALL_SITE))
}

/// Renders the first file for the page `url` of `site`. An error is given as
/// its text.
pub fn render_at(site: &Site, url: &str, files: &[(&str, &str)], escapes: bool) -> String {
    let theme = match ThemeEnv::from_sources(files, escapes) {
        Ok(theme) => theme,
        Err(errors) => return format!("refused: {}", errors[0]),
    };
    let pico = site.context(&request(url)).unwrap();
    theme
        .render(files[0].0, context! { ..variables(), ..pico })
        .unwrap_or_else(|e| format!("{e:#}"))
}

pub fn render(source: &str) -> String {
    render_at(small_site(), "/", &[("a.twig", source)], true)
}

/// Checks each source against what it prints. A wanted text that starts with
/// `!` is part of an error.
pub fn check(rows: &[(&str, &str)]) {
    let mut wrong = Vec::new();
    for (source, wanted) in rows {
        let got = render(source);
        let is_right = match wanted.strip_prefix('!') {
            Some(part) => got.starts_with("a.twig:1: ") && got.contains(part),
            None => got == *wanted,
        };
        if !is_right {
            wrong.push(format!("{source}\n  want {wanted:?}\n  got  {got:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// All files of the site, to see that nothing else has changed.
pub fn files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut all = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        match path.is_dir() {
            true => all.extend(files(&path)),
            false => all.push((shown(&path), fs::read(&path).unwrap())),
        }
    }
    all.sort();
    all
}
