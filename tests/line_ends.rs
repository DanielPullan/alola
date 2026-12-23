//! Editors on Windows end lines with `\r\n`. A site has the same pages then.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use alola::export::build;
use alola::site::Site;

/// Copies a folder. Each text in it gets the line ends of Windows if `is_windows`.
fn copy(from: &Path, to: &Path, is_windows: bool) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let new = to.join(path.file_name().unwrap());
        if path.is_dir() {
            copy(&path, &new, is_windows);
            continue;
        }
        match fs::read_to_string(&path) {
            Ok(text) if is_windows => fs::write(new, text.replace('\n', "\r\n")).unwrap(),
            _ => drop(fs::copy(&path, new).unwrap()),
        }
    }
}

/// The files that Alola makes, without the `\r` that a template or a page brings along.
fn made(site: &Path, out: &Path) -> BTreeMap<String, String> {
    let report = build(site, out, Some("https://x.example/"));
    assert_eq!(report.error, None);
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    let files = report.pages.iter().map(|page| &page.file);
    files
        .chain(&report.made)
        .map(|name| {
            let text = fs::read_to_string(out.join(name)).unwrap_or_default();
            (name.clone(), text.replace('\r', ""))
        })
        .collect()
}

#[test]
fn a_site_with_the_line_ends_of_windows_has_the_same_pages() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut sites = vec![root.join("starter")];
    let examples = fs::read_dir(root.join("examples")).unwrap();
    let examples = examples.map(|entry| entry.unwrap().path());
    sites.extend(examples.filter(|path| path.join("content").is_dir()));
    assert!(sites.len() > 1);
    for site in sites {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        copy(&site, &at("unix"), false);
        copy(&site, &at("windows"), true);
        let index = fs::read_to_string(at("windows").join("content/index.md")).unwrap();
        assert!(index.contains("\r\n"));
        let titles = |name: &str| -> Vec<String> {
            let site = Site::load(&at(name)).unwrap();
            site.pages.iter().map(|page| page.title.clone()).collect()
        };
        assert_eq!(titles("unix"), titles("windows"));
        let (wanted, got) = (
            made(&at("unix"), &at("out-unix")),
            made(&at("windows"), &at("out-windows")),
        );
        assert!(wanted.keys().eq(got.keys()));
        for (name, text) in &wanted {
            assert_eq!(text, &got[name], "{name} of {}", site.display());
        }
    }
}
