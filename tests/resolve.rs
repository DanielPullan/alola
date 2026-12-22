use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

use alola::content::{ContentTree, Resolution, safe_url_segments};

fn t() -> ContentTree {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/site_basic/content");
    ContentTree::scan(&root, ".md").unwrap()
}

/// A content folder made for one test, holding these files.
fn temp(files: &[&str]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for file in files {
        let path = dir.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "text").unwrap();
    }
    dir
}

fn scan(dir: &Path) -> ContentTree {
    ContentTree::scan(dir, ".md").unwrap()
}

fn ids(tree: &ContentTree) -> Vec<&str> {
    tree.files.iter().map(|f| f.id.as_str()).collect()
}

fn assert_page(found: &Resolution, id: &str) {
    match found {
        Resolution::Page(page) => assert_eq!(page.id, id),
        other => panic!("expected page {id}, got {other:?}"),
    }
}

fn assert_404_page(found: &Resolution, id: &str) {
    match found {
        Resolution::NotFound {
            error_page: Some(page),
        } => assert_eq!(page.id, id),
        other => panic!("expected 404 page {id}, got {other:?}"),
    }
}

#[test]
fn root_is_index() {
    assert_page(&t().resolve("/"), "index");
    assert_page(&t().resolve(""), "index");
}

#[test]
fn plain_page() {
    assert_page(&t().resolve("/about"), "about");
}

#[test]
fn folder_index() {
    assert_page(&t().resolve("/sub"), "sub/index");
}

#[test]
fn nested_page() {
    assert_page(&t().resolve("/sub/page"), "sub/page");
}

#[test]
fn folder_wins_over_file() {
    assert_page(&t().resolve("/both"), "both/index");
}

#[test]
fn file_is_used_when_folder_has_no_index() {
    let dir = temp(&["x.md", "x/other.md"]);
    assert_page(&scan(dir.path()).resolve("/x"), "x");
}

#[test]
fn extra_slashes_and_dots_are_ignored() {
    assert_page(&t().resolve("/sub/"), "sub/index");
    assert_page(&t().resolve("//sub/./page"), "sub/page");
}

#[test]
fn nearest_404_used() {
    assert_404_page(&t().resolve("/sub/nope"), "sub/404");
    assert_404_page(&t().resolve("/sub/nope/deeper"), "sub/404");
}

#[test]
fn root_404_fallback() {
    assert_404_page(&t().resolve("/nope"), "404");
}

#[test]
fn folder_without_index_uses_its_own_404() {
    let dir = temp(&["404.md", "x/404.md"]);
    assert_404_page(&scan(dir.path()).resolve("/x"), "x/404");
}

#[test]
fn no_404_page() {
    let dir = temp(&["index.md"]);
    assert!(matches!(
        scan(dir.path()).resolve("/nope"),
        Resolution::NotFound { error_page: None }
    ));
}

#[test]
fn very_long_missing_path_uses_the_nearest_404() {
    let rest = "/a".repeat(32 * 1024);
    assert_404_page(&t().resolve(&format!("/sub{rest}")), "sub/404");
    assert_404_page(&t().resolve(&rest), "404");

    // The deepest 404 is as deep as any file, and is still found.
    let dir = temp(&["404.md", "x/y/404.md"]);
    let tree = scan(dir.path());
    assert_404_page(&tree.resolve(&format!("/x/y{rest}")), "x/y/404");
    assert_404_page(&tree.resolve(&format!("/x{rest}")), "404");
}

#[test]
fn error_pages_are_not_served_as_pages() {
    assert_404_page(&t().resolve("/404"), "404");
    assert_404_page(&t().resolve("/sub/404"), "sub/404");
}

#[test]
fn underscore_is_not_served() {
    assert_404_page(&t().resolve("/_hidden"), "404");
    let dir = temp(&["_d/index.md", "_d/x.md", "s/_x.md"]);
    let tree = scan(dir.path());
    for p in ["/_d", "/_d/x", "/s/_x"] {
        assert!(
            matches!(tree.resolve(p), Resolution::NotFound { .. }),
            "{p}"
        );
    }
}

#[test]
fn unicode_and_spaces() {
    assert_page(&t().resolve("/caf%C3%A9"), "café");
    assert_page(&t().resolve("/my%20page"), "my page");
    assert_page(&t().resolve("/my page"), "my page");
}

#[test]
fn composed_and_decomposed_names_match() {
    let composed = "caf\u{e9}";
    let decomposed = "cafe\u{301}";
    for (on_disk, asked) in [(composed, "cafe%CC%81"), (decomposed, "caf%C3%A9")] {
        let dir = temp(&[&format!("{on_disk}/index.md"), &format!("{on_disk}/404.md")]);
        let tree = scan(dir.path());
        assert_page(
            &tree.resolve(&format!("/{asked}")),
            &format!("{on_disk}/index"),
        );
        assert_404_page(
            &tree.resolve(&format!("/{asked}/nope")),
            &format!("{on_disk}/404"),
        );
    }
}

#[test]
fn traversal_rejected() {
    // The link's target is real, so only the checks keep it out.
    let outside = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/outside.md");
    let link =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/site_basic/content/escape.md");
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(
        fs::read_to_string(&link).unwrap(),
        fs::read_to_string(outside).unwrap()
    );

    let tree = t();
    for p in [
        "/../Cargo",
        "/%2e%2e/Cargo",
        "/sub%2f..%2f..%2fCargo",
        "/sub%2fpage",
        "/sub/../about",
        "/%2e%2e/%2e%2e/outside",
        "/a\0b",
        "/about%00",
        "/%ff",
        "/escape",
    ] {
        assert_404_page(&tree.resolve(p), "404");
    }
}

