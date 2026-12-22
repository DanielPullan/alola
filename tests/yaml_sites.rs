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

/// In a list, real Pico gives `b` and `c` with a line end on all pages but `/a`, or
/// without settings on none but `/b`, where only `c` has one.
#[test]
fn a_text_that_ends_in_another_way_on_another_page_gets_a_warning() {
    let warned = |settings: Option<&str>, more: &[(&str, &str)]| {
        let root = tempfile::tempdir().unwrap();
        let write = |file: &str, text: &str| support::write(root.path(), file, text);
        write("themes/default/index.twig", "{{ content }}");
        if let Some(settings) = settings {
            write("config/config.yml", settings);
            write("themes/default/pico-theme.yml", "api_version: 3\n");
        }
        write("content/index.md", "---\nTitle: Home\n---\n");
        write("content/b.md", "---\nx: 1\nDescription: |\n  x\n---\n");
        write("content/c.md", "---\nDescription: |\n  x\n---\n");
        write("content/d.md", "---\nDescription: |-\n  x\n---\n");
        for (file, text) in more {
            write(file, text);
        }
        let site = Site::load(root.path()).unwrap();
        let warnings = site.warnings.iter();
        let warnings = warnings.filter(|warning| warning.contains("one line end more or less"));
        let mut names: Vec<String> = warnings
            .map(|warning| {
                let (file, _) = warning.split_once(": ").unwrap();
                file.rsplit('/').next().unwrap().to_owned()
            })
            .collect();
        names.sort();
        names
    };
    let settings = "k1: 1\nk2: 1\nk3: 1\nk4: 1\nk5: 1\nk6: 1\nk7: 1";
    let comments = [(
        "content/a.md",
        "---\n# c\n# c\n# c\n# c\n# c\n# c\nx: 1\n---\n",
    )];
    assert_eq!(warned(Some(settings), &comments), ["b.md:3", "c.md:2"]);
    assert_eq!(warned(None, &comments), ["b.md:3", "c.md:2"]);
    // No page leaves out a line.
    assert!(warned(Some(settings), &[]).is_empty());
    // The settings are so short that no text ends with a line end anyway.
    assert!(warned(Some("k1: 1"), &comments).is_empty());
}
