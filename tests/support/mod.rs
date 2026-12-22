//! Makes sites and renders templates with the real environment.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::OnceLock;

use alola::site::{PageRequest, PageResponse, Site};
use alola::theme::ThemeEnv;
use minijinja::{Value, context};
use tempfile::TempDir;

/// Makes a site of these files. It needs a theme, so it gets an empty one.
pub fn folder(files: &[(&str, &str)]) -> TempDir {
    let root = tempfile::tempdir().unwrap();
    write(root.path(), "themes/default/index.twig", "{{ content }}");
    write(
        root.path(),
        "themes/default/pico-theme.yml",
        "api_version: 3",
    );
    write(
        root.path(),
        "content/index.md",
        "---\nTitle: Home\n---\nWelcome",
    );
    for (name, text) in files {
        write(root.path(), name, text);
    }
    root
}

pub fn write(root: &Path, name: &str, text: &str) {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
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
    context! {
        t => true,
        f => false,
        n => Value::from(()),
        nothing => Value::from(()),
        two => 2.0,
        word => "word",
        html => "<b>",
        lines => "a\n<",
        zero => 0,
        text0 => "0",
        list => ["a", "b", "c"],
        map => BTreeMap::from([("k1", "v1"), ("k2", "v2")]),
        deep => context! { a => context! { b => "c" } },
        o => "context",
    }
}

/// A site with a few pages, for templates that need one.
pub fn small_site() -> &'static Site {
    static SITE: OnceLock<Site> = OnceLock::new();
    SITE.get_or_init(|| {
        site(&[
            ("content/sub/index.md", "---\nTitle: Sub\nRank: 2\n---\nSub"),
            (
                "content/sub/page.md",
                "---\nTitle: Page\nRank: 1\n---\n*Hi* %meta.title%",
            ),
            ("content/2020.md", "---\nTitle: Year\n---\nYear"),
            ("content/_meta.md", "---\nLogo: l.png\n---\n"),
        ])
    })
}

/// Renders the first file for the page `url` of `site`. An error is given as
/// its text.
pub fn render_at(site: &Site, url: &str, files: &[(&str, &str)], escapes: bool) -> String {
    let theme = match ThemeEnv::from_sources(files, escapes) {
        Ok(theme) => theme,
        Err(errors) => panic!("{files:?}\n{}", errors[0]),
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