#[test]
fn decoded_paths_split_on_slashes() {
    assert_page(&t().resolve_decoded("sub/page"), "sub/page");
    assert_page(&t().resolve_decoded(""), "index");
    assert_page(&t().resolve_decoded("my page"), "my page");
    for p in ["../outside", "sub/../about", "a\0b", "_hidden", "sub/404"] {
        assert!(
            matches!(t().resolve_decoded(p), Resolution::NotFound { .. }),
            "{p}"
        );
    }
    // It is not decoded a second time.
    assert_404_page(&t().resolve_decoded("my%20page"), "404");
}

#[test]
fn url_segments() {
    let ok = |p| safe_url_segments(p).unwrap();
    assert_eq!(ok("/a//./my%20b/_c"), ["a", "my b", "_c"]);
    assert_eq!(ok("/100%/%zz/a+b"), ["100%", "%zz", "a+b"]);
    assert_eq!(ok("/%252e%252e"), ["%2e%2e"]);
    for p in ["/..", "/.%2E", "/a%2Fb", "/%00", "/%c3"] {
        assert_eq!(safe_url_segments(p), None, "{p}");
    }
}

#[test]
fn scan_lists_every_page_in_a_stable_order() {
    assert_eq!(
        ids(&t()),
        [
            "404",
            "_hidden",
            "about",
            "both",
            "both/index",
            "café",
            "index",
            "my page",
            "sub/404",
            "sub/index",
            "sub/page",
        ]
    );
    let about = t().files.into_iter().find(|f| f.id == "about").unwrap();
    assert_eq!(about.path, t().root.join("about.md"));
}

#[test]
fn scan_skips_what_pico_skips() {
    let dir = temp(&[
        "index.md",
        ".dot.md",
        ".git/x.md",
        "old~/x.md",
        "old#/x.md",
        "notes.txt",
        "upper.MD",
        "index.md~",
    ]);
    assert_eq!(ids(&scan(dir.path())), ["index"]);
}

#[test]
fn links_inside_are_skipped_but_the_root_may_be_one() {
    let dir = temp(&["real/index.md", "elsewhere/secret.md"]);
    symlink("../elsewhere", dir.path().join("real/linked")).unwrap();
    symlink("index.md", dir.path().join("real/again.md")).unwrap();
    symlink("real", dir.path().join("content")).unwrap();
    let tree = scan(&dir.path().join("content"));
    assert_eq!(ids(&tree), ["index"]);
    assert_page(&tree.resolve("/"), "index");
}

#[test]
fn missing_content_folder_is_an_error_naming_it() {
    let dir = temp(&[]);
    let missing = dir.path().join("nowhere");
    let error = ContentTree::scan(&missing, ".md").unwrap_err();
    assert!(format!("{error:#}").contains("nowhere"), "{error:#}");
}

#[test]
fn a_link_that_is_skipped_gives_a_warning() {
    let dir = temp(&["real/index.md", "real/a.txt", "elsewhere/secret.md"]);
    let link = |target: &str, name: &str| symlink(target, dir.path().join(name)).unwrap();
    link("../elsewhere", "real/linked");
    link("index.md", "real/again.md");
    link("nowhere.md", "real/broken.md");
    // These are no pages, linked or not.
    link("a.txt", "real/b.txt");
    link("../elsewhere", "real/.hidden");
    link("real", "content");
    let tree = scan(&dir.path().join("content"));
    assert_eq!(tree.warnings.len(), 3, "{:?}", tree.warnings);
    for (warning, name) in tree
        .warnings
        .iter()
        .zip(["again.md", "broken.md", "linked"])
    {
        assert!(warning.contains(&format!("content/{name}: ")), "{warning}");
        assert!(warning.contains("link"), "{warning}");
    }
}

#[test]
fn many_links_do_not_flood_the_log() {
    let dir = temp(&["index.md"]);
    for n in 0..100 {
        symlink("index.md", dir.path().join(format!("{n:02}.md"))).unwrap();
    }
    let tree = scan(dir.path());
    assert_eq!(tree.warnings.len(), 11, "{:?}", tree.warnings);
    assert!(tree.warnings[0].contains("00.md"), "{:?}", tree.warnings);
    assert!(tree.warnings[10].contains("90 more"), "{:?}", tree.warnings);
}

// macOS does not allow such names to be made.
#[cfg(target_os = "linux")]
#[test]
fn a_page_name_that_is_not_utf8_is_skipped_with_a_warning() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let dir = temp(&["index.md"]);
    let odd = |name: &[u8]| dir.path().join(OsStr::from_bytes(name));
    fs::write(odd(b"caf\xe9.txt"), "").unwrap();
    let tree = scan(dir.path());
    assert_eq!(ids(&tree), ["index"]);
    assert!(tree.warnings.is_empty(), "{:?}", tree.warnings);

    fs::write(odd(b"caf\xe9.md"), "").unwrap();
    fs::create_dir(odd(b"d\xe9")).unwrap();
    fs::write(odd(b"d\xe9/a.md"), "").unwrap();
    let tree = scan(dir.path());
    assert_eq!(ids(&tree), ["index"]);
    assert_eq!(tree.warnings.len(), 2, "{:?}", tree.warnings);
    assert!(tree.warnings.iter().all(|w| w.contains("UTF-8")));
}
