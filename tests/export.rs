//! `alola build`: a site as plain files.

mod support;

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use alola::export::{Report, build};
use alola::site::Site;
use serde_json::Value as Json;
use support::{at_most, folder, get, shown, write};
use tempfile::TempDir;

/// What came of an export.
struct Export {
    site: TempDir,
    out: TempDir,
    report: Report,
}

impl Export {
    fn of(files: &[(&str, &str)], address: Option<&str>) -> Export {
        Export::from(folder(files), address)
    }

    fn from(site: TempDir, address: Option<&str>) -> Export {
        let out = tempfile::tempdir().unwrap();
        let report = build(site.path(), out.path(), address);
        assert_eq!(report.error, None);
        Export { site, out, report }
    }

    fn raw(&self, file: &str) -> String {
        let path = self.out.path().join(file);
        fs::read_to_string(path).unwrap_or_else(|e| panic!("{file}: {e}, of {:?}", self.files()))
    }

    /// Without what says that it is UTF-8, as most tests are about the rest.
    fn text(&self, file: &str) -> String {
        let text = self.raw(file).replacen(META, "", 1);
        text.trim_start_matches('\u{feff}').to_owned()
    }

    fn files(&self) -> Vec<String> {
        files(self.out.path())
    }

    /// The files which aren't pages.
    fn others(&self) -> Vec<String> {
        let mut files = self.files();
        files.retain(|name| !name.ends_with(".html"));
        files
    }

    /// The notes of one kind, one on each line.
    fn notes(&self, kind: &str) -> String {
        let notes = self.report.notes.iter().filter(|note| note.kind == kind);
        notes.map(|note| note.text.clone() + "\n").collect()
    }

    fn skipped(&self, what: &str) -> &str {
        let mut skipped = self.report.skipped.iter();
        let skipped = skipped.find(|page| page.what == what);
        skipped.map_or("made", |page| page.why)
    }
}

/// Every file in a folder, in order.
fn files(dir: &Path) -> Vec<String> {
    fn walk(top: &Path, dir: &Path, found: &mut BTreeSet<String>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(top, &path, found);
            } else {
                let name = path.strip_prefix(top).unwrap().to_str().unwrap();
                found.insert(name.replace('\\', "/"));
            }
        }
    }
    let mut found = BTreeSet::new();
    if dir.exists() {
        walk(dir, dir, &mut found);
    }
    found.into_iter().collect()
}

/// Checks what each source in the template of the page `page` becomes.
fn becomes(page: &str, config: &str, address: Option<&str>, rows: &[(&str, &str)]) {
    let sources: Vec<&str> = rows.iter().map(|(source, _)| *source).collect();
    let template = sources.join("\n=====\n");
    let template = format!("{{% if current_page.id == '{page}' %}}{template}{{% endif %}}");
    let export = Export::of(
        &[
            ("config/config.yml", config),
            ("themes/default/index.twig", &template),
            ("themes/default/style.css", "a {}"),
            ("content/index.md", "Front"),
            ("content/about.md", "About"),
            ("content/notes/index.md", "Notes"),
            ("content/notes/first.md", "First"),
            ("content/notes/two words.md", "Two"),
            ("assets/a.png", "png"),
            ("images/b c.jpg", "jpg"),
        ],
        address,
    );
    let made = export.text(&match page.strip_suffix("index") {
        Some(folder) => format!("{folder}index.html"),
        None => format!("{page}/index.html"),
    });
    let got: Vec<&str> = made.split("\n=====\n").collect();
    assert_eq!(got.len(), rows.len(), "{made}");
    let mut wrong = String::new();
    for ((source, want), got) in rows.iter().zip(got) {
        if got != *want {
            wrong += &format!("{source}\n  want {want}\n  got  {got}\n");
        }
    }
    assert!(wrong.is_empty(), "{wrong}");
}

#[test]
fn a_page_is_a_folder_with_an_index() {
    let export = Export::of(
        &[
            ("content/about.md", "About"),
            ("content/notes/index.md", "Notes"),
            ("content/notes/first.md", "First"),
            ("content/404.md", "Lost"),
            ("themes/default/style.css", "a {}"),
            ("assets/a.png", "png"),
        ],
        None,
    );
    let wanted = [
        "404.html",
        "about/index.html",
        "assets/a.png",
        "index.html",
        "notes/first/index.html",
        "notes/index.html",
        "themes/default/style.css",
    ];
    assert_eq!(export.files(), wanted);
    assert_eq!(export.text("notes/first/index.html"), "<p>First</p>");
    assert_eq!(export.text("404.html"), "<p>Lost</p>");
    assert_eq!(export.report.assets, 2);
    let urls: BTreeSet<&str> = export.report.pages.iter().map(|page| &*page.url).collect();
    let wanted = ["", "404", "about", "notes", "notes/first"];
    assert_eq!(urls, BTreeSet::from(wanted));
}

