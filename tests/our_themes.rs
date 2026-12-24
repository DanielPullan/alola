//! The themes in `themes/` and those of the example sites, each with the blog that `alola new` makes.
#![cfg(unix)]

mod support;

use std::fs;
use std::path::Path;

use alola::export::build;
use alola::site::Site;
use support::get;

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let to = to.join(entry.file_name());
        match entry.file_type().unwrap().is_dir() {
            true => copy(&entry.path(), &to),
            false => drop(fs::copy(entry.path(), to).unwrap()),
        }
    }
}

#[test]
fn each_works_with_a_new_blog() {
    let top = Path::new(env!("CARGO_MANIFEST_DIR"));
    let page = fs::read_to_string(top.join("docs/themes.md")).unwrap();
    let mut count = 0;
    let folders = [
        "themes",
        "examples/journal/themes",
        "examples/portfolio/themes",
        "examples/techblog/themes",
    ];
    let entries = folders.iter().flat_map(|folder| {
        let entries = fs::read_dir(top.join(folder)).unwrap();
        entries.map(move |entry| (folder, entry.unwrap().path()))
    });
    for (folder, from) in entries {
        if !from.is_dir() {
            continue;
        }
        count += 1;
        let name = from.file_name().unwrap().to_str().unwrap();
        assert!(from.join("README.md").is_file(), "{name}");
        let listed = [
            format!("../{folder}/{name}/README.md"),
            format!("pictures/themes/{name}.jpg"),
        ];
        assert!(listed.iter().all(|part| page.contains(part)), "{name}");
        let picture = top.join(format!("docs/pictures/themes/{name}.jpg"));
        assert!(picture.is_file(), "{name}");

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("blog");
        copy(&top.join("starter"), &root);
        copy(&from, &root.join("themes").join(name));
        let config = root.join("config/config.yml");
        let text = fs::read_to_string(&config).unwrap();
        let old = text.lines().find(|line| line.starts_with("theme:"));
        let text = text.replacen(old.unwrap(), &format!("theme: {name}"), 1);
        fs::write(&config, text).unwrap();

        let site = Site::load(&root).unwrap();
        assert_eq!(site.warnings, [] as [&str; 0], "{name}");
        let post = get(&site, "/blog/first-post").body;
        assert!(post.contains("How to write a post"), "{name}: {post}");
        assert!(post.contains("A post is a file in"), "{name}: {post}");
        let typed = get(&site, "/search?q=%22%3E%3Cscript%3Ealert(1)").body;
        assert!(!typed.contains("<script>alert"), "{name}: {typed}");
        let found = get(&site, "/search?q=quotation").body;
        assert!(found.contains("/blog/first-post"), "{name}: {found}");

        let out = tempfile::tempdir().unwrap();
        let report = build(&root, out.path(), Some("https://example.com/notes/"));
        assert_eq!(report.error, None, "{name}");
        assert!(report.skipped.is_empty(), "{name}: {:?}", report.skipped);
        let notes: Vec<&str> = report.notes.iter().map(|note| &*note.text).collect();
        // The two of any blog in a folder of a host that has a feed.
        assert_eq!(notes.len(), 2, "{name}: {notes:?}");
    }
    assert_eq!(count, 12);
}
