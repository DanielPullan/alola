//! `alola build`: a site as plain files.

mod support;

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;

use alola::export::{Report, build};
use serde_json::Value as Json;
use support::{folder, write};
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

    fn text(&self, file: &str) -> String {
        let path = self.out.path().join(file);
        fs::read_to_string(path).unwrap_or_else(|e| panic!("{file}: {e}, of {:?}", self.files()))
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
            // A template that isn't there hides a page.
            ("content/later.md", "---\nTemplate: notyet\n---\nx"),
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

/// The rules of `alola serve`, and what Pico's web server sends besides.
#[test]
fn private_files_stay_at_home() {
    let private = [
        "config/config.yml",
        "config/a.png",
        "themes/other/a.png",
        "themes/default/a.php",
        "themes/default/.a.png",
        "plugins/A/a.png",
        "vendor/a.png",
        "lib/a.png",
        "content/a.txt.md",
        "content/a.png",
        "content/.a.png",
        "assets/a.md",
        "assets/a.yml",
        "assets/.git/a",
        "composer.json",
        "README.md",
        "LICENSE",
        "index.php",
        "old.php",
        ".htaccess",
        ".git/config",
        "site.zip",
        "images/all.tar.gz",
        "images/dump.sql",
        "images/dump.sql.2",
        "images/a.jpg.bak",
        "images/a.php5",
        "images/a.phtml",
        "images/a.twig",
        "images/a.yaml",
        "images/auth.json",
        "images/node_modules/a.png",
        "node_modules/a.png",
        "all.sqlite",
    ];
    let public = [
        "assets/_a.png",
        "assets/a.zip",
        "favicon.ico",
        "images/a.jpg",
        "images/deep/b.jpg",
        "robots.txt",
        "themes/default/_a.png",
        "themes/default/a.png",
    ];
    let text = |name: &str| if name.ends_with(".yml") { "a: 1" } else { "x" };
    let all = private.iter().chain(&public);
    let site: Vec<(&str, &str)> = all.map(|name| (*name, text(name))).collect();
    let export = Export::of(&site, None);
    assert_eq!(export.others(), public);
    let taken = "taken from the site's own folder: favicon.ico, images/, robots.txt: check that \
                 they may be public\n";
    assert_eq!(export.notes("left-out"), taken);
    assert!(export.notes("php").contains("left out: old.php"));
}

/// A theme's style sheet can have such a name.
#[test]
fn names_with_an_underscore_come_along_if_something_links_to_them() {
    let export = Export::of(
        &[
            (
                "themes/default/index.twig",
                r#"<link rel="stylesheet" href="{{ theme_url }}/css/_style.css">
                <img src="{{ base_url }}/_images/a.png">"#,
            ),
            (
                "themes/default/css/_style.css",
                "@import '../../../_more/a.css';",
            ),
            ("_images/a.png", "x"),
            ("_images/unused.png", "x"),
            ("_more/a.css", "a { b: url(b.png?x#y) }"),
            ("_more/b.png", "x"),
            ("_more/unused.css", "a { b: url(c.png) }"),
            ("_more/c.png", "x"),
        ],
        None,
    );
    let wanted = [
        "_images/a.png",
        "_more/a.css",
        "_more/b.png",
        "themes/default/css/_style.css",
    ];
    assert_eq!(export.others(), wanted);
    let page = export.text("index.html");
    assert!(page.contains(r#"href="themes/default/css/_style.css""#));
    let notes = export.notes("left-out");
    assert!(
        notes.contains("links to them: _images/unused.png, _more/c.png, _more/unused.css\n"),
        "{notes}"
    );
}

#[test]
fn files_that_are_left_out_but_linked_are_noted_first() {
    let export = Export::of(
        &[
            ("config/config.yml", "unknown: 1"),
            ("content/about.md", "x"),
            ("content/pictures/a.png", "x"),
            ("site.zip", "x"),
            ("images/a.png", "x"),
            (
                "themes/default/index.twig",
                r#"<a href="/site.zip"><img src="/content/pictures/a.png"><img src="/gone.png">
                <img src="images/a.png">"#,
            ),
            (
                "themes/default/a.css",
                "/* url(never.png) */ a { b: url('lost.png') } c { d: url(data:x) }
                 e { f: url(../../content/pictures/a.png) }",
            ),
        ],
        None,
    );
    let notes: Vec<&str> = export.report.notes.iter().map(|note| &*note.text).collect();
    let picture = "content/pictures/a.png is left out, but it is linked from /, 404, about, \
                   themes/default/a.css. It is in the content folder";
    assert!(notes[0].starts_with(picture), "{notes:#?}");
    assert!(notes[0].contains("move it to assets/"), "{notes:#?}");
    let archive = "site.zip is left out, but it is linked from /, 404, about";
    assert!(notes[1].starts_with(archive), "{notes:#?}");
    let others = export.notes("other");
    for missing in [
        "gone.png isn't there, but it is linked from /, 404, about\n",
        "themes/default/lost.png isn't there, but it is linked from themes/default/a.css\n",
    ] {
        assert!(others.contains(missing), "{others}");
    }
    assert!(!others.contains("never.png") && !others.contains("images/a.png"));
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
fn a_page_wins_over_a_file_with_its_address() {
    let export = Export::of(
        &[
            ("content/images.md", "page"),
            ("content/robots.txt.md", "page"),
            ("index.html", "file"),
            ("images/index.html", "file"),
            ("images/a.jpg", "file"),
            ("robots.txt", "file"),
        ],
        None,
    );
    assert_eq!(export.text("index.html"), "<p>Welcome</p>");
    for page in ["images/index.html", "robots.txt/index.html"] {
        assert_eq!(export.text(page), "<p>page</p>", "{page}");
    }
    assert_eq!(export.text("images/a.jpg"), "file");
    let notes = export.notes("left-out");
    for file in ["index.html", "images/index.html", "robots.txt"] {
        let note = format!("the file {file} is left out, as a page has the same address");
        assert!(notes.contains(&note), "{file}: {notes}");
    }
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
    let site = folder(&[
        ("content/News.md", "x"),
        ("content/news/first.md", "x"),
        ("content/aux.md", "x"),
    ]);
    if cfg!(not(windows)) {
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
            ("plugins/PicoTags.php", "<?php"),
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
    assert!(notes.ends_with("missing: Other, PicoTags\n"), "{notes}");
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
        refused(&out, &format!("is in the {name}"));
        assert!(!root.join(name).join("new").exists());
    }
    refused(&root.join("x/../assets/out"), "cannot use");
    // Beside them is fine, and it isn't taken for a part of the site.
    fs::create_dir(root.join("public")).unwrap();
    let report = build(root, &root.join("public"), None);
    assert_eq!(report.error, None);
    assert_eq!(report.pages.len(), 2);
    assert!(root.join("public/index.html").is_file());
    let report = build(root, &root.join("a/b/c"), None);
    assert_eq!(report.error, None);
    assert!(root.join("a/b/c/index.html").is_file());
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
        ("content/index.md", "---\nTemplate: none\n---\n"),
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
        ("content/a.md", "---\nTemplate: none\n---\n"),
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
    let place = site.path().to_str().unwrap();
    assert!(!report.to_string().contains(place), "{report}");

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
