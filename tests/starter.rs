//! `alola new`: a blog that is ready to write in.
#![cfg(unix)]

mod support;

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use alola::export::build;
use alola::site::Site;
use support::get;

fn new(dir: &Path, folder: &str) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_alola"));
    let command = command.current_dir(dir).args(["new", folder]);
    command.output().unwrap()
}

fn files(top: &Path, dir: &Path) -> BTreeSet<String> {
    let entries = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path());
    entries
        .flat_map(|path| match path.is_dir() {
            true => files(top, &path),
            false => [path.strip_prefix(top).unwrap().display().to_string()].into(),
        })
        .collect()
}

#[test]
fn a_new_blog_works_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let made = new(dir.path(), "a/my blog");
    let said = String::from_utf8_lossy(&made.stdout);
    assert!(made.status.success(), "{made:?}");
    assert!(said.contains("alola serve --root 'a/my blog'\n"), "{said}");
    assert!(
        said.contains("alola build --root 'a/my blog' --out "),
        "{said}"
    );

    let root = dir.path().join("a/my blog");
    let starter = Path::new(env!("CARGO_MANIFEST_DIR")).join("starter");
    // Each file of the starter is in the program.
    assert_eq!(files(&root, &root), files(&starter, &starter));

    let site = Site::load(&root).unwrap();
    assert_eq!(site.warnings, [] as [&str; 0]);
    let typed = get(&site, "/search?q=%22%3E%3Cscript%3E").body;
    assert!(!typed.contains("<script>") && typed.contains("&lt;script&gt;"));
    let found = get(&site, "/search?q=quotation").body;
    assert!(found.contains("1 found for “quotation”"), "{found}");
    assert!(
        found.contains("/blog/first-post\">How to write a post</a>"),
        "{found}"
    );
    assert!(
        get(&site, "/search?q=zebra")
            .body
            .contains("Nothing found for")
    );

    let out = tempfile::tempdir().unwrap();
    let report = build(&root, out.path(), Some("https://example.com/notes/"));
    assert_eq!(report.error, None);
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    let notes: Vec<&str> = report.notes.iter().map(|note| &*note.text).collect();
    // As for any blog in a folder of a host, and any with a feed.
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert!(notes[0].starts_with("robots.txt only counts"));
    assert!(notes[1].ends_with("page feed"));

    let text = |name: &str| fs::read_to_string(out.path().join(name)).unwrap();
    let post = text("blog/pictures-and-links/index.html");
    for part in [
        "<a class=\"skip\" href=\"#main\">",
        "<html lang=\"en\">",
        "<link rel=\"canonical\" href=\"https://example.com/notes/blog/pictures-and-links/\">",
        "<meta property=\"og:image\" content=\"https://example.com/notes/assets/harbour.png\">",
        "<a href=\"../../blog/\" aria-current=\"true\">Posts</a>",
        ">08.12.2026</time>",
        "![A boat in the harbour](%assets_url%/harbour.png)",
        "<a href=\"../../tags/pictures/\">pictures</a>",
    ] {
        assert!(post.contains(part), "{part}: {post}");
    }
    let place =
        |text: &str, part: &str| text.find(part).unwrap_or_else(|| panic!("{part}: {text}"));
    let (older, newer) = ("How to write a post</", "Pictures and links</");
    for list in [
        "index.html",
        "blog/index.html",
        "tags/writing/index.html",
        "feed/index.html",
    ] {
        let list = text(list);
        assert!(place(&list, newer) < place(&list, older), "{list}");
    }
    assert!(!text("tags/pictures/index.html").contains(older));
    assert!(text("404.html").contains("There is nothing here"));
    assert!(text("tags/index.html").contains("Writing</a>"));
    assert!(text("robots.txt").contains("Sitemap: https://example.com/notes/sitemap.xml"));
    assert!(!text("robots.txt").contains("Disallow"));
}

#[test]
fn a_folder_that_has_something_stays_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("mine")).unwrap();
    fs::write(dir.path().join("mine/.hidden"), "x").unwrap();
    fs::write(dir.path().join("file"), "x").unwrap();
    let before = files(dir.path(), dir.path());
    for name in ["mine", "file"] {
        let made = new(dir.path(), name);
        assert!(!made.status.success());
        let said = String::from_utf8_lossy(&made.stderr);
        assert!(said.contains(name), "{said}");
    }
    let said = String::from_utf8(new(dir.path(), "mine").stderr).unwrap();
    assert!(said.contains("mine is not empty"), "{said}");
    assert_eq!(files(dir.path(), dir.path()), before);
    // An empty one will do.
    fs::create_dir(dir.path().join("empty")).unwrap();
    assert!(new(dir.path(), "empty").status.success());
}

/// The commands that it prints start Alola as it was started.
#[test]
fn the_commands_work_as_they_are() {
    use std::os::unix::process::CommandExt;

    let dir = tempfile::tempdir().unwrap();
    for (at, (typed, wanted)) in [
        ("alola", "alola"),
        ("./alola", "./alola"),
        ("/home/me/alola-try/alola", "/home/me/alola-try/alola"),
        ("/home/me/my tools/alola", "'/home/me/my tools/alola'"),
        ("./it's/alola", r"'./it'\''s/alola'"),
    ]
    .into_iter()
    .enumerate()
    {
        let mut command = Command::new(env!("CARGO_BIN_EXE_alola"));
        let command = command.arg0(typed).current_dir(dir.path());
        let made = command.args(["new", &format!("blog{at}")]).output();
        let said = String::from_utf8(made.unwrap().stdout).unwrap();
        for next in ["serve", "build"] {
            let line = format!("\n    {wanted} {next} --root 'blog{at}'");
            assert!(said.contains(&line), "{typed}: {said}");
        }
    }
}

/// Not even how many pages have a word may tell what is on a hidden one.
#[test]
fn the_search_of_a_new_blog_says_nothing_of_hidden_pages() {
    let dir = tempfile::tempdir().unwrap();
    assert!(new(dir.path(), "blog").status.success());
    let root = dir.path().join("blog");
    let page = "---\nTitle: Staff\nHidden: true\nDoor: walrus\n---\nx";
    fs::write(root.join("content/staff.md"), page).unwrap();
    let site = Site::load(&root).unwrap();
    assert_eq!(get(&site, "/staff").status, 200);
    let found = get(&site, "/search?q=walrus").body;
    assert!(found.contains("Nothing found for"), "{found}");
}
