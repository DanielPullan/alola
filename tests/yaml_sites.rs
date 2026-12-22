//! Compares whole sites with what Pico gave, in `corpus/yaml/sites-pico.json`.
//! Pico reads all settings and front matter with one YAML parser, which counts
//! lines from file to file. That decides how a long text at the end of one ends.

mod support;

use std::collections::BTreeMap;

use alola::site::Site;

type Texts = BTreeMap<String, BTreeMap<String, String>>;

#[test]
fn long_texts_end_as_in_pico_after_other_files() {
    let sites: Texts = serde_json::from_str(include_str!("../corpus/yaml/sites.json")).unwrap();
    let pico: Texts = serde_json::from_str(include_str!("../corpus/yaml/sites-pico.json")).unwrap();
    assert_eq!(sites.len(), pico.len());
    let mut wrong = Vec::new();
    for (name, files) in sites {
        let root = tempfile::tempdir().unwrap();
        for (file, text) in &files {
            support::write(root.path(), file, text);
        }
        let site = Site::load(root.path()).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        for (page, wanted) in &pico[&name] {
            let found = support::get(&site, &format!("/{page}")).body;
            if found != *wanted {
                wrong.push(format!("{name}/{page}: Pico {wanted}, Alola {found}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
