//! The themes in `themes/` and those of the example sites, each with the blog that `alola new` makes.
#![cfg(unix)]

mod support;

use std::fs;
use std::path::{Path, PathBuf};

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

/// The folder of each theme and the one that it is in.
fn all() -> Vec<(&'static str, PathBuf)> {
    let top = Path::new(env!("CARGO_MANIFEST_DIR"));
    let folders = [
        "themes",
        "examples/journal/themes",
        "examples/portfolio/themes",
        "examples/techblog/themes",
    ];
    let entries = folders.into_iter().flat_map(|folder| {
        let entries = fs::read_dir(top.join(folder)).unwrap();
        entries.map(move |entry| (folder, entry.unwrap().path()))
    });
    let all: Vec<_> = entries.filter(|(_, from)| from.is_dir()).collect();
    assert_eq!(all.len(), 12);
    all
}

/// The blog of `alola new` with the theme in the folder `from`.
fn blog(from: &Path, root: &Path) {
    let top = Path::new(env!("CARGO_MANIFEST_DIR"));
    let name = from.file_name().unwrap().to_str().unwrap();
    copy(&top.join("starter"), root);
    copy(from, &root.join("themes").join(name));
    let config = root.join("config/config.yml");
    let text = fs::read_to_string(&config).unwrap();
    let old = text.lines().find(|line| line.starts_with("theme:"));
    let text = text.replacen(old.unwrap(), &format!("theme: {name}"), 1);
    fs::write(&config, text).unwrap();
}

#[test]
fn each_writes_dates_as_the_site_does() {
    // Each way in which one of them writes 9 December 2026 by itself.
    let own = [
        "9 December",
        "9 Dec 2026",
        "</b> Dec 2026",
        "09/12/2026",
        "09.12.2026",
    ];
    for (_, from) in all() {
        let name = from.file_name().unwrap().to_str().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("blog");
        blog(&from, &root);
        let post = root.join("content/blog/first-post.md");
        let text = fs::read_to_string(&post).unwrap();
        fs::write(&post, text.replace("2026-12-01", "2026-12-09")).unwrap();
        let config = root.join("config/config.yml");
        let text = fs::read_to_string(&config).unwrap();
        let line = "date_format: \"%d.%m.%Y\"\n";
        assert!(text.contains(line));
        let made = |setting: &str| -> String {
            fs::write(&config, text.replace(line, setting)).unwrap();
            let site = Site::load(&root).unwrap();
            let urls = ["/", "/blog", "/blog/first-post", "/tags/writing"];
            urls.map(|url| get(&site, url).body).concat()
        };
        let with = made("date_format: \"the %-d. in %B of %Y\"\n");
        assert!(with.contains("the 9. in December of 2026"), "{name}");
        for own in own {
            assert!(!with.contains(own), "{name} still writes {own}");
        }
        // Those that never had one of their own write it as Pico does.
        let without = made("");
        assert_eq!(
            without.contains("12/09/26 00:00:00"),
            !own.iter().any(|own| without.contains(own)),
            "{name}"
        );
    }
}

#[test]
fn each_works_with_a_new_blog() {
    let top = Path::new(env!("CARGO_MANIFEST_DIR"));
    let page = fs::read_to_string(top.join("docs/themes.md")).unwrap();
    for (folder, from) in all() {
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
        blog(&from, &root);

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
}