#[test]
fn links_start_at_the_page() {
    becomes(
        "notes/first",
        "",
        None,
        &[
            (r#"<a href="{{ base_url }}">"#, r#"<a href="../../">"#),
            (r#"<a href="{{ base_url }}/">"#, r#"<a href="../../">"#),
            (
                r#"<a href="{{ 'about'|link }}">"#,
                r#"<a href="../../about/">"#,
            ),
            (
                r#"<a href="{{ base_url }}/about#who">"#,
                r#"<a href="../../about/#who">"#,
            ),
            (
                r#"<a href="{{ base_url }}/notes/index">"#,
                r#"<a href="../../notes/">"#,
            ),
            (
                r#"<a href="{{ 'notes/two words'|link }}">"#,
                r#"<a href="../../notes/two%20words/">"#,
            ),
            // The page itself.
            (
                r#"<a href="{{ current_page.url }}#end">"#,
                r##"<a href="#end">"##,
            ),
            (r##"<a href="#end">"##, r##"<a href="#end">"##),
            // Files stay files.
            (
                r#"<link rel="stylesheet" href="{{ theme_url }}/style.css?v=2">"#,
                r#"<link rel="stylesheet" href="../../themes/default/style.css?v=2">"#,
            ),
            (
                r#"<img src='{{ assets_url }}/a.png'>"#,
                r#"<img src='../../assets/a.png'>"#,
            ),
            (
                r#"<img src={{ base_url }}/assets//a.png>"#,
                r#"<img src=../../assets/a.png>"#,
            ),
            // As Pico names pages without rewriting.
            (
                r#"<a href="{{ base_url }}/?about">"#,
                r#"<a href="../../about/">"#,
            ),
            (
                r#"<a href="{{ base_url }}/index.php?about">"#,
                r#"<a href="../../about/">"#,
            ),
            // Written out by hand.
            (r#"<a href="/about">"#, r#"<a href="../../about/">"#),
            (r#"<a href="about">"#, r#"<a href="../../notes/about">"#),
            (
                r#"<a href="two%20words">"#,
                r#"<a href="../../notes/two%20words/">"#,
            ),
            (r#"<a href="../about/">"#, r#"<a href="../../about/">"#),
            (
                r#"<img src="/images/b%20c.jpg">"#,
                r#"<img src="../../images/b%20c.jpg">"#,
            ),
            // Elsewhere.
            (
                r#"<a href="https://example.com/about?a=1&b=2">"#,
                r#"<a href="https://example.com/about?a=1&b=2">"#,
            ),
            (
                r#"<a href="mailto:a@example.com">"#,
                r#"<a href="mailto:a@example.com">"#,
            ),
            (
                r#"<a href="//example.com/x">"#,
                r#"<a href="//example.com/x">"#,
            ),
            (r#"<a href="%nothing%/x">"#, r#"<a href="%nothing%/x">"#),
        ],
    );
}

#[test]
fn links_at_the_front_page_have_no_dots() {
    becomes(
        "index",
        "",
        None,
        &[
            (r#"<a href="{{ base_url }}">"#, r#"<a href="./">"#),
            (r#"<a href="{{ 'about'|link }}">"#, r#"<a href="about/">"#),
            (r#"<a href="/a:b">"#, r#"<a href="./a:b">"#),
            (
                r#"<script>var a = "{{ base_url }}";</script>"#,
                r#"<script>var a = ".";</script>"#,
            ),
        ],
    );
}

/// `/notes` is where its links start, but people write them as for `/notes/`.
#[test]
fn links_at_an_index_find_what_is_there() {
    becomes(
        "notes/index",
        "",
        None,
        &[
            (r#"<a href="first">"#, r#"<a href="../notes/first/">"#),
            (r#"<a href="about">"#, r#"<a href="../about/">"#),
            (r#"<a href="notes/first">"#, r#"<a href="../notes/first/">"#),
        ],
    );
}

#[test]
fn addresses_are_found_in_every_form() {
    becomes(
        "about",
        "",
        None,
        &[
            (
                r#"<script>var a = {{ (base_url ~ '/notes')|json_encode|raw }}, b = "{{ base_url }}" + "/x";</script>"#,
                r#"<script>var a = "..\/notes\/", b = ".." + "/x";</script>"#,
            ),
            (
                "<script>var a = '{{ (base_url ~ '/notes/two%20words')|e('js') }}';</script>",
                r"<script>var a = '..\/notes\/two%20words\/';</script>",
            ),
            (
                r#"<a href="https://share.example/?u={{ (base_url ~ '/notes?a=1')|url_encode }}&amp;t=1">"#,
                r#"<a href="https://share.example/?u=..%2Fnotes%2F%3Fa%3D1&amp;t=1">"#,
            ),
            (
                r#"<a data-x="{{ (base_url ~ '/notes')|e('html_attr') }}">"#,
                r#"<a data-x="../notes/">"#,
            ),
            (
                r#"<img srcset="{{ assets_url }}/a.png 1x, /assets/a.png 2x">"#,
                r#"<img srcset="../assets/a.png 1x, ../assets/a.png 2x">"#,
            ),
            (
                r#"<i style="background: url(/images/b%20c.jpg)">"#,
                r#"<i style="background: url(../images/b%20c.jpg)">"#,
            ),
            (
                "<style>a { b: url({{ assets_url }}/a.png) } c { d: url(\"/assets/a.png\") }</style>",
                "<style>a { b: url(../assets/a.png) } c { d: url(\"../assets/a.png\") }</style>",
            ),
            (
                r#"<meta http-equiv="refresh" content="0; url={{ base_url }}/notes">"#,
                r#"<meta http-equiv="refresh" content="0; url=../notes/">"#,
            ),
            (
                "<!--[if IE]><script src=\"{{ theme_url }}/a.js\"></script><![endif]-->",
                "<!--[if IE]><script src=\"../themes/default/a.js\"></script><![endif]-->",
            ),
            (
                "<p>See {{ base_url }}/notes. Or 1 < 2.</p>",
                "<p>See ../notes/. Or 1 < 2.</p>",
            ),
        ],
    );
}

#[test]
fn a_base_tag_counts() {
    becomes(
        "notes/first",
        "",
        None,
        &[
            (r#"<base href="{{ base_url }}/">"#, r#"<base href="./">"#),
            (r#"<a href="about">"#, r#"<a href="../../about/">"#),
            (
                r#"<img src="assets/a.png">"#,
                r#"<img src="../../assets/a.png">"#,
            ),
        ],
    );
}

/// The settings are for the old server.
#[test]
fn the_own_settings_do_not_break_the_links() {
    let config = "base_url: https://live.example/site\nrewrite_url: false\ndebug: true\n\
                  assets_url: https://live.example/site/assets\nthemes_url: /site/themes/\n";
    becomes(
        "about",
        config,
        None,
        &[
            (
                r#"<a href="{{ 'notes/first'|link }}">"#,
                r#"<a href="../notes/first/">"#,
            ),
            ("{{ config.debug ? 'on' : 'off' }}", "off"),
            (
                r#"<img src="{{ assets_url }}/a.png">"#,
                r#"<img src="../assets/a.png">"#,
            ),
            (
                r#"<link href="{{ theme_url }}/style.css">"#,
                r#"<link href="../themes/default/style.css">"#,
            ),
            // The live address in full, whatever its scheme.
            (
                r#"<a href="https://live.example/site/notes/first#a">"#,
                r#"<a href="../notes/first/#a">"#,
            ),
            (
                r#"<a href="http://live.example/site">"#,
                r#"<a href="../">"#,
            ),
            (
                r#"<img src="//live.example/site/images/b%20c.jpg">"#,
                r#"<img src="../images/b%20c.jpg">"#,
            ),
            (r#"<a href="/site/notes">"#, r#"<a href="../notes/">"#),
            // Beside the site, on the same host.
            (r#"<a href="/shop">"#, r#"<a href="/shop">"#),
            (
                r#"<a href="https://live.example/shop">"#,
                r#"<a href="https://live.example/shop">"#,
            ),
            (
                r#"<a href="https://live.example.org/site/notes">"#,
                r#"<a href="https://live.example.org/site/notes">"#,
            ),
        ],
    );
}

#[test]
fn some_places_get_the_whole_address() {
    let sources = [
        r#"<link rel="canonical" href="{{ current_page.url }}">"#,
        r#"<meta property="og:image" content="{{ assets_url }}/a.png">"#,
        r#"<a href="https://share.example/?u={{ current_page.url|url_encode }}">"#,
        r#"<script type="application/ld+json">{"url": {{ base_url|json_encode|raw }}}</script>"#,
        r#"<a href="{{ base_url }}/notes">"#,
    ];
    let check = |address, wanted: [&str; 5]| {
        let rows: Vec<(&str, &str)> = sources.into_iter().zip(wanted).collect();
        becomes("about", "", address, &rows);
    };
    check(
        Some("https://new.example/a"),
        [
            r#"<link rel="canonical" href="https://new.example/a/about/">"#,
            r#"<meta property="og:image" content="https://new.example/a/assets/a.png">"#,
            r#"<a href="https://share.example/?u=https%3A%2F%2Fnew.example%2Fa%2Fabout%2F">"#,
            r#"<script type="application/ld+json">{"url": "https:\/\/new.example\/a"}</script>"#,
            r#"<a href="../notes/">"#,
        ],
    );
    check(
        None,
        [
            r#"<link rel="canonical" href="../about/">"#,
            r#"<meta property="og:image" content="../assets/a.png">"#,
            r#"<a href="https://share.example/?u=..%2Fabout%2F">"#,
            r#"<script type="application/ld+json">{"url": ".."}</script>"#,
            r#"<a href="../notes/">"#,
        ],
    );
}

#[test]
fn a_missing_address_is_noted() {
    let site = [(
        "themes/default/index.twig",
        r#"<link rel="canonical" href="{{ current_page.url }}">"#,
    )];
    let notes = Export::of(&site, None).notes("other");
    assert!(notes.contains("want whole addresses"), "{notes}");
    assert!(notes.contains("404.html at any address"), "{notes}");
    let notes = Export::of(&site, Some("https://new.example")).notes("other");
    assert_eq!(notes, "");
}

#[test]
fn feeds_and_the_404_page_use_the_whole_address() {
    let export = Export::of(
        &[
            ("content/feed.md", "---\nTemplate: feed\n---\n"),
            (
                "themes/default/index.twig",
                r#"<a href="{{ 'feed'|link }}">"#,
            ),
            (
                "themes/default/feed.twig",
                "<?xml version=\"1.0\"?><rss><link>{{ base_url }}/feed</link></rss>",
            ),
        ],
        Some("https://new.example"),
    );
    assert_eq!(
        export.text("feed/index.html"),
        "<?xml version=\"1.0\"?><rss><link>https://new.example/feed/</link></rss>"
    );
    let lost = export.text("404.html");
    assert_eq!(lost, r#"<a href="https://new.example/feed/">"#);
    assert_eq!(export.text("index.html"), r#"<a href="feed/">"#);
    assert!(export.notes("other").contains("this is no HTML"));
}

#[test]
fn an_address_must_be_one() {
    let site = folder(&[]);
    for address in [
        "example.com",
        "ftp://a",
        "https://",
        "https://a/?b",
        "https://a b",
    ] {
        let out = tempfile::tempdir().unwrap();
        let error = build(site.path(), out.path(), Some(address)).error;
        assert!(error.unwrap().contains("is not the address"), "{address}");
        assert_eq!(files(out.path()).len(), 0);
    }
}

#[test]
fn only_pages_that_visitors_can_get_are_made() {
    let export = Export::of(
        &[
            ("content/_hidden.md", "x"),
            ("content/_drafts/plan.md", "x"),
            ("content/both.md", "file"),
            ("content/both/index.md", "folder"),
            ("content/notes/404.md", "x"),
            ("content/unlisted.md", "---\nHidden: true\n---\nx"),
            // A template that fails hides a page.
            ("content/later.md", "---\nTemplate: notyet\n---\nx"),
            ("themes/default/notyet.twig", "{% include 'no.twig' %}"),
            ("content/bad.md", "---\na: 'b\n---\nx"),
            ("content/assets/a.md", "x"),
            ("assets/a.png", "png"),
        ],
        None,
    );
    for (what, why) in [
        ("_hidden", "hidden-name"),
        ("_drafts/plan", "hidden-name"),
        ("both", "no-address"),
        ("notes/404", "error-page"),
        ("later", "error"),
        ("bad", "error"),
        ("assets/a", "no-address"),
        ("unlisted", "made"),
    ] {
        assert_eq!(export.skipped(what), why, "{what}");
    }
    let wanted = [
        "404.html",
        "assets/a.png",
        "both/index.html",
        "index.html",
        "unlisted/index.html",
    ];
    assert_eq!(export.files(), wanted);
    assert_eq!(export.text("both/index.html"), "<p>folder</p>");
    let skipped = &export.report.skipped;
    let bad = skipped.iter().find(|page| page.what == "bad").unwrap();
    assert_eq!(bad.file.as_deref(), Some("content/bad.md"));
    assert_eq!(bad.line, Some(2));
}

#[test]
fn a_template_that_is_not_there_is_noted_once() {
    let page = "---\nTemplate: post\n---\nx";
    let export = Export::of(&[("content/a.md", page), ("content/b.md", page)], None);
    assert_eq!(export.text("a/index.html"), "<p>x</p>");
    let notes = export.notes("other");
    assert_eq!(notes.matches("post.twig").count(), 1, "{notes}");
    assert!(
        notes.contains("Pico shows an error: content/a.md, content/b.md"),
        "{notes}"
    );
}

/// The one rule of an export: everything in the site's folder, but for what a
/// site doesn't show.
#[test]
fn everything_in_the_folder_goes_along() {
    let taken = [
        "Backup/site-2024.zip",
        "_drafts/a.png",
        "all.sqlite",
        "assets/a.md",
        "assets/a.yml",
        "assets/closed/a.csv",
        "content-old/a.md",
        "content/_plan/a.pdf",
        "content/pictures/a.png",
        "cv/bg.png",
        "cv/cv long.pdf",
        "cv/deep/notes.txt",
        "cv/index.html",
        "cv/old/index.html~",
        "id_rsa",
        "images/a.jpg.bak",
        "images/vendor/a.png",
        "js/node_modules/a.js",
        "notes.md",
        "private/passwords.txt",
        "themes/default/_a.png",
        "themes/default/deploy.sh",
        "themes/default/plain.html",
        "themes/other/a.css",
    ];
    let left = [
        ".DS_Store",
        ".env",
        ".git/config",
        ".htaccess",
        ".well-known/security.txt",
        "CHANGELOG.md",
        "README.md",
        "Thumbs.db",
        "assets/.git/a",
        "assets/closed/.htaccess",
        "auth.json",
        "composer.json",
        "config/a.png",
        "config/config.yml",
        "content-sample/a.png",
        "content/_plan/a.md",
        "content/about.md",
        "cv/.htaccess",
        "cv/form.php",
        "images/._a.png",
        "images/a.PHTML",
        "images/a.php5",
        "images/a.php.bak",
        "index.php",
        "lib/a.png",
        "node_modules/a/b.js",
        "plugins/A/a.png",
        "themes/default/a.php",
        "themes/default/pico-theme.yml",
        "themes/default/top.html",
        "themes/other/index.twig",
        "vendor/a.png",
    ];
    let text = |name: &str| match name {
        name if name.ends_with(".htaccess") => "Require all denied\nSomethingNew yes",
        name if name.ends_with("theme.yml") => "api_version: 3",
        name if name.ends_with(".yml") => "site_title: a",
        name if name.ends_with("top.html") => "{% if a %}{% endif %}",
        _ => "x",
    };
    let all = taken.iter().chain(&left);
    let site: Vec<(&str, &str)> = all.map(|name| (*name, text(name))).collect();
    let export = Export::of(&site, None);
    let mut files = export.files();
    files.retain(|name| !["404.html", "about/index.html", "index.html"].contains(&&**name));
    assert_eq!(files, taken);
    // Nobody judges them, or the rules of a web server.
    let notes = export.report.notes.iter().map(|note| &*note.text);
    let notes: String = notes.collect();
    for word in ["htaccess", "private", "public", "links to"] {
        assert!(!notes.contains(word), "{word}: {notes}");
    }
}

/// The command always says so, as nobody has looked for what is private.
#[test]
fn the_command_asks_the_owner_to_look_through_the_files() {
    let site = folder(&[(".htaccess", "Require all denied")]);
    let place = tempfile::tempdir().unwrap();
    write(place.path(), ".htaccess", "Require all denied");
    let mut command = Command::new(env!("CARGO_BIN_EXE_alola"));
    command.arg("build").arg("--root").arg(site.path());
    let run = command.arg("--out").arg(place.path().join("out"));
    let run = run.output().unwrap();
    assert!(run.status.success());
    let said = String::from_utf8_lossy(&run.stdout);
    let wanted = "Everything in the folder has been converted. Look through it and take out what \
                  shouldn't be public before you upload it.\n";
    assert!(said.ends_with(wanted), "{said}");
    assert!(!String::from_utf8_lossy(&run.stderr).contains(".htaccess"));
}

/// Only the way to the pages, and nothing else of what is Pico's.
#[test]
fn pages_can_be_in_a_folder_of_picos() {
    let page = ("content/index.md", "Old");
    let export = Export::of(
        &[
            page,
            ("config/config.yml", "content_dir: vendor/pages"),
            ("vendor/pages/index.md", "Mine"),
            ("vendor/pages/a.png", "x"),
            ("vendor/other.js", "x"),
        ],
        None,
    );
    let wanted = ["404.html", "index.html", "vendor/pages/a.png"];
    assert_eq!(export.files(), wanted);
    let site = folder(&[
        ("config/config.yml", "content_dir: ./"),
        ("index.md", "Mine"),
        ("vendor/a.js", "x"),
        ("a.png", "x"),
    ]);
    let export = Export::from(site, None);
    assert_eq!(export.others(), ["a.png"]);
    assert!(
        !export
            .files()
            .iter()
            .any(|name| name.starts_with("vendor/"))
    );
}

/// Both have the same address, however the settings write it.
#[test]
fn files_of_assets_are_where_the_pages_look_for_them() {
    let export = Export::of(
        &[
            ("config/config.yml", "assets_dir: files\nassets_url: static"),
            ("files/a.png", "x"),
            (
                "themes/default/index.twig",
                "<img src='{{ assets_url }}/a.png'>",
            ),
        ],
        None,
    );
    assert_eq!(export.others(), ["files/a.png", "static/a.png"]);
    assert!(export.text("index.html").contains("'static/a.png'"));
}

#[test]
fn links_to_what_is_left_out_are_noted_first() {
    let export = Export::of(
        &[
            ("config/config.yml", "unknown: 1"),
            ("content/about.md", "x"),
            ("vendor/a.js", "x"),
            (
                "themes/default/index.twig",
                r#"<script src="/vendor/a.js"></script><img src="/gone.png"><a href="/images/a.png">"#,
            ),
            ("images/a.png", "x"),
            (
                "themes/default/a.css",
                "/* url(never.png) */ a { b: url('lost.png') } c { d: url(data:x) }",
            ),
            // Nobody comes to this page.
            ("old/index.html", "<img src=old.png>"),
        ],
        None,
    );
    let first = &export.report.notes[0].text;
    let script = "vendor/a.js is left out, but it is linked from /, 404, about";
    assert!(first.starts_with(script), "{first}");
    let others = export.notes("other");
    for missing in [
        "gone.png isn't there, but it is linked from /, 404, about\n",
        "themes/default/lost.png isn't there, but it is linked from themes/default/a.css\n",
    ] {
        assert!(others.contains(missing), "{others}");
    }
    for name in ["never.png", "old.png", "images/a.png"] {
        assert!(!others.contains(name), "{others}");
    }
}

/// As with Pico, which only answers for what isn't there.
#[test]
fn a_file_or_folder_wins_over_a_page_with_its_address() {
    let list = "{% for p in pages %}<a href='{{ p.url }}'></a>{% endfor %}{{ content }}";
    for config in ["", "rewrite_url: false"] {
        let export = with_cv(
            &[
                ("config/a.yml", config),
                ("content/cv.md", "The page"),
                ("content/cv/more.md", "More"),
                ("content/talks/index.md", "The page"),
                ("content/tool.md", "The page"),
                ("tool/index.php", "<?php"),
                ("content/images.md", "The page"),
                ("images/a.jpg", "x"),
                ("content/robots.txt.md", "The page"),
                ("content/robots.txt/below.md", "The page"),
                ("robots.txt", "file"),
                ("themes/default/index.twig", list),
            ],
            None,
        );
        assert_eq!(export.raw("cv/index.html"), CV[0].1);
        assert_eq!(export.raw("robots.txt"), "file");
        assert!(!export.files().contains(&"talks/index.html".into()));
        assert!(export.text("cv/more/index.html").contains("More"));
        for page in ["cv", "talks/index", "robots.txt", "robots.txt/below"] {
            assert_eq!(export.skipped(page), "no-address", "{page}");
        }
        let front = export.text("index.html");
        assert!(
            front.contains("'cv/'") && front.contains("'talks/index.htm'"),
            "{front}"
        );
        // A folder without a page of its own leaves the address to the page.
        assert!(export.text("images/index.html").contains("The page"));
        // Nobody can run this one, so the page is better than nothing.
        assert!(export.text("tool/index.html").contains("The page"));
        assert!(export.notes("php").contains("tool/index.php"));
        let skipped = export.report.skipped.iter().find(|page| page.what == "cv");
        let text = &skipped.unwrap().text;
        assert!(text.contains("so visitors see cv/index.html there"));
        let is_lost = text.contains("the page at ?cv, and that is lost");
        assert_eq!(is_lost, !config.is_empty(), "{text}");
    }
    // Hosts look for these two, and they are Pico's pages.
    let export = Export::of(&[("index.html", "file"), ("404.html", "file")], None);
    assert_eq!(export.text("index.html"), "<p>Welcome</p>");
    let notes = export.notes("left-out");
    for file in ["index.html", "404.html"] {
        let note = format!("the file {file} is left out, as a page has the same address");
        assert!(notes.contains(&note), "{file}: {notes}");
    }
}

/// Old themes have templates that end like a page.
#[test]
fn templates_of_old_themes_stay_behind() {
    let export = Export::of(
        &[
            (
                "themes/default/index.twig",
                r#"{% include "header.html" %}<a href="{{ theme_url }}/help.html">"#,
            ),
            ("themes/default/header.html", "{{ site_title }}"),
            ("themes/default/help.html", "x"),
        ],
        None,
    );
    let wanted = ["404.html", "index.html", "themes/default/help.html"];
    assert_eq!(export.files(), wanted);
}

/// As a web server sends it.
#[test]
fn a_link_to_a_folder_leads_to_its_index() {
    for (link, wanted) in [
        ("/cv", "../cv/"),
        ("/cv/", "../cv/"),
        ("../cv", "../cv/"),
        ("cv/?a=b#c", "../cv/?a=b#c"),
        ("https://old.example/cv", "../cv/"),
        ("%base_url%/cv?print#c", "../cv/?print#c"),
        ("/cv/index.html", "../cv/index.html"),
        // Not all hosts look for this name.
        ("/talks", "../talks/index.htm"),
    ] {
        let page = format!("<a href=\"{link}\">x</a>");
        let export = with_cv(
            &[("content/about.md", &page), ("content/print.md", "x")],
            None,
        );
        let made = export.text("about/index.html");
        assert!(
            made.contains(&format!("href=\"{wanted}\"")),
            "{link}: {made}"
        );
        // It is the owner's, to the last byte.
        assert_eq!(export.raw("cv/index.html"), CV[0].1);
        let others = export.notes("other");
        assert!(!others.contains("isn't there"), "{others}");
        assert!(
            others.contains(
                "start with `/` only work if the site is in the top folder of its host: \
                 cv/index.html, talks/index.htm"
            ),
            "{others}"
        );
    }
}

/// Pico gives themes the drafts too, and some don't leave them out.
#[test]
fn dead_links_to_pages_that_are_not_made_are_noted_first() {
    let list = "{% for page in pages %}<a href=\"{{ page.url }}\">{{ page.title }}</a>{% endfor %}";
    let export = Export::of(
        &[
            ("config/config.yml", "unknown: 1"),
            ("content/_plan.md", "---\nTitle: Plan\n---\nx"),
            ("content/_more/index.md", "---\nTitle: More\n---\nx"),
            (
                "content/later.md",
                "---\nTitle: Later\nTemplate: no\n---\nx",
            ),
            ("themes/default/no.twig", "{% include 'none.twig' %}"),
            ("content/list.md", "---\nTemplate: list\n---\n"),
            ("themes/default/list.twig", list),
        ],
        None,
    );
    let page = export.text("list/index.html");
    assert!(page.contains(">Plan</a>") && page.contains(">Later</a>"));
    let notes: Vec<&str> = export.report.notes.iter().map(|note| &*note.text).collect();
    let dead = "but its title may show, with a dead link, on: list";
    assert_eq!(
        notes[..3],
        [
            &*format!("The page content/later.md isn't in the export, as it gave an error, {dead}"),
            &*format!("The draft content/_more/index.md isn't in the export, {dead}"),
            &*format!("The draft content/_plan.md isn't in the export, {dead}"),
        ],
        "{notes:#?}"
    );
    assert!(!export.notes("other").contains("isn't there"));
}

#[test]
fn the_same_note_comes_once() {
    let export = Export::of(
        &[
            ("content/a.md", "---\na: 'b\n---\nx"),
            ("content/b.md", "---\na: 'b\n---\nx"),
        ],
        None,
    );
    let notes = export.notes("other");
    let both = "(in 2 files: content/a.md, content/b.md)";
    assert_eq!(notes.matches("a quote is not closed").count(), 1, "{notes}");
    assert!(notes.contains(both), "{notes}");
}

#[test]
fn pages_whose_files_clash_are_noted() {
    let export = Export::of(
        &[("content/404.html.md", "x"), ("content/index.html.md", "x")],
        None,
    );
    // The page for the whole site is the one that hosts look for.
    assert_eq!(export.skipped("404.html"), "clash");
    assert_eq!(export.skipped("index.html"), "clash");
    assert_eq!(export.text("index.html"), "<p>Welcome</p>");
    assert!(export.text("404.html").contains("Error 404"));
}

#[test]
fn odd_names_are_noted() {
    let site = folder(&[("content/News.md", "x"), ("content/news/first.md", "x")]);
    if cfg!(not(windows)) {
        write(site.path(), "content/aux.md", "x");
        write(site.path(), "content/what?.md", "x");
        write(site.path(), "images/a:b.png", "x");
    }
    let notes = Export::from(site, None).notes("other");
    assert!(notes.contains("differ only by capitals"), "{notes}");
    if cfg!(not(windows)) {
        let odd = "Windows can't have files with these names: ";
        let line = notes.lines().find(|line| line.starts_with(odd)).unwrap();
        for name in ["aux/index.html", "what?/index.html", "images/a:b.png"] {
            assert!(line.contains(name), "{line}");
        }
    }
}

#[test]
fn what_needs_a_server_is_noted() {
    let export = Export::of(
        &[
            ("content/list.md", "---\nTemplate: list\n---\n"),
            ("content/find.md", "---\nTemplate: find\n---\n"),
            ("content/away.md", "---\nTemplate: away\n---\n"),
            ("themes/default/index.twig", "x"),
            (
                "themes/default/list.twig",
                r#"{{ url_param('page', 'int') }}<a href="{{ 'list'|link('page=2') }}">
                <a href="{{ base_url }}/mail.php">"#,
            ),
            (
                "themes/default/find.twig",
                r#"<form action="{{ 'list'|link }}"><input name="q"></form>"#,
            ),
            (
                "themes/default/away.twig",
                r#"<form action="https://forms.example/a"></form>"#,
            ),
            ("plugins/PicoMail.php", "<?php"),
            ("plugins/20-Other/Other.php", "<?php"),
            ("plugins/Off.php", "<?php"),
            ("config/config.yml", "Off.enabled: false"),
        ],
        None,
    );
    let page = export.text("list/index.html");
    assert!(page.contains(r#"href="../list/?page=2""#), "{page}");
    let notes = export.notes("query");
    assert!(notes.contains("without: page list\n"), "{notes}");
    assert!(notes.contains("the link list/?page=2 leads"), "{notes}");
    let notes = export.notes("form");
    assert!(notes.ends_with("page does: page find\n"), "{notes}");
    let notes = export.notes("php");
    assert!(notes.contains("mail.php can't work"), "{notes}");
    let notes = export.notes("plugin");
    assert!(notes.ends_with("missing: Other, PicoMail\n"), "{notes}");
}

#[test]
fn php_files_that_are_left_out_are_named_in_one_note() {
    let about = "PHP files aren't in the export, and what they do is lost:";
    let few = [
        ("contact.php", "<?php"),
        ("shop/a.php.bak", "<?php"),
        ("index.php", "<?php"),
        ("plugins/A.php", "<?php"),
        ("vendor/a.php", "<?php"),
        ("themes/default/f.php", "<?php"),
    ];
    let notes = Export::of(&few, None).notes("php");
    let names = "contact.php, shop/a.php.bak, themes/default/f.php";
    assert_eq!(notes, format!("{about} {names}\n"));
    let more: Vec<String> = (1..=6).map(|n| format!("form/{n}.php")).collect();
    let site: Vec<(&str, &str)> = more.iter().map(|name| (&**name, "<?php")).collect();
    let notes = Export::of(&site, None).notes("php");
    let lines = "\n    form/1.php\n    form/2.php\n";
    assert!(notes.starts_with(&format!("{about}{lines}")), "{notes}");
    assert_eq!(notes.lines().count(), 7);
    assert_eq!(Export::of(&few[2..5], None).notes("php"), "");
}

/// Old themes work without it, so nothing is missing from the site.
#[test]
fn pico_deprecated_has_a_note_of_its_own() {
    let deprecated = ("plugins/PicoDeprecated/PicoDeprecated.php", "<?php");
    let notes = Export::of(&[deprecated], None).notes("plugin");
    assert!(notes.starts_with("the plugin PicoDeprecated isn't run: plugins for older"));
    assert!(notes.ends_with("work without it\n") && notes.lines().count() == 1);
    let both = [deprecated, ("plugins/PicoMail.php", "<?php")];
    let notes = Export::of(&both, None).notes("plugin");
    assert!(notes.contains("is missing: PicoMail\n"), "{notes}");
    assert_eq!(notes.lines().count(), 2, "{notes}");
}

#[test]
fn style_sheets_that_need_the_top_folder_are_noted() {
    let export = Export::of(
        &[
            ("assets/a.css", "a { b: url(/assets/b.css) }"),
            (
                "assets/b.css",
                "a { b: url(a.css) } c { d: url(//x/a.png) }",
            ),
        ],
        None,
    );
    let notes = export.notes("other");
    let note = "top folder of its host: assets/a.css\n";
    assert!(notes.contains(note), "{notes}");
    // It is sent as it is.
    assert_eq!(export.text("assets/a.css"), "a { b: url(/assets/b.css) }");
}

#[test]
fn an_export_goes_only_into_an_empty_folder_outside_the_site() {
    let site = folder(&[("assets/a.png", "x")]);
    let root = site.path();
    let refused = |out: &Path, why: &str| {
        let before = files(root);
        let error = build(root, out, None).error.unwrap();
        assert!(error.contains(why), "{error}");
        assert_eq!(files(root), before);
    };
    refused(root, "is not empty");
    for name in ["content", "themes", "assets"] {
        let out = root.join(name).join("new/out");
        refused(&out, "is in the site's own folder");
        assert!(!root.join(name).join("new").exists());
    }
    // Windows takes the `..` off before it looks for `x`, which isn't there.
    let why = if cfg!(windows) {
        "is in the site's own folder"
    } else {
        "cannot use"
    };
    refused(&root.join("x/../assets/out"), why);
    // Nor anywhere else in it, as the next export would take it along.
    fs::create_dir(root.join("public")).unwrap();
    for out in ["public", "public/new", "a/b/c", "images/out"] {
        refused(&root.join(out), "is in the site's own folder");
    }
    assert!(!root.join("a").exists());
}

#[cfg(unix)]
#[test]
fn links_on_the_disk_are_not_followed() {
    use std::os::unix::fs::symlink;

    let secret = tempfile::tempdir().unwrap();
    write(secret.path(), "secret.txt", "SECRET");
    write(secret.path(), "secret.md", "SECRET");
    let site = folder(&[("assets/a.png", "x"), ("images/a.png", "x")]);
    let root = site.path();
    for name in ["assets/a", "images/a", "content/a", "top"] {
        symlink(secret.path(), root.join(name)).unwrap();
        let file = root.join(format!("{name}.txt"));
        symlink(secret.path().join("secret.txt"), file).unwrap();
    }
    symlink(secret.path().join("secret.md"), root.join("content/b.md")).unwrap();
    let export = Export::from(site, None);
    let wanted = ["404.html", "assets/a.png", "images/a.png", "index.html"];
    assert_eq!(export.files(), wanted);
    let notes = export.notes("left-out");
    for name in ["images/a", "top.txt", "content/a"] {
        assert!(notes.contains(name), "{name}: {notes}");
    }

    // Nor is a link in the place of the export.
    let empty = tempfile::tempdir().unwrap();
    let out = export.site.path().join("out");
    symlink(empty.path().join("gone"), &out).unwrap();
    assert!(build(export.site.path(), &out, None).error.is_some());
    assert!(!empty.path().join("gone").exists());
}

#[test]
fn a_site_without_a_page_gives_nothing() {
    let site = folder(&[
        ("content/index.md", "---\nTemplate: [bad]\n---\n"),
        ("assets/a.png", "x"),
    ]);
    let parent = tempfile::tempdir().unwrap();
    let out = parent.path().join("out");
    let report = build(site.path(), &out, None);
    let error = report.error.unwrap();
    assert!(error.starts_with("no page could be made"), "{error}");
    assert!(error.contains("content/index.md"), "{error}");
    assert!(report.pages.is_empty());
    assert_eq!(files(&out).len(), 0);
}

#[test]
fn the_command_writes_a_report() {
    let site = folder(&[
        ("content/a.md", "---\nTemplate: [none]\n---\n"),
        ("config/config.yml", "site_title: Island"),
    ]);
    let work = tempfile::tempdir().unwrap();
    let run = |out: &str, root: &Path| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_alola"));
        command.current_dir(work.path());
        command.args(["build", "--report", "r.json", "--out", out]);
        let ended = command.arg("--root").arg(root).output().unwrap();
        let report = fs::read_to_string(work.path().join("r.json")).unwrap();
        let report: Json = serde_json::from_str(&report).unwrap();
        (ended, report)
    };
    let (ended, report) = run("out", site.path());
    assert_eq!(ended.status.code(), Some(0), "{ended:?}");
    assert_eq!(report["alola"], env!("CARGO_PKG_VERSION"));
    assert_eq!(report["title"], "Island");
    assert_eq!(report["theme"], "default");
    assert_eq!(report["error"], Json::Null);
    assert_eq!(report["assets"], 0);
    assert_eq!(report["skipped"][0]["what"], "a");
    assert_eq!(report["skipped"][0]["why"], "error");
    let page = serde_json::json!({ "url": "", "file": "index.html" });
    assert!(report["pages"].as_array().unwrap().contains(&page));
    // The place of the site is nobody's business.
    let place = shown(site.path());
    assert!(!report.to_string().contains(&place), "{report}");

    // The second time it isn't empty.
    let (ended, report) = run("out", site.path());
    assert_eq!(ended.status.code(), Some(1));
    assert!(report["error"].as_str().unwrap().contains("not empty"));
    assert_eq!(report["pages"], serde_json::json!([]));
    assert!(String::from_utf8_lossy(&ended.stderr).contains("not empty"));
    let (ended, report) = run("other", &work.path().join("none"));
    assert_eq!(ended.status.code(), Some(1));
    assert!(report["error"].as_str().unwrap().contains("no folder"));
}

#[cfg(unix)]
#[test]
fn files_that_cannot_be_read_are_noted_first_or_stop_the_export() {
    use std::os::unix::fs::PermissionsExt;

    let close = |site: &TempDir, names: &[&str]| {
        for name in names {
            let closed = fs::Permissions::from_mode(0o0);
            fs::set_permissions(site.path().join(name), closed).unwrap();
        }
    };
    let files = [
        ("themes/default/a.css", "a {}"),
        ("themes/default/b.css", "a {}"),
        ("assets/a.png", "x"),
    ];
    let site = folder(&files);
    close(&site, &["themes/default/a.css", "assets/a.png"]);
    let export = Export::from(site, None);
    assert_eq!(export.others(), ["themes/default/b.css"]);
    let first = &export.report.notes[0];
    assert_eq!(first.kind, "left-out");
    for name in ["themes/default/a.css", "assets/a.png"] {
        assert!(first.text.contains(name), "{}", first.text);
    }

    // None of the theme's, though there is another file.
    let site = folder(&files);
    close(&site, &["themes/default/a.css", "themes/default/b.css"]);
    let out = tempfile::tempdir().unwrap();
    let report = build(site.path(), out.path(), None);
    assert!(report.error.unwrap().contains("theme"));
    assert_eq!(files_of(out.path()), 0);
}

#[cfg(unix)]
fn files_of(dir: &Path) -> usize {
    files(dir).len()
}

#[test]
fn links_for_sharing_hold_the_whole_address() {
    let sources = [
        r#"<a href="https://share.example/sharer.php?u={{ current_page.url }}">"#,
        r#"<a href="mailto:?subject=A&amp;body=See {{ current_page.url }}">"#,
        r#"<a onclick="window.open('https://share.example/?u={{ current_page.url }}')">"#,
        r#"<a href="//share.example/?u={{ base_url }}">"#,
    ];
    let check = |address, wanted: [&str; 4]| {
        let rows: Vec<(&str, &str)> = sources.into_iter().zip(wanted).collect();
        becomes("about", "", address, &rows);
    };
    check(
        Some("https://new.example/a"),
        [
            r#"<a href="https://share.example/sharer.php?u=https://new.example/a/about/">"#,
            r#"<a href="mailto:?subject=A&amp;body=See https://new.example/a/about/">"#,
            r#"<a onclick="window.open('https://share.example/?u=https://new.example/a/about/')">"#,
            r#"<a href="//share.example/?u=https://new.example/a">"#,
        ],
    );
    let site = [("themes/default/index.twig", sources[0])];
    let notes = Export::of(&site, None).notes("other");
    assert!(notes.contains("whole addresses"), "{notes}");
}

#[test]
fn a_link_with_only_a_query_can_name_a_page() {
    becomes(
        "notes/first",
        "",
        None,
        &[
            (r#"<a href="?about">"#, r#"<a href="../../about/">"#),
            (
                r#"<a href="?notes/two%20words#a">"#,
                r#"<a href="../../notes/two%20words/#a">"#,
            ),
            (r#"<a href="?a=1">"#, r#"<a href="?a=1">"#),
        ],
    );
}

/// Nobody may see the address that the pages are made with.
#[test]
fn no_piece_of_the_made_up_address_is_left() {
    let sources = [
        "{{ base_url|upper }}/ABOUT",
        "{{ base_url|title }}",
        "{{ base_url|slice(0, 18) }}",
        "{{ base_url|slice(12) }}",
        "{{ base_url|slice(8) }}",
        "{{ base_url|replace({'https://': ''}) }}/about",
        r#"<a href="{{ base_url|slice(0, 4) }}">"#,
        r#"<a href="{{ base_url|slice(0, 10) }}">"#,
        "{{ base_url|slice(0, 10) }}...",
    ];
    for source in sources {
        let site = [("themes/default/index.twig", &*format!("({source})"))];
        for address in [None, Some("https://new.example/a")] {
            let export = Export::of(&site, address);
            let host = made_up_host();
            let page = export.text("index.html").to_lowercase();
            for length in 6..=host.len() {
                for start in 0..=host.len() - length {
                    let piece = &host[start..start + length];
                    assert!(!page.contains(piece), "{source}: {page}");
                }
            }
            for cut in ["\"http\"", "https://x"] {
                assert!(!page.contains(cut), "{source}: {page}");
            }
            let notes = export.notes("other");
            assert!(
                notes.contains("changes the site's address"),
                "{source}: {notes}"
            );
        }
    }
    let export = Export::of(
        &[("themes/default/index.twig", sources[5])],
        Some("https://new.example/a"),
    );
    assert_eq!(export.text("index.html"), "new.example/a/about");
}

/// The host in the program's own source, as a template can see it.
fn made_up_host() -> String {
    let source = include_str!("../src/export/address.rs");
    let list = source.split_once("const HOSTS").unwrap().1;
    list.split('"').nth(1).unwrap().to_owned()
}

/// As in feeds, which are read from anywhere.
#[test]
fn addresses_that_start_with_a_slash_are_whole_in_feeds() {
    let data = r#"<script type="application/ld+json">{"url": "/about", "image": "\/assets\/a.png", "name": "/x"}</script>"#;
    let feed = "<?xml version=\"1.0\"?>\n<!-- made by hand -->\n<?xml-stylesheet href=\"/assets/a.css\"?>\n\
                <rss><link>/about</link><enclosure url=\"/assets/a.png?a=1&amp;b=2\"/><title>/x</title></rss>";
    let export = Export::of(
        &[
            ("content/about.md", "x"),
            ("content/feed.md", "---\nTemplate: feed\n---\n"),
            ("assets/a.png", "x"),
            ("themes/default/index.twig", data),
            ("themes/default/feed.twig", feed),
        ],
        Some("https://new.example/a"),
    );
    let page = export.text("index.html");
    let wanted = r#"{"url": "https://new.example/a/about/", "image": "https:\/\/new.example\/a\/assets\/a.png", "name": "/x"}"#;
    assert!(page.contains(wanted), "{page}");
    let made = export.text("feed/index.html");
    for wanted in [
        "<link>https://new.example/a/about/</link>",
        "url=\"https://new.example/a/assets/a.png?a=1&amp;b=2\"",
        "<title>/x</title>",
    ] {
        assert!(made.contains(wanted), "{made}");
    }
    assert!(export.notes("other").contains("this is no HTML"));
}

#[test]
fn what_is_round_a_changed_address_stays_as_it_is_written() {
    becomes(
        "about",
        "",
        None,
        &[
            (
                r#"<a href="{{ base_url }}/about?a=1&b=2&#38;c='&eacute;'#x">"#,
                r#"<a href="../about/?a=1&b=2&#38;c='&eacute;'#x">"#,
            ),
            (
                r#"<p style="font: 'A &quot;B&quot;'; background: url({{ base_url }}/assets/a.png)">"#,
                r#"<p style="font: 'A &quot;B&quot;'; background: url(../assets/a.png)">"#,
            ),
            (
                r#"<style>@import "/themes/default/a.css"; @IMPORT url('/themes/default/a.css');</style>"#,
                r#"<style>@import "../themes/default/a.css"; @IMPORT url('../themes/default/a.css');</style>"#,
            ),
        ],
    );
}

#[test]
fn a_front_page_that_is_not_made_is_noted_first() {
    let export = Export::of(
        &[
            ("content/index.md", "---\nTitle: [\n---\nx"),
            ("content/about.md", "x"),
            ("users.csv", "x"),
            ("a.png", "x"),
        ],
        None,
    );
    let first = &export.report.notes[0].text;
    assert!(first.starts_with("the front page"), "{first}");
    assert!(first.contains("no index.html at the top"), "{first}");
}

/// Nothing is made if nobody can learn what it was.
#[test]
fn the_report_is_opened_before_anything_is_made() {
    let site = folder(&[]);
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out");
    let run = |report: &Path| {
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_alola"));
        command.arg("build").arg("--root").arg(site.path());
        command.arg("--out").arg(&out).arg("--report").arg(report);
        command.output().unwrap()
    };
    let failed = run(&dir.path().join("missing/report.json"));
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("cannot write"));
    assert!(!out.exists());
    let report = dir.path().join("report.json");
    assert!(run(&report).status.success());
    assert!(fs::read_to_string(report).unwrap().contains("\"pages\""));
}

/// Each page is made anyway, so its text is only read once.
#[test]
fn doubts_about_markdown_come_from_the_pages_that_are_made() {
    let export = Export::of(
        &[
            ("content/a.md", "x\n\n<div>\nb"),
            ("content/_b.md", "<div>\nb"),
        ],
        None,
    );
    let notes = export
        .report
        .notes
        .iter()
        .filter(|note| note.kind == "markdown");
    let files: Vec<&str> = notes.filter_map(|note| note.file.as_deref()).collect();
    assert_eq!(files, ["content/a.md"]);
}

/// Only what can be no word of the author's is taken for a piece of the address.
#[test]
fn the_words_of_the_author_stay() {
    let host = made_up_host();
    let own = format!(
        "alolaexport7q2x9k ALOLAE [export7](/files/export7.xlsx) {} https://{} {{{{ base_url }}}}",
        host.to_uppercase(),
        &host[..4]
    );
    let site = [
        ("content/words.md", &*own),
        ("files/export7.xlsx", "x"),
        (
            "themes/default/index.twig",
            "{{ content }}{{ base_url|slice(0, 14) }}!",
        ),
    ];
    let export = Export::of(&site, None);
    let page = export.text("words/index.html");
    for wanted in [
        "alolaexport7q2x9k ALOLAE",
        "href=\"../files/export7.xlsx\"",
        &host.to_uppercase(),
        &format!("https://{}<", &host[..4]),
    ] {
        assert!(page.contains(wanted), "{wanted}: {page}");
    }
    assert!(page.ends_with("</p>!"), "{page}");
    assert_eq!(export.others(), ["files/export7.xlsx"]);
}

#[test]
fn the_report_cannot_be_in_the_export() {
    let site = folder(&[]);
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out");
    for is_there in [false, true] {
        if is_there {
            fs::create_dir(&out).unwrap();
        }
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_alola"));
        command.arg("build").arg("--root").arg(site.path());
        command.arg("--out").arg(&out);
        let run = command.arg("--report").arg(out.join("report.json"));
        let run = run.output().unwrap();
        assert!(!run.status.success());
        let error = String::from_utf8_lossy(&run.stderr);
        assert!(
            error.contains("the report can't be in the folder of the export"),
            "{error}"
        );
        assert_eq!(files(dir.path()), Vec::<String>::new());
    }
}

#[cfg(unix)]
#[test]
fn an_error_on_the_files_of_the_theme_names_only_those() {
    use std::os::unix::fs::PermissionsExt;

    let site = folder(&[
        ("themes/default/a.css", "a {}"),
        ("assets/a.png", "x"),
        ("assets/b.png", "x"),
    ]);
    for name in ["themes/default/a.css", "assets/a.png"] {
        let closed = fs::Permissions::from_mode(0o0);
        fs::set_permissions(site.path().join(name), closed).unwrap();
    }
    let out = tempfile::tempdir().unwrap();
    let error = build(site.path(), out.path(), None).error.unwrap();
    assert!(
        error.ends_with("can be read: themes/default/a.css"),
        "{error}"
    );
}

#[test]
fn notes_do_not_hold_the_made_up_address() {
    let export = Export::of(
        &[
            ("content/about.md", "x"),
            ("content/bad.md", "---\nTemplate: bad\n---\n"),
            (
                "themes/default/bad.twig",
                "{{ include(base_url ~ '/none') }}",
            ),
            (
                "themes/default/index.twig",
                "<a href='{{ base_url }}/about?u={{ base_url|url_encode }}&v={{ base_url }}'>
                 <a href='/none/{{ base_url|url_encode }}'><a href='/gone?{{ base_url|upper }}'>
                 <a href='/{{ base_url|slice(8, 9) }}.png'>",
            ),
        ],
        None,
    );
    let json = export.report.to_json().to_lowercase();
    let host = made_up_host();
    for start in 0..host.len() - 6 {
        assert!(!json.contains(&host[start..start + 6]), "{json}");
    }
    assert!(json.contains("about/?u="), "{json}");
}

fn made_up_hosts() -> Vec<String> {
    let source = include_str!("../src/export/address.rs");
    let list = source.split_once("const HOSTS").unwrap().1;
    list.split('"')
        .skip(1)
        .step_by(2)
        .take(4)
        .map(str::to_owned)
        .collect()
}

/// Such as a picture in base64, where `//` and any letters can follow.
#[test]
fn two_letters_are_no_piece_of_the_made_up_address() {
    let hosts = made_up_hosts();
    let picture: String = hosts
        .iter()
        .map(|host| format!("AAAA//{}BBBB", &host[..2]))
        .collect();
    let front = format!("---\nshop: {}books.example\n---\n{picture}", &hosts[0][..2]);
    let svg = format!("<svg>AAAA//{}CCCC</svg>", &hosts[0][..5]);
    let export = Export::of(
        &[
            ("content/index.md", &front),
            ("themes/default/a.svg", &svg),
            (
                "themes/default/index.twig",
                "{{ content }}<a href=\"https://{{ meta.shop }}\">{% include 'a.svg' %}",
            ),
        ],
        None,
    );
    let page = export.text("index.html");
    let shop = format!("https://{}books.example", &hosts[0][..2]);
    for wanted in [&*picture, &*shop, &*svg] {
        assert!(page.contains(wanted), "{wanted}: {page}");
    }
    assert!(!export.notes("other").contains("changes the site's address"));
}

#[test]
fn an_included_file_is_searched_for_the_made_up_address_too() {
    let hosts = made_up_hosts();
    let svg = format!("<svg>{}</svg>", &hosts[0][3..12]);
    let export = Export::of(
        &[
            ("themes/default/a.svg", &svg),
            ("themes/default/index.twig", "{% include 'a.svg' %}"),
        ],
        None,
    );
    assert_eq!(export.text("index.html"), svg);

    // With all of them, there is none to take.
    let site = folder(&[("content/big.md", &hosts.join(" "))]);
    let out = tempfile::tempdir().unwrap();
    let error = build(site.path(), out.path(), None).error.unwrap();
    assert!(error.contains("content/big.md"), "{error}");
    assert!(error.contains("hint: "), "{error}");
}

/// Each address asks what is before it. That once took longer for each more.
#[test]
fn many_addresses_in_one_text_take_no_long_time() {
    for (before, between, after) in [
        ("<!--", "|", "-->"),
        ("<script>/*", "|", "*/</script>"),
        ("<p title='", "|", "'>"),
        ("<p>", "|", "</p>"),
        ("<p>", " ", "</p>"),
    ] {
        let links = format!("{{{{ base_url }}}}/a.png{between}").repeat(40_000);
        let template = format!("{before}{links}{after}");
        let start = std::time::Instant::now();
        let export = Export::of(&[("themes/default/index.twig", &template)], None);
        let took = start.elapsed();
        assert!(!export.text("index.html").contains("://"));
        assert!(took < at_most(10.0), "{before}: {took:?}");
    }
}

/// Old themes print these. They are places on somebody's computer.
#[test]
fn no_folder_of_the_computer_is_in_a_page_of_an_old_theme() {
    let site = folder(&[
        ("themes/default/pico-theme.yml", "api_version: 1"),
        (
            "themes/default/index.twig",
            "{{ base_dir }},{{ theme_dir }},{{ _context['base_dir'] }}",
        ),
    ]);
    let real = site.path().canonicalize().unwrap();
    let export = Export::from(site, None);
    let page = export.text("index.html");
    assert!(page.starts_with("/site,/site/themes/default,"), "{page}");
    for place in [export.site.path(), &real] {
        let name = place.file_name().unwrap().to_str().unwrap();
        assert!(!page.contains(name), "{page}");
    }
    let notes = export.notes("other");
    assert!(
        notes.contains("base_dir") && notes.contains("/site"),
        "{notes}"
    );
    assert!(!notes.contains("visitors can see them"), "{notes}");
}

#[test]
fn a_failed_build_leaves_no_folder() {
    let site = folder(&[("themes/default/index.twig", "{{ nothing.at.all() }}")]);
    let place = tempfile::tempdir().unwrap();
    let out = place.path().join("new/deep/out");
    let report = build(site.path(), &out, None);
    assert!(report.error.is_some());
    assert_eq!(fs::read_dir(place.path()).unwrap().count(), 0);

    // One that was there stays.
    let out = place.path().join("mine");
    fs::create_dir(&out).unwrap();
    assert!(build(site.path(), &out, None).error.is_some());
    assert!(out.is_dir());
}

/// Its old text goes only when the new one is there.
#[test]
fn the_report_is_not_emptied_before_the_site_is_read() {
    let site = folder(&[("content/index.md", "Front page")]);
    let place = tempfile::tempdir().unwrap();
    let run = |out: &Path, report: &Path| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_alola"));
        command.arg("build").arg("--root").arg(site.path());
        let run = command.arg("--out").arg(out).arg("--report").arg(report);
        run.output().unwrap()
    };
    let out = place.path().join("out");
    let page = site.path().join("content/index.md");
    run(&out, &page);
    let made = fs::read_to_string(out.join("index.html")).unwrap();
    assert!(made.contains("Front page"), "{made}");
    // A longer text from before leaves nothing behind.
    let report = place.path().join("report.json");
    fs::write(&report, "x".repeat(100_000)).unwrap();
    run(&place.path().join("out2"), &report);
    let text = fs::read_to_string(&report).unwrap();
    serde_json::from_str::<Json>(&text).expect(&text);
}

#[test]
fn many_links_in_a_style_or_a_feed_take_no_long_time() {
    for (before, between, after) in [
        ("<style>", "a{b:url(/x)}", "</style>"),
        ("<style>", "@import '/x';", "</style>"),
        ("<?xml version='1.0'?><a>", ">/x", ""),
        ("<?xml version='1.0'?><a>", ">/x", "<"),
        ("<?xml version='1.0'?><a>", ">/x y", "<"),
    ] {
        let template = format!("{before}{}{after}", between.repeat(150_000));
        let site = [("themes/default/index.twig", &*template)];
        let start = std::time::Instant::now();
        let export = Export::of(&site, Some("https://new.example/"));
        let took = start.elapsed();
        assert!(export.files().contains(&"index.html".into()));
        assert!(took < at_most(10.0), "{between}: {took:?}");
    }
}

/// What the page that a template gives is as a file.
fn with_template(template: &str) -> String {
    let files = [
        ("themes/default/index.twig", template),
        ("content/index.md", "x"),
    ];
    Export::of(&files, None).raw("index.html")
}

const META: &str = "<meta charset=\"utf-8\">";

/// Many hosts don't say it, and then browsers guess.
#[test]
fn pages_say_that_they_are_utf_8() {
    let comment = format!("<!-- {} -->", "é".repeat(600));
    let far = format!("<head>|{comment}<meta charset=utf-8></head>");
    // The `|` is where it goes.
    let rows = [
        "<!DOCTYPE html>\n<html>\n<head>|\n<title>é</title></head>",
        "<!doctype html><HTML LANG=en><HEAD data-a='>' prefix=\"og: x\">|<title>é</title>",
        // Without a doctype at the start, browsers go into another mode.
        "<!-- <head> --> <!DOCTYPE html> <!-- a --> <html><!-- <head> --><head>|é",
        "<?xml version=\"1.0\"?>\n<!DOCTYPE html PUBLIC \"a\" \"b\"><html xmlns=\"c\"><head>|</head>",
        "<!--><!DOCTYPE html><head>|",
        "<!-- a --!><!DOCTYPE html><head>|",
        // No head.
        "<!DOCTYPE html>\n|<title>é</title><p>é",
        "<!DOCTYPE html><html>|<body class=a>é</body></html>",
        "<!DOCTYPE html><html>|<header>é</header><head></head>",
        "<!DOCTYPE html>|é<p>",
        "<!DOCTYPE html>|<script>'<head>'</script><head></head>",
        "<!DOCTYPE html>|",
        "<!-- a -->|<body>é</body>",
        // These don't count.
        "<head>|<!-- <meta charset=utf-8> --><title><meta charset=utf-8></title>",
        "<head>|<script>'<meta charset=utf-8>'</script>",
        "<head>|<noscript><meta charset=utf-8></noscript>",
        "<head>|<metadata charset=utf-8><meta name=charset content=utf-8>",
        "<head>|<meta content='text/html; charset=utf-8'>",
        "<head>|<meta http-equiv=content-type content=text/html>",
        "<head>|<meta data-charset=utf-8>",
        // The first one counts, and it is wrong.
        "<head>|<meta charset=\"iso-8859-1\"><meta charset=utf-8>",
        "<html>|<meta charset=latin1><head></head>",
        // Browsers don't take these for UTF-8.
        "<html><head>|</head x=\"<meta charset=utf-8>\"><body>é",
        "<html><head>|</ <meta charset=utf-8>é",
        "<html><head>|<plaintext><meta charset=utf-8>é",
        "<head>|<meta charset=''utf-8''>",
        "<head>|<meta charset='\u{a0}utf-8'>",
        "<head>|<meta charset=utf-8",
        "<head>|<meta http-equiv=' content-type' content='text/html; charset=utf-8'>",
        "<head>|<meta http-equiv=content-type content=\"text/html; charset='utf-8\">",
        "<head>|<meta http-equiv=content-type content=\"text/html; charset=''utf-8''\">",
        "<head>|<meta http-equiv=content-type content='text/html; charset=\u{a0}utf-8'>",
        "<head>|<meta http-equiv=content-type content='charset a; charset=latin1'><meta charset=utf-8>",
        "<head>|<meta http-equiv=Content-Type content='text/html; charset=windows-1252'>",
        &far,
    ];
    for row in rows {
        let source = row.replacen('|', "", 1);
        assert_eq!(with_template(&source), row.replacen('|', META, 1), "{row}");
    }
    let near = format!(
        "<head><title>{}</title><meta charset=utf-8></head>",
        "a".repeat(900)
    );
    for row in [
        &*near,
        "<head><title>é</title><META CharSet = 'UTF-8' ></head>",
        "<head><meta charset=utf8></head>",
        "<head><meta/charset=\"utf-8\"/></head>",
        "<head><meta http-equiv=content-type content='charset a; charset=utf-8;a'></head>",
        "<p>é</p><meta charset=utf-8>",
        // XML has to start with this, and is in UTF-8 without a word.
        "<?xml version=\"1.0\"?><svg><title>é</title></svg>",
        "<html><meta content=\"text/html; CHARSET = 'utf-8'\" http-equiv=\"Content-type\">",
        "\u{feff}<!DOCTYPE html><head></head>é",
        "",
        "<!-- é",
        "<!DOCTYPE html",
        "<rss><title>é</title></rss>",
        "{\"a\": \"é\"}",
    ] {
        assert_eq!(with_template(row), row);
    }
    // The tag has to be over by then.
    let start = "<head><title></title>".len();
    for (length, is_near) in [(1024, true), (1025, false)] {
        let meta = "<meta charset=utf-8>";
        let title = "a".repeat(length - start - meta.len());
        let made = with_template(&format!("<head><title>{title}</title>{meta}"));
        assert_eq!(!made.contains(META), is_near, "{length}");
    }
}

/// Scripts can read such a page, and a tag would be wrong there. A byte order mark
/// isn't, and browsers trust it as well.
#[test]
fn a_part_of_a_page_gets_a_mark() {
    for text in [
        "var words = ['é', '<b>'];",
        " é <b>é</b>",
        "<p>é</p>",
        "\n <header>é</header>",
        "<!-- a --><li>é</li>",
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><title>é</title></svg>",
        "<opml><head><title>é</title></head></opml>",
        "<!DOCTYPE svg PUBLIC \"a\" \"b\"><svg><title>é</title></svg>",
        "<meta charset=latin1><p>é</p>",
    ] {
        assert_eq!(with_template(text), format!("\u{feff}{text}"));
    }
}

#[test]
fn the_page_for_what_is_not_there_is_utf_8_and_files_stay() {
    let own = "<head></head>é";
    let files = [
        ("themes/default/index.twig", "<head></head>{{ content }}"),
        ("themes/default/own.html", own),
        ("assets/own.html", own),
    ];
    let export = Export::of(&files, Some("https://e.example"));
    for page in ["index.html", "404.html"] {
        let wanted = format!("<head>{META}</head>");
        assert!(export.raw(page).starts_with(&wanted), "{page}");
    }
    assert_eq!(export.raw("assets/own.html"), own);
    let site = Site::load(export.site.path()).unwrap();
    assert!(!get(&site, "/").body.contains("charset"));
}

#[test]
fn many_comments_take_no_long_time() {
    for part in [
        "<!---->",
        "<!-- - -- ",
        "<html>",
        "<html a",
        "<!a>",
        "<meta ",
        "<",
    ] {
        let start = Instant::now();
        with_template(&part.repeat(100_000));
        assert!(start.elapsed() < at_most(10.0), "{part}");
    }
    // Each has another name.
    let names: String = (0..150_000).map(|n| format!(" a{n}=b")).collect();
    let start = Instant::now();
    with_template(&format!("<head{names}><p{names}>"));
    assert!(start.elapsed() < at_most(10.0));
}

/// A folder of the owner's own, beside Pico's.
const CV: &[(&str, &str)] = &[
    (
        "cv/index.html",
        "<link rel=stylesheet href=cv.css><a href='cv%20long.pdf'>a</a><a href=../talks/>b</a>\
         <script src=/js/_cv.js></script>",
    ),
    ("cv/cv.css", "a { b: url(_bg.png) }"),
    ("cv/_bg.png", "x"),
    ("cv/cv long.pdf", "x"),
    ("cv/notes.pdf", "x"),
    ("js/_cv.js", "x"),
    (
        "talks/index.htm",
        "<a href='/cv'>back</a><a href=one/>one</a>",
    ),
    (
        "talks/one/index.html",
        "<a href='https://old.example/cv/'>back</a>",
    ),
    ("talks/two/index.html", "x"),
];

fn with_cv(more: &[(&str, &str)], address: Option<&str>) -> Export {
    let settings = [("config/config.yml", "base_url: https://old.example/")];
    Export::of(&[CV, &settings, more].concat(), address)
}

#[test]
fn a_linked_folder_with_nothing_to_show_is_noted() {
    let export = Export::of(
        &[
            (
                "content/index.md",
                "[a](/photos) [b](/tool/) [c](/gone) [d](/assets/) [e](/list)",
            ),
            ("photos/a.jpg", "x"),
            ("tool/index.php", "<?php"),
            ("list/a.pdf", "x"),
            ("assets/a.png", "x"),
        ],
        None,
    );
    let notes = export.notes("left-out");
    for name in ["photos", "list"] {
        let wanted = format!("{name} is a folder without an index.html");
        assert!(notes.contains(&wanted), "{notes}");
    }
    let php = export.notes("php");
    assert!(
        php.contains("tool/index.php can't work") && php.contains("it is PHP"),
        "{php}"
    );
    let others = export.notes("other");
    assert!(others.contains("gone isn't there"), "{others}");
    assert_eq!(others.matches("isn't there").count(), 1, "{others}");
    assert!(!notes.contains("assets"), "{notes}");
}

/// Links on the disk could lead anywhere.
#[cfg(unix)]
#[test]
fn a_folder_that_is_a_link_on_the_disk_stays_out() {
    let away = folder(&[("in/index.html", "SECRET")]);
    let site = folder(&[
        ("content/index.md", "[a](/cv) [b](/one)"),
        ("one/a.txt", "x"),
    ]);
    std::os::unix::fs::symlink(away.path().join("in"), site.path().join("cv")).unwrap();
    let file = away.path().join("in/index.html");
    std::os::unix::fs::symlink(file, site.path().join("one/index.html")).unwrap();
    let export = Export::from(site, None);
    assert_eq!(export.files(), ["404.html", "index.html", "one/a.txt"]);
    let notes = export.notes("left-out");
    assert!(
        notes.contains("links on the disk: cv, one/index.html"),
        "{notes}"
    );
}

#[test]
fn many_folders_in_a_row_take_no_long_time() {
    let site = folder(&[("content/index.md", "[a](/f/0)")]);
    for n in 0..3000 {
        let text = format!("<a href=../{}>a</a><a href=../0>b</a>", n + 1);
        write(site.path(), &format!("f/{n}/index.html"), &text);
    }
    let start = Instant::now();
    let export = Export::from(site, None);
    assert_eq!(export.report.assets, 3000);
    assert!(start.elapsed() < at_most(20.0), "{:?}", start.elapsed());
}

/// Pico's web server would send the page of the program.
#[test]
fn what_a_copied_page_needs_is_noted() {
    let export = Export::of(
        &[
            ("content/index.md", "[a](/cv) [b](/both)"),
            (
                "cv/index.html",
                "<base href=/pictures/><img src=a.png><a href=../gone.pdf>x</a>
                 <form action=/send.php></form><a href=/both>x</a><img src=/content/b.md>",
            ),
            ("content/b.md", "x"),
            ("pictures/a.png", "x"),
            ("both/index.html", "x"),
            ("both/index.php", "<?php"),
            ("assets/demo/index.html", "<a href=/talk/>x</a>"),
            ("talk/index.html", "x"),
            // One of the theme's templates is no page of the owner's.
            ("themes/default/old.html", "{{ a }}<a href=/never>x</a>"),
        ],
        Some("https://new.example/below"),
    );
    let files = export.files();
    for name in ["both/index.html", "pictures/a.png", "talk/index.html"] {
        assert!(files.contains(&name.into()), "{files:?}");
    }
    assert!(!files.contains(&"both/index.php".into()));
    let notes: Vec<&str> = export.report.notes.iter().map(|note| &*note.text).collect();
    let notes = notes.join("\n");
    for text in [
        "gone.pdf isn't there, but it is linked from cv/index.html",
        "content/b.md is left out, but it is linked from cv/index.html",
        "send.php can't work",
        "both/index.php is left out, as it is PHP",
    ] {
        assert!(notes.contains(text), "{text}\n{notes}");
    }
    assert!(!notes.contains("never"), "{notes}");
    // The note about whole addresses is for what Alola writes.
    assert!(!notes.contains("want whole addresses"), "{notes}");
}

#[test]
fn a_link_with_other_capitals_is_noted_as_such() {
    let export = Export::of(
        &[
            (
                "content/index.md",
                "[a](/CV) [b](/Cv/a.PDF) [c](/shop) [d](/Content/a.md)",
            ),
            ("cv/index.html", "x"),
            ("cv/a.pdf", "x"),
            ("shop/Index.HTML", "x"),
        ],
        None,
    );
    let others = export.notes("other");
    for (link, real) in [("CV", "cv"), ("Cv/a.PDF", "cv/a.pdf")] {
        let text = format!("{link} isn't there, but {real} is, and most web servers tell capitals");
        assert!(others.contains(&text), "{others}");
    }
    let notes = export.notes("left-out");
    assert!(
        notes.contains("shop is a folder without an index.html"),
        "{notes}"
    );
    assert!(notes.contains("rename shop/Index.HTML"), "{notes}");
    assert!(!notes.contains("CV"), "{notes}");
}

#[test]
fn many_folders_without_a_page_take_no_long_time() {
    let site = folder(&[]);
    let links: String = (0..6000).map(|n| format!("[a](/f/{n}/) ")).collect();
    write(site.path(), "content/index.md", &links);
    for n in 0..6000 {
        write(site.path(), &format!("f/{n}/a.png"), "x");
        write(site.path(), &format!("g/{n}/backup.zip"), "x");
    }
    let start = Instant::now();
    let export = Export::from(site, None);
    assert_eq!(export.report.assets, 12000);
    // Nobody reads that many notes.
    assert!(export.report.notes.len() < 50);
    assert!(export.notes("other").contains("5975 more links to folders"));
    assert!(start.elapsed() < at_most(15.0), "{:?}", start.elapsed());
}

#[test]
fn the_page_for_what_is_not_there_can_name_its_own_address() {
    let theme = "<link rel=\"canonical\" href=\"{{ current_page.url }}\">{{ content }}\
                 {% if current_page.id == '404' %}<a href=\"{{ base_url }}/404.html\">x</a>{% endif %}";
    let files = [
        ("content/404.md", "---\nTitle: Gone\n---\n"),
        ("themes/default/index.twig", theme),
    ];
    let made = Export::of(&files, Some("https://new.example/a/"));
    let notes = made.notes("other") + &made.notes("left-out");
    assert!(!notes.contains("404"), "{notes}");
    // From elsewhere the draft is a dead link.
    let link = ("content/index.md", "[x](%base_url%/404)");
    let made = Export::of(&[files[0], files[1], link], None);
    let notes = made.notes("left-out");
    assert!(notes.contains("content/404.md"), "{notes}");
}

#[test]
fn html_of_the_owner_without_its_encoding_is_named() {
    let made = Export::of(
        &[
            ("old.html", "<p>caf\u{e9}</p>"),
            ("sub/plain.html", "<p>cafe</p>"),
            ("said.html", "<meta charset=utf-8><p>caf\u{e9}</p>"),
        ],
        None,
    );
    let notes = made.notes("other");
    assert!(
        notes.contains(
            "don't say that they are in UTF-8, so letters such as é can look wrong: old.html (hint"
        ),
        "{notes}"
    );
}

/// Reading a named pipe waits until something writes into it.
#[cfg(unix)]
#[test]
fn named_pipes_do_not_stop_an_export() {
    for name in [
        "config/a.yml",
        "content/a.md",
        "themes/default/pico-theme.yml",
        "themes/default/other.twig",
        "themes/default/old.html",
        "assets/a.html",
        "a.txt",
        ".htaccess",
        "vendor/pico-plugin.php",
    ] {
        let site = folder(&[]);
        let pipe = site.path().join(name);
        fs::create_dir_all(pipe.parent().unwrap()).unwrap();
        let _ = fs::remove_file(&pipe);
        assert!(
            Command::new("mkfifo")
                .arg(&pipe)
                .status()
                .unwrap()
                .success()
        );
        let (tell, told) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let out = tempfile::tempdir().unwrap();
            tell.send(build(site.path(), out.path(), None).error)
        });
        let error = told.recv_timeout(std::time::Duration::from_secs(20));
        assert!(error.is_ok(), "{name} stops it");
    }
}

#[test]
fn a_list_is_printed_as_the_word_array_with_one_warning() {
    let export = Export::of(
        &[
            (
                "content/index.md",
                "---\ncontact:\n    boat: Tern\n    berths: 4\n---\n",
            ),
            ("content/about.md", "---\ncontact: a@example.com\n---\n"),
            (
                "content/more.md",
                "---\ncontact:\n    boat: Petrel\n    berths: 2\n---\n",
            ),
            ("themes/default/index.twig", "<p>{{ meta.contact }}</p>"),
        ],
        None,
    );
    assert_eq!(export.text("index.html"), "<p>Array</p>");
    assert_eq!(export.text("about/index.html"), "<p>a@example.com</p>");
    let notes = export.notes("other");
    let warnings: Vec<_> = notes
        .lines()
        .filter(|note| note.contains("Array"))
        .collect();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("index.twig: a map (with boat, berths) is printed"));
}

/// With the strict setting each page has the rules in it, before all else. Without it, no
/// page changes.
#[test]
fn strict_rules_stand_in_each_page() {
    let head = "<!doctype html>\n<html lang=\"en\">\n<head>\n";
    let index = format!("{head}<meta charset=\"utf-8\"><title>x</title></head>{{{{ content }}}}");
    let start = |setting: &'static str| {
        let files = [
            ("themes/default/index.twig", &*index),
            ("themes/default/part.twig", "<p>{{ content }}</p>"),
            ("content/part.md", "---\nTemplate: part\n---\nx"),
            ("content/new.md", "x"),
            ("content/search.md", "x"),
            ("assets/own.html", "<!doctype html><title>x</title>"),
            (
                "config/z.yml",
                "alola_plugins: [Redirects, PicoSearch, PicoRobots]\nRedirects: {old: new}",
            ),
            ("config/config.yml", setting),
        ];
        Export::of(&files, Some("https://example.com/notes/"))
    };
    let rules = "<meta http-equiv=\"Content-Security-Policy\" content=\"\
        script-src 'self' https://example.com; style-src 'self' https://example.com; \
        font-src 'self' https://example.com data:; \
        frame-src 'self' https://example.com www.video.example; style-src-attr 'unsafe-inline'; \
        object-src 'none'; base-uri 'self' https://example.com\">";
    let plain = start("alola_security: {frames: www.video.example}");
    let strict = start("alola_security: {frames: www.video.example, strict: true}");
    assert_eq!(plain.files(), strict.files());
    for file in strict.files() {
        let (old, new) = (plain.raw(&file), strict.raw(&file));
        let has_rules =
            file.ends_with(".html") && !["assets/own.html", "part/index.html"].contains(&&*file);
        if !has_rules {
            assert_eq!(old, new, "{file}");
            continue;
        }
        assert!(!old.contains("http-equiv=\"Content"), "{file}");
        assert_eq!(new.matches(rules).count(), 1, "{file}: {new}");
        // All but the redirect say themselves that they are in UTF-8, still early enough.
        assert_eq!(new.replacen(rules, "", 1), old, "{file}");
        let before = new.split_once(rules).unwrap().0;
        assert!(
            !before.contains("<title>") && !before.contains("<script"),
            "{file}"
        );
        let encoding = new.find("charset=\"utf-8\"").unwrap();
        assert!(encoding < 1000, "{file}: {encoding}");
    }
    for file in [
        "index.html",
        "404.html",
        "old/index.html",
        "search/index.html",
    ] {
        assert!(strict.raw(file).contains(rules), "{file}");
    }
}
