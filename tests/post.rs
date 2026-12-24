//! `alola post`: the file for a new post.

mod support;

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use alola::site::Site;
use support::{files, folder, get, write};
use tempfile::TempDir;

const DATED: &str = "---\nTitle: Old\nDate: 2026-01-02\nTemplate: post\n---\nx";

fn alola(dir: &Path, args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_alola"));
    command.current_dir(dir).args(args).output().unwrap()
}

/// What it prints.
fn post(dir: &Path, args: &[&str]) -> String {
    let output = alola(dir, &[&["post"], args].concat());
    assert!(output.status.success(), "{args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap()
}

fn error(dir: &Path, args: &[&str]) -> String {
    let output = alola(dir, &[&["post"], args].concat());
    assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    String::from_utf8(output.stderr).unwrap()
}

fn blog(files: &[(&str, &str)]) -> TempDir {
    let post = ("themes/default/post.twig", "{{ meta.title }}|{{ content }}");
    folder(&[&[("content/blog/old.md", DATED), post], files].concat())
}

#[test]
fn a_post_is_ready_to_write_in() {
    let root = blog(&[]);
    let today = |zone: &str| {
        let zone = jiff::tz::TimeZone::get(zone).unwrap();
        zone.to_datetime(jiff::Timestamp::now()).date().to_string()
    };
    let before = today("UTC");
    let said = post(root.path(), &["My new post"]);
    assert_eq!(
        said,
        "Made content/blog/my-new-post.md\nIts address on the site: /blog/my-new-post\n"
    );
    let text = fs::read_to_string(root.path().join("content/blog/my-new-post.md")).unwrap();
    let wanted = |date: &str| {
        format!("---\nTitle: My new post\nDate: {date}\nTemplate: post\n---\n\nWrite here.\n")
    };
    assert!(
        [before, today("UTC")].iter().any(|d| text == wanted(d)),
        "{text}"
    );
    let site = Site::load(root.path()).unwrap();
    let page = get(&site, "/blog/my-new-post").body;
    assert_eq!(page, "My new post|<p>Write here.</p>");

    // These two never have the same day.
    for zone in ["Pacific/Kiritimati", "Pacific/Pago_Pago"] {
        let root = blog(&[("config/config.yml", &format!("timezone: {zone}"))]);
        let before = today(zone);
        post(root.path(), &["A"]);
        let text = fs::read_to_string(root.path().join("content/blog/a.md")).unwrap();
        let has = |date: &String| text.contains(&format!("\nDate: {date}\n"));
        assert!(has(&before) || has(&today(zone)), "{zone}: {text}");
    }
}

#[test]
fn any_title_gives_a_good_name_and_header() {
    let root = blog(&[]);
    let long = "word ".repeat(60);
    let tight = "é".repeat(300);
    let wide = "島".repeat(300);
    for (title, name) in [
        (r#"She said "hi": it's #1"#, "she-said-hi-its-1"),
        ("Ends with a colon:", "ends-with-a-colon"),
        (r"C:\new\table", "c-new-table"),
        ("# Not a comment", "not-a-comment"),
        ("- [a] {b} & *c !d | >e %f @g `h", "a-b-c-d-e-f-g-h"),
        ("2026", "2026"),
        ("2026-12-24", "2026-12-24"),
        ("true", "true"),
        ("Crème brûlée à la Straße", "creme-brulee-a-la-strasse"),
        // The same letter in two pieces.
        ("Cafe\u{301} two", "cafe-two"),
        ("Łódź, Ærø & Œuvre", "lodz-aero-oeuvre"),
        ("島の話", "島の話"),
        ("Ёлка й", "ёлка-й"),
        ("Boats 🚤 are fun 🎉", "boats-are-fun"),
        ("../../etc/passwd", "etc-passwd"),
        ("_draft", "draft"),
        (".hidden", "hidden"),
        ("Index", "index-post"),
        ("404", "404-post"),
        ("CON", "con-post"),
        ("com1", "com1-post"),
        ("nul", "nul-post"),
        (
            &long,
            "word-word-word-word-word-word-word-word-word-word-word-word-word-word-word-word-word-word-word-word",
        ),
        (&tight, &"e".repeat(100)),
        (&wide, &"島".repeat(33)),
    ] {
        let said = post(root.path(), &["--", title]);
        let start = format!("Made content/blog/{name}.md\n");
        assert!(said.starts_with(&start), "{title}: {said}");
        let site = Site::load(root.path()).unwrap();
        let id = format!("blog/{name}");
        let page = site.pages.iter().find(|page| page.id == id).unwrap();
        assert_eq!(page.title, title.trim(), "{}", page.raw_content);
        assert!(page.warnings.is_empty(), "{:?}", page.warnings);
        assert!(page.time.is_some(), "{title}");
    }
    let site = Site::load(root.path()).unwrap();
    assert_eq!(site.tree.warnings, [] as [&str; 0]);

    // Lines and other control characters can't add a header.
    post(root.path(), &["Two\nTemplate: evil\u{7}"]);
    let text = fs::read_to_string(root.path().join("content/blog/two-template-evil.md")).unwrap();
    assert!(
        text.starts_with("---\nTitle: \"Two Template: evil\"\nDate: "),
        "{text}"
    );
    // Only what needs quotes has them.
    let text = fs::read_to_string(root.path().join("content/blog/boats-are-fun.md")).unwrap();
    assert!(text.contains("\nTitle: Boats 🚤 are fun 🎉\n"), "{text}");
}

#[test]
fn a_title_without_letters_is_an_error() {
    let root = blog(&[]);
    let before = files(root.path());
    for title in ["🚤🎉", "", "  ", "...", "_", "/"] {
        let error = error(root.path(), &[title]);
        assert!(error.contains("no letter or digit"), "{title}: {error}");
    }
    assert_eq!(files(root.path()), before);
}

#[test]
fn nothing_is_overwritten() {
    let root = blog(&[
        ("content/blog/My-Post.md", "mine"),
        ("content/blog/folder/index.md", "mine"),
    ]);
    let before = files(root.path());
    for (title, file) in [
        ("My post", "content/blog/My-Post.md"),
        ("MY POST!", "content/blog/My-Post.md"),
        ("old", "content/blog/old.md"),
        ("Folder", "content/blog/folder/index.md"),
    ] {
        let error = error(root.path(), &[title]);
        assert!(
            error.contains(&format!("there is already {file}")),
            "{error}"
        );
        assert!(error.contains("hint"), "{error}");
    }
    assert_eq!(files(root.path()), before);
}

#[test]
fn the_folder_is_never_guessed() {
    // The blog comes first, also if others have dates.
    let root = blog(&[("content/news/a.md", DATED)]);
    assert!(post(root.path(), &["A"]).contains(" content/blog/a.md\n"));
    assert!(post(root.path(), &["B", "--in", "news"]).contains(" content/news/b.md\n"));

    // The only one with dates. An index and a draft don't count, nor does the top.
    let entry = DATED.replace("post", "entry");
    let root = folder(&[
        ("content/entries/a.md", &entry),
        ("content/other/index.md", DATED),
        ("content/other/b.md", "x"),
        ("content/_drafts/c.md", DATED),
        ("content/about.md", DATED),
    ]);
    assert!(post(root.path(), &["N"]).contains(" content/entries/n.md\n"));
    let text = fs::read_to_string(root.path().join("content/entries/n.md")).unwrap();
    assert!(text.contains("\nTemplate: entry\n"), "{text}");

    // Pages with other templates, or without one.
    write(
        root.path(),
        "content/entries/z.md",
        &entry.replace("Template: entry\n", ""),
    );
    post(root.path(), &["M"]);
    let text = fs::read_to_string(root.path().join("content/entries/m.md")).unwrap();
    assert!(!text.contains("Template"), "{text}");

    write(root.path(), "content/news/2026/a.md", DATED);
    let several = error(root.path(), &["A"]);
    for part in ["entries", "news/2026", "--in"] {
        assert!(several.contains(part), "{several}");
    }
    let root = folder(&[("content/about.md", DATED), ("content/notes/a.md", "x")]);
    let none = error(root.path(), &["A"]);
    assert!(none.contains("--in"), "{none}");
    assert!(none.contains("notes"), "{none}");
    let said = post(root.path(), &["A", "--in", "."]);
    assert_eq!(said, "Made content/a.md\nIts address on the site: /a\n");
}

#[test]
fn a_post_never_leaves_the_content() {
    let root = blog(&[("other/a.md", "x"), ("content/file", "x")]);
    let outside = tempfile::tempdir().unwrap();
    let absolute = outside.path().display().to_string();
    let mut ways = vec![
        "..",
        "../other",
        "blog/../../other",
        "blog/..",
        &absolute,
        "nowhere",
        "file",
    ];
    write(root.path(), "content/.hidden/a.md", "x");
    ways.push(".hidden");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(outside.path(), root.path().join("content/out")).unwrap();
        std::os::unix::fs::symlink("../other", root.path().join("content/near")).unwrap();
        ways.extend(["out", "near"]);
    }
    let before = files(root.path());
    for way in ways {
        let error = error(root.path(), &["A", "--in", way]);
        assert!(error.contains("--in"), "{way}: {error}");
    }
    assert_eq!(files(root.path()), before);
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
}

#[test]
fn it_says_where_the_post_is() {
    let root = blog(&[(
        "config/config.yml",
        "base_url: https://example.com/notes\nrewrite_url: false",
    )]);
    let above = root.path().parent().unwrap();
    let name = root.path().file_name().unwrap().to_str().unwrap();
    assert_eq!(
        post(above, &["Été", "--root", name]),
        format!(
            "Made {name}/content/blog/ete.md\n\
             Its address on the site: https://example.com/notes/?blog%2Fete\n"
        )
    );
    write(root.path(), "content/_drafts/a.md", "x");
    let said = post(root.path(), &["B", "--in", "_drafts"]);
    assert!(said.starts_with("Made content/_drafts/b.md\n"), "{said}");
    assert!(said.contains("Nobody sees it"), "{said}");
}

#[test]
fn wrong_commands_get_a_hint() {
    let root = blog(&[]);
    let output = alola(root.path(), &["post", "My", "new", "post"]);
    assert_eq!(output.status.code(), Some(2));
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.contains(r#"alola post "My new post""#), "{error}");
    let empty = tempfile::tempdir().unwrap();
    let error = self::error(empty.path(), &["A"]);
    assert!(error.contains("has no site"), "{error}");
}

#[test]
fn a_draft_has_its_name_and_no_text() {
    let root = blog(&[]);
    let draft = |title: &str, template: Option<&str>| {
        alola::post::make_draft(root.path(), Path::new("blog"), title, template)
    };
    let made = draft("A thought", None).unwrap();
    assert!(
        made.file.ends_with("content/blog/_a-thought.md"),
        "{}",
        made.file
    );
    assert_eq!(made.address, None);
    let text = fs::read_to_string(root.path().join("content/blog/_a-thought.md")).unwrap();
    assert!(text.starts_with("---\nTitle: A thought\nDate: 2"), "{text}");
    assert!(text.ends_with("\nTemplate: post\n---\n\n"), "{text}");
    draft("Another", Some("wide")).unwrap();
    let text = fs::read_to_string(root.path().join("content/blog/_another.md")).unwrap();
    assert!(text.contains("\nTemplate: wide\n"), "{text}");
    // Neither the name of a draft nor that of a post is taken twice.
    for title in ["A thought", "Old"] {
        let error = draft(title, None).err().unwrap().to_string();
        assert!(error.contains("there is already"), "{error}");
    }
}
