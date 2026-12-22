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

/// The lines of long texts that get a warning, as they can end in another way in a
/// list of pages. `files` are those of a site without a theme.
fn changing_ends(files: &[(&str, &str)]) -> Vec<String> {
    let root = tempfile::tempdir().unwrap();
    support::write(root.path(), "themes/default/index.twig", "{{ content }}");
    for (file, text) in files {
        support::write(root.path(), file, text);
    }
    let site = Site::load(root.path()).unwrap();
    let warnings = site.warnings.iter();
    let mut found: Vec<String> = warnings
        .filter(|warning| warning.contains("one line end more or less"))
        .map(|warning| {
            let place = warning
                .split_once(": ")
                .map_or(&**warning, |(place, _)| place);
            place.rsplit('/').next().unwrap().to_owned()
        })
        .collect();
    found.sort();
    found
}

/// Its name, the site's files, and the places with a warning.
type Case<'a> = (&'a str, &'a [(&'a str, &'a str)], &'a [&'a str]);

const SETTINGS: (&str, &str) = (
    "config/config.yml",
    "k1: 1\nk2: 1\nk3: 1\nk4: 1\nk5: 1\nk6: 1\nk7: 1",
);
const HOME: (&str, &str) = ("content/index.md", "---\nTitle: Home\n---\n");
const TEXT: (&str, &str) = ("content/b.md", "---\nDescription: |\n  x\n---\n");
const COMMENTS: &str = "---\n# c\n# c\n# c\n# c\n# c\n# c\nx: 1\n---\n";

/// Real Pico in the container gave each of these pages in a list, on each page of
/// the site and on the 404 page. The text of a page with a warning changed there,
/// and that of the others didn't.
#[test]
fn a_text_that_ends_in_another_way_on_another_page_gets_a_warning() {
    let comments = ("content/a.md", COMMENTS);
    let few = "---\n# c\n# c\n# c\nx: 1\n---\n";
    let broken = "---\n# c\n# c\n# c\n# c\n# c\n# c\nx: \"\n---\n";
    let none: &[&str] = &[];
    let cases: &[Case] = &[
        (
            "comments on another page",
            &[SETTINGS, HOME, TEXT, comments],
            &["b.md:2"],
        ),
        ("no comments", &[SETTINGS, HOME, TEXT], none),
        // No text ends with a line end anyway.
        (
            "short settings",
            &[("config/config.yml", "k: 1"), HOME, TEXT, comments],
            none,
        ),
        // It changes only if Pico reads both before the text. That is up to the
        // order in which the server's disk lists files, as Pico doesn't sort them.
        (
            "comments on two pages",
            &[
                SETTINGS,
                HOME,
                TEXT,
                ("content/a.md", few),
                ("content/c.md", few),
            ],
            &["b.md:2"],
        ),
        (
            "no end of its own",
            &[
                SETTINGS,
                HOME,
                comments,
                ("content/d.md", "---\nDescription: |-\n  x\n---\n"),
            ],
            none,
        ),
        // The blank line gives it an end in any case.
        (
            "a blank line after it",
            &[
                SETTINGS,
                HOME,
                comments,
                ("content/d.md", "---\nDescription: |\n  x\n\n---\n"),
            ],
            none,
        ),
        // Pico reads the 404 page first if a page isn't there.
        (
            "comments in 404.md",
            &[
                SETTINGS,
                ("content/index.md", TEXT.1),
                ("content/404.md", COMMENTS),
            ],
            &["index.md:2"],
        ),
        // It can't be shown, but it is read for the list.
        (
            "comments on a broken page",
            &[SETTINGS, HOME, TEXT, ("content/a.md", broken)],
            &["b.md:2"],
        ),
    ];
    for (name, files, wanted) in cases {
        assert_eq!(changing_ends(files), *wanted, "{name}");
    }
}

/// Without settings, the first page that Pico reads takes their place.
#[test]
fn without_settings_texts_change_with_the_length_of_other_pages() {
    let nested = "---\nDescription:\n  - |\n    x\nz: 1\nw: 1\n---\n";
    let long = "---\nx: 1\ny: 1\nz: 1\nw: 1\nv: 1\n---\n";
    let none: &[&str] = &[];
    let cases: &[Case] = &[
        (
            "the same length",
            &[
                TEXT,
                ("content/index.md", TEXT.1),
                ("content/404.md", TEXT.1),
            ],
            none,
        ),
        // Pico's own 404 page is no longer than these.
        ("no 404.md", &[TEXT, ("content/index.md", TEXT.1)], none),
        (
            "a longer page",
            &[TEXT, ("content/index.md", long)],
            &["b.md:2"],
        ),
        (
            "a longer 404 page",
            &[("content/index.md", TEXT.1), ("content/404.md", long)],
            &["index.md:2"],
        ),
        (
            "a shorter page",
            &[
                ("content/index.md", nested),
                ("content/a.md", "---\nx: 1\n---\n"),
                ("content/404.md", long),
            ],
            &["index.md:3"],
        ),
        (
            "only longer pages",
            &[
                ("content/index.md", nested),
                ("content/a.md", long),
                ("content/404.md", long),
            ],
            none,
        ),
        (
            "a longer page that is broken",
            &[
                TEXT,
                ("content/index.md", "no front matter"),
                ("content/a.md", "---\nx: 1\ny: 1\nz: 1\nw: 1\nv: \"\n---\n"),
            ],
            &["b.md:2"],
        ),
    ];
    for (name, files, wanted) in cases {
        assert_eq!(changing_ends(files), *wanted, "{name}");
    }
    // Every page that can be shown is read before the broken one.
    let broken = "---\nx: 1\ny: 1\nz: 1\nw: 1\nv: \"\n---\n";
    assert!(changing_ends(&[TEXT, HOME, ("content/a.md", broken)]).is_empty());
}

#[test]
fn only_a_few_changing_texts_are_named() {
    let names: Vec<String> = (0..300).map(|at| format!("content/p{at}.md")).collect();
    let mut files = vec![SETTINGS, HOME, ("content/a.md", COMMENTS)];
    files.extend(names.iter().map(|name| (&**name, TEXT.1)));
    let found = changing_ends(&files);
    assert_eq!(found.len(), 6, "{found:?}");
    let is_count = |line: &&String| line.starts_with("295 more pages have the same");
    assert_eq!(found.iter().filter(is_count).count(), 1, "{found:?}");
}
