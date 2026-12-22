//! The files in `corpus/` fit together and fit Alola.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use xtask::corpus::{Corpus, ThemeFiles};
use xtask::known::parse_known;
use xtask::markdown::{self, Case};
use xtask::site::SampleSite;
use xtask::themes::parse_themes;
use xtask::twig_cases;

fn root() -> PathBuf {
    let own = Path::new(env!("CARGO_MANIFEST_DIR"));
    own.parent().unwrap().to_owned()
}

/// Raise these when the Markdown gets better. Never lower them.
#[test]
fn markdown_gets_no_worse() {
    let cases = markdown::load(&root()).unwrap();
    println!("Markdown: {}", markdown::score(&cases));
    let count = |is: fn(&Case) -> bool| cases.iter().filter(|case| is(case)).count();
    let (same, exact) = (count(Case::is_same_page), count(Case::is_exact));
    assert_eq!(cases.len(), 104);
    assert!(same >= 69, "{same} are the same, and it was 69");
    assert!(exact >= 67, "{exact} are exactly the same, and it was 67");
}

#[test]
fn the_twig_cases_are_those_of_the_tests() {
    let file = fs::read_to_string(root().join(twig_cases::FILE)).unwrap_or_default();
    assert!(
        file == twig_cases::export().unwrap(),
        "{} is old; run `cargo xtask twig-cases`",
        twig_cases::FILE
    );
}

#[test]
fn the_lists_can_be_read() {
    let corpus = root().join("corpus");
    let read = |name: &str| fs::read_to_string(corpus.join(name)).unwrap();
    let themes = parse_themes(&read("themes.txt")).unwrap();
    assert!(themes.iter().any(|theme| theme.name == "default"));
    let known = parse_known(&read("known-differences.json")).unwrap();
    let site = SampleSite::load(&corpus.join("sites/demo")).unwrap();
    for known in known {
        let page = known.page.as_ref();
        let is_there = page.is_none_or(|page| site.pages.iter().any(|p| p.url == *page));
        assert!(is_there, "{}: pages.txt has no {page:?}", known.id);
    }
}

/// The files of the sample site as pages are named, such as `guides/first`.
fn page_files(dir: &Path, before: &str, out: &mut BTreeSet<String>) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let name = format!("{before}{}", entry.file_name().to_str().unwrap());
        if entry.path().is_dir() {
            page_files(&entry.path(), &format!("{name}/"), out);
        } else {
            out.insert(name.strip_suffix(".md").unwrap().to_owned());
        }
    }
}

/// So that no page is written and then forgotten in `pages.txt`.
#[test]
fn each_page_of_the_sample_site_is_asked_for() {
    let site = SampleSite::load(&root().join("corpus/sites/demo")).unwrap();
    let mut files = BTreeSet::new();
    page_files(&site.dir.join("content"), "", &mut files);
    let tree = alola::content::ContentTree::scan(&site.dir.join("content"), ".md").unwrap();
    for page in &site.pages {
        if let alola::content::Resolution::Page(file) = tree.resolve(&page.url) {
            files.remove(&file.id);
        }
    }
    // These are never pages by themselves.
    let rest: Vec<&str> = files.iter().map(String::as_str).collect();
    assert_eq!(
        rest,
        [
            "404",
            "_drafts/plan",
            "_meta",
            "_private",
            "both",
            "guides/404"
        ]
    );
}

/// Alola can make every page of the sample site, with Pico's default theme and
/// with ours.
#[test]
fn the_sample_site_works() {
    let site = SampleSite::load(&root().join("corpus/sites/demo")).unwrap();
    let stage = tempfile::tempdir().unwrap();
    let theme = |name: &str, dir: PathBuf| ThemeFiles {
        name: name.into(),
        dir,
        commit: None,
        is_own: true,
        by_name: false,
        notes: Vec::new(),
    };
    let themes = [
        theme(
            "default",
            root().join("tests/fixtures/site_basic/themes/default"),
        ),
        theme("demo", site.dir.join("themes/demo")),
    ];
    let corpus = Corpus {
        site,
        cache: stage.path().to_owned(),
        known: Vec::new(),
    };
    let (text, is_fine) = corpus.alola_only(&themes).unwrap();
    assert!(is_fine, "{text}");
    // Ours uses all of its templates, so it can pass.
    assert!(!text.contains("no page uses"), "{text}");
}
