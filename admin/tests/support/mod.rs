//! Makes sites and opens them, with a folder of the app's own for each test.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use alola_admin::pages;
use alola_admin::sites::Open;
use alola_admin::state::State;
use serde_json::Value;
use tempfile::TempDir;

pub struct Fixture {
    /// Its folder `site` has the site, and `state` is the app's.
    pub folder: TempDir,
    pub site: Arc<Open>,
}

pub const THEME: &[(&str, &str)] = &[
    (
        "themes/default/index.twig",
        "{{ meta.title }}|{{ content }}",
    ),
    ("themes/default/pico-theme.yml", "api_version: 3"),
    ("content/index.md", "---\nTitle: Home\n---\nWelcome"),
];

pub fn write(root: &Path, name: &str, text: &str) {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

pub fn fixture(files: &[(&str, &str)]) -> Fixture {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().join("site");
    for (name, text) in THEME.iter().chain(files) {
        write(&root, name, text);
    }
    let state = State::at(folder.path().join("state")).unwrap();
    let site = Open::at(&state, root.to_str().unwrap()).unwrap();
    Fixture {
        folder,
        site: Arc::new(site),
    }
}

impl Fixture {
    pub fn text(&self, name: &str) -> String {
        fs::read_to_string(self.site.root.join(name)).unwrap()
    }

    pub fn write(&self, name: &str, text: &str) {
        write(&self.site.root, name, text);
    }

    pub fn has(&self, name: &str) -> bool {
        self.site.root.join(name).symlink_metadata().is_ok()
    }

    pub fn seen(&self, file: &str) -> String {
        let page = pages::get(&self.site, file).unwrap();
        page["seen"].as_str().unwrap().to_owned()
    }

    pub fn state(&self, file: &str) -> String {
        let all = pages::list(&self.site).unwrap();
        let pages = all["pages"].as_array().unwrap();
        let page = pages.iter().find(|page| page["file"] == file);
        text_of(&page.unwrap_or_else(|| panic!("no {file}"))["state"])
    }

    /// Every file of the site with its bytes.
    pub fn all(&self) -> BTreeMap<String, Vec<u8>> {
        all_in(&self.site.root)
    }
}

pub fn all_in(folder: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![folder.to_owned()];
    while let Some(next) = folders.pop() {
        for entry in fs::read_dir(next).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                folders.push(path);
            } else {
                let name = alola::shown_path(path.strip_prefix(folder).unwrap());
                found.insert(name, fs::read(&path).unwrap_or_default());
            }
        }
    }
    found
}

pub fn text_of(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}
