//! The sites in `examples/`: they are what newcomers try first, so nothing in
//! them may need a word of explanation.

use std::fs;
use std::path::{Path, PathBuf};

use alola::export::build;
use alola::site::Site;

const PAGES: std::ops::RangeInclusive<usize> = 6..=10;
const MOST_BYTES: u64 = 200_000;
/// How the notes begin that every such site gets if nobody says where it will be.
const HARMLESS: [&str; 2] = [
    "web hosts show 404.html at any address",
    "robots.txt, sitemap.xml: left out, as they need whole addresses",
];

fn examples() -> Vec<PathBuf> {
    let all = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    let entries = fs::read_dir(all)
        .unwrap()
        .map(|entry| entry.unwrap().path());
    let mut sites: Vec<PathBuf> = entries.filter(|path| path.is_dir()).collect();
    sites.sort();
    sites
}

fn size(dir: &Path) -> u64 {
    let entries = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path());
    entries
        .map(|path| {
            if path.is_dir() {
                size(&path)
            } else {
                path.metadata().unwrap().len()
            }
        })
        .sum()
}

#[test]
fn each_example_is_built_without_a_complaint() {
    let sites = examples();
    assert!(!sites.is_empty());
    for root in sites {
        let name = root.file_name().unwrap().to_str().unwrap();
        let site = Site::load(&root).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        assert_eq!(site.warnings, [] as [&str; 0], "{name}");

        for address in [Some("https://example.com/"), None] {
            let out = tempfile::tempdir().unwrap();
            let report = build(&root, out.path(), address);
            assert_eq!(report.error, None, "{name}");
            assert!(report.skipped.is_empty(), "{name}: {:?}", report.skipped);
            // These are harmless: they say what needs an address, and there is none.
            let notes = report.notes.iter().map(|note| note.text.as_str());
            let notes: Vec<&str> = notes
                .filter(|text| {
                    address.is_some() || !HARMLESS.iter().any(|start| text.starts_with(start))
                })
                .collect();
            assert!(notes.is_empty(), "{name}: {notes:?}");
            assert!(
                PAGES.contains(&report.pages.len()),
                "{name}: {} pages",
                report.pages.len()
            );
        }
        assert!(size(&root) < MOST_BYTES, "{name}: {} bytes", size(&root));
    }
}
