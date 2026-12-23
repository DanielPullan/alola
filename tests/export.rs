//! `alola build`: a site as plain files.

mod support;

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use alola::export::{Report, build};
use alola::site::Site;
use serde_json::Value as Json;
use support::{folder, get, write};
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
    let text = |name: &str| match name {
        ".htaccess" => "Options -Indexes",
        name if name.ends_with(".yml") => "a: 1",
        _ => "x",
    };
    let all = private.iter().chain(&public);
    let site: Vec<(&str, &str)> = all.map(|name| (*name, text(name))).collect();
    let export = Export::of(&site, None);
    assert_eq!(export.others(), public);
    let notes = export.notes("left-out");
    let taken = "taken from the site's own folder: favicon.ico, images/ (2 files), robots.txt: \
                 check that they may be public\n";
    assert!(notes.contains(taken), "{notes}");
    let left = "nothing links to them: all.sqlite; images/a.jpg.bak, images/a.php5, images/a.phtml, \
                images/a.twig, images/a.yaml and 5 more in images/; node_modules/; old.php; site.zip\n";
    assert!(notes.contains(left), "{notes}");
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
        notes.contains("links to them: _images/unused.png; _more/c.png, _more/unused.css\n"),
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
            ("dump.sql", "x"),
            ("images/a.png", "x"),
            (
                "themes/default/index.twig",
                r#"<a href="/dump.sql"><img src="/content/pictures/a.png"><img src="/gone.png">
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
    let dump = "nothing links to them: dump.sql (linked from /, 404, about) (hint: ";
    assert!(notes[1].contains(dump), "{notes:#?}");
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
    for file in ["index.html", "robots.txt"] {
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
        refused(&out, "is in the site's own folder");
        assert!(!root.join(name).join("new").exists());
    }
    refused(&root.join("x/../assets/out"), "cannot use");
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

/// Files that people keep beside their site, and that must never get out.
#[test]
fn what_may_be_private_in_the_own_folder_is_never_taken() {
    let private = [
        "id_rsa",
        "server.key",
        "Server.KEY",
        "cert.pem.txt",
        "credentials.json",
        "passwords.txt",
        "error_log.txt",
        "dump.sql_old",
        "dump.SQL-2024.txt",
        "site.db3",
        "settings.json",
        "deploy.sh",
        "a.html.swp",
        "a.html_old",
        "wp-config.txt",
        "tools/run.py",
        // Pictures too, for the folder is what counts.
        "backup/a.png",
        "Backups/a.png",
        "config.bak/a.png",
        "Config2/a.png",
        "content-old/a.png",
        "old_content/a.png",
        "content copy/a.png",
        "private/a.png",
        "logs/a.png",
        "tmp/a.png",
        "images/Backup/a.png",
        "images/drafts/a.png",
        "js/private/lib/a.js",
        "css/internal/a.css",
        "Confidential/a.png",
        "themes_old/a.png",
        "closed/deep/a.png",
    ];
    let links: String = private
        .iter()
        .map(|name| format!("<a href=\"/{}\">", name.replace(' ', "%20")))
        .collect();
    let mut site: Vec<(&str, &str)> = private.iter().map(|name| (*name, "SECRET")).collect();
    site.extend([
        ("closed/.htaccess", "Require valid-user"),
        ("themes/default/index.twig", &*links),
        ("images/a.png", "x"),
    ]);
    let export = Export::of(&site, None);
    assert_eq!(export.others(), ["images/a.png"]);
    let notes = export.notes("left-out");
    for name in private {
        // One system may take two of these for the same file.
        assert!(
            notes.to_lowercase().contains(&name.to_lowercase()),
            "{name}: {notes}"
        );
    }
}

#[test]
fn only_known_kinds_come_along_by_themselves() {
    let taken = [
        ".well-known/security.txt",
        "BingSiteAuth.xml",
        "CNAME",
        "ads.txt",
        "favicon.ico",
        "feed.rss",
        "films/a.mp4",
        "films/a.vtt",
        "google0a1b2c.html",
        "humans.txt",
        "images/a.avif",
        "images/key-stage.svg",
        "manifest.json",
        "robots.txt",
        "site.webmanifest",
        "sitemap.xml",
        "style/a.css",
        "style/a.js",
        "style/a.woff2",
    ];
    let left = [
        ".well-known/other.txt",
        "docs/a.PDF",
        "docs/a.docx",
        "docs/robots.txt",
        "googled.html.txt",
        "old.html",
        "users.csv",
        "data.json",
        "all.zip",
    ];
    let site: Vec<(&str, &str)> = taken.iter().chain(&left).map(|name| (*name, "x")).collect();
    let export = Export::of(&site, None);
    let mut made = export.files();
    made.retain(|name| !["index.html", "404.html"].contains(&&**name));
    assert_eq!(made, taken);
    let notes = export.notes("left-out");
    for part in ["images/ (2 files)", "films/ (2 files)", "style/ (3 files)"] {
        assert!(notes.contains(part), "{part}: {notes}");
    }
    let line = notes
        .lines()
        .find(|line| line.starts_with("left out"))
        .unwrap();
    for part in [
        ".well-known/",
        "docs/a.PDF, docs/a.docx, docs/robots.txt",
        "old.html",
        "users.csv",
        "data.json",
        "all.zip",
    ] {
        assert!(line.contains(part), "{part}: {notes}");
    }
}

#[test]
fn other_kinds_come_along_if_something_links_to_the_file() {
    let export = Export::of(
        &[
            (
                "themes/default/index.twig",
                r#"<a href="/docs/key-stage-2.docx"><a href="old.html"><a href="/data.csv">"#,
            ),
            ("docs/key-stage-2.docx", "x"),
            ("docs/salaries.docx", "SECRET"),
            ("old.html", "x"),
            ("data.csv", "x"),
            ("users.csv", "SECRET"),
        ],
        None,
    );
    assert_eq!(export.others(), ["data.csv", "docs/key-stage-2.docx"]);
    assert_eq!(export.text("old.html"), "x");
}

#[test]
fn folders_that_their_htaccess_closes_stay_closed() {
    let closed = [
        "Deny from all",
        "deny from all",
        "Order allow,deny",
        "Require all denied",
        "Require valid-user",
        "Require ip 10.0.0.1",
        "AuthType Basic",
        "<IfModule mod_authz_core.c>\n  Require \\\n all denied\n</IfModule>",
        "<Files \"*.png\">\nRequire all denied\n</Files>",
        // What one file is allowed doesn't count for the others.
        "Order allow,deny\n<Files \"logo.png\">\nAllow from all\n</Files>",
        "Order allow,deny\n<IfModule a.c>\n<Files b>\nAllow from all\n</Files>\n</IfModule>",
        "RewriteEngine On\nRewriteRule .* - [F]",
        "SomethingNew yes",
        "SetEnvIf Referer x ok\nOrder deny,allow\nDeny from all\nAllow from env=ok",
        "SetEnvIf Referer x ok\nOrder allow,deny\nAllow from env=ok",
        "SetEnvIfNoCase User-Agent x bad\nAllow from all\nDeny from env=bad",
        "SetEnvIf Referer x ok\nRequire env ok",
        "<If \"true\">\n</If>",
    ];
    let open = [
        "",
        "# Deny from all",
        "Options -Indexes",
        "Require all granted",
        "Order allow,deny\nAllow from all",
        "<IfModule mod_expires.c>\nExpiresActive On\nExpiresDefault \"access plus 1 week\"\n</IfModule>",
        "php_flag engine off",
        "SetEnvIf Origin x cors\nRequestHeader unset Proxy\nSetOutputFilter DEFLATE\nCharsetDefault utf-8",
        "<Files logo.png>\nOrder allow,deny\n</Files>\nAllow from all",
        "<IfModule !mod_authz_core.c>\nOrder allow,deny\nAllow from all\n</IfModule>",
        // The usual lines against scripts in a folder for pictures.
        "<FilesMatch \"\\.(?i:php|php\\d|phtml)$\">\nRequire all denied\n</FilesMatch>",
        "<Files *.php>\nDeny from all\n</Files>\nRemoveHandler .php\nSetHandler none",
    ];
    for (rules, is_open) in closed
        .iter()
        .map(|rules| (rules, false))
        .chain(open.iter().map(|rules| (rules, true)))
    {
        let export = Export::of(
            &[("images/.htaccess", rules), ("images/sub/a.png", "x")],
            None,
        );
        let made = export.others();
        assert_eq!(made.len(), usize::from(is_open), "{rules}: {made:?}");
    }
}

const PICO_RULES: &str = "<IfModule mod_rewrite.c>
    RewriteEngine On
    #RewriteBase /

    # May be required to access sub directories
    RewriteRule ^(config|content|content-sample|lib|vendor)(/|$) index.php [L]
    RewriteRule ^(CHANGELOG\\.md|composer\\.(json|lock|phar))(/|$) index.php [L]
    RewriteRule (^\\.|/\\.)(?!well-known(/|$)) index.php [L]

    RewriteCond %{REQUEST_FILENAME} !-f
    RewriteCond %{REQUEST_FILENAME} !-d
    RewriteRule ^ index.php [L]

    <IfModule mod_env.c>
        SetEnv PICO_URL_REWRITING 1
    </IfModule>
</IfModule>

Options -Indexes -MultiViews
";

/// A site with files in its own folder, that nothing links to but for one.
fn with_top_rules(rules: &str) -> Export {
    Export::of(
        &[
            (".htaccess", rules),
            ("content/index.md", "![](%base_url%/members/linked.jpg)"),
            ("content/images/a.md", "A page"),
            ("themes/default/style.css", "a {}"),
            ("assets/a.png", "x"),
            ("assets/images/a.png", "x"),
            ("images/a.jpg", "x"),
            ("images/deep/b.jpg", "x"),
            ("members/linked.jpg", "x"),
            ("members/photo.jpg", "x"),
            ("members/deep/photo.jpg", "x"),
            ("favicon.ico", "x"),
        ],
        None,
    )
}

const ALL_OWN: [&str; 6] = [
    "favicon.ico",
    "images/a.jpg",
    "images/deep/b.jpg",
    "members/deep/photo.jpg",
    "members/linked.jpg",
    "members/photo.jpg",
];

/// What the export has from the site's own folder.
fn own_files(export: &Export) -> Vec<String> {
    let mut files = export.others();
    files.retain(|name| !name.starts_with("assets/") && !name.starts_with("themes/"));
    files
}

#[test]
fn own_rules_at_the_top_are_noted() {
    let export = with_top_rules(PICO_RULES);
    assert!(!export.notes("left-out").contains(".htaccess"));
    let own = format!("{PICO_RULES}RewriteRule ^members/ - [F]\n");
    let notes = with_top_rules(&own).notes("left-out");
    assert!(notes.contains("RewriteRule ^members/ - [F]"), "{notes}");
}

#[test]
fn what_a_rule_at_the_top_closes_stays_at_home() {
    let longer = PICO_RULES.replace("|vendor)", "|vendor|members)");
    let with = |rule: &str| format!("{PICO_RULES}\n{rule}\n");
    for rules in [
        longer,
        with("RewriteRule ^members/ - [F]"),
        with("RewriteRule ^members/ - [G,NC]"),
        with("RewriteRule \"^members/\" \"-\" [R=404,L]"),
        with("RewriteRule ^members/(.*)$ - [R=403]"),
        with("RewriteRule ^members(/.*)?$ /index.php?members$1 [L,QSA]"),
        with("RewriteRule ^/?members\\b - [forbidden]"),
        // A door with a script, or a page to sign in.
        with("RewriteRule ^members/(.*)$ gate.php?file=$1 [L]"),
        with("RewriteRule ^members/ https://site.example/login [R,L]"),
        with("RewriteCond %{REQUEST_URI} ^/members/\nRewriteRule .* - [F]"),
        with("RewriteCond %{REQUEST_FILENAME} -f\nRewriteRule ^members/ - [F]"),
        with("RewriteCond %{HTTP_COOKIE} !signed_in\nRewriteRule ^members/ - [F]"),
        with("RewriteRule !^(images|assets|themes|favicon) - [F]"),
        with("RedirectMatch 403 ^/members/"),
        with("RedirectMatch 404 /members(/|$)"),
        with("RedirectMatch gone \"^/members/.*$\""),
        with("Redirect 403 /members"),
        with("Redirect 404 /members/"),
        with("Redirect gone /members"),
        with("Redirect /members https://site.example/login"),
    ] {
        let export = with_top_rules(&rules);
        assert_eq!(
            own_files(&export),
            ["favicon.ico", "images/a.jpg", "images/deep/b.jpg"],
            "{rules}"
        );
        let notes = export.notes("left-out");
        let first = rules.lines().find(|line| line.contains("vendor|members"));
        let line = first.or(rules.lines().last()).unwrap();
        let named = format!(
            "members/, closed by the site's .htaccess with {}",
            line.trim()
        );
        assert!(notes.contains(&named), "{rules}\n{notes}");
    }
}

#[test]
fn a_rule_at_the_top_counts_in_assets_and_below() {
    let rules = format!(
        "{PICO_RULES}\nRewriteRule ^(assets/)?images/deep - [F]\nRedirect 404 /assets/images\n"
    );
    let export = with_top_rules(&rules);
    let others = export.others();
    for name in ["assets/images/a.png", "images/deep/b.jpg"] {
        assert!(!others.iter().any(|other| other == name), "{others:?}");
    }
    for name in ["assets/a.png", "images/a.jpg"] {
        assert!(others.iter().any(|other| other == name), "{others:?}");
    }
}

#[test]
fn a_rule_that_is_not_clear_leaves_only_linked_files() {
    for rule in [
        // They can't be read.
        "RewriteRule ^(?=mem)(?<name>bers)/ - [F]",
        "RewriteRule ^(a)\\1 - [F]",
        "RewriteRule ^members/ - [F,Odd]",
        "RewriteRule ^members/ - [S=1]",
        "RewriteRule ^members/",
        "RedirectMatch 403 ^/(a)\\1",
        "RedirectMatch ^/a",
        "SomethingNew members",
        "<FilesMatch \"^(a)\\1\">\nRequire all denied\n</FilesMatch>",
        "<If \"true\">\nRewriteRule ^members/ - [F]\n</If>",
        // They hang on something that nobody can know here.
        "RewriteCond %{HTTP_USER_AGENT} Chrome\nRewriteRule .* - [F]",
        "RewriteCond %{HTTPS} on\nRewriteRule ^members/ - [F]",
        "RewriteCond %{HTTPS} on [OR]\nRewriteCond %{QUERY_STRING} a\nRewriteRule ^members/ - [F]",
        "RewriteCond expr \"true\"\nRewriteRule ^members/ - [F]",
        // For a site in a folder of its server.
        "RewriteCond %{REQUEST_URI} ^/site/members/\nRewriteRule ^ - [F]",
        "RedirectMatch 403 ^/site/members/",
        "Redirect 403 /site/members",
    ] {
        let export = with_top_rules(&format!("{PICO_RULES}\n{rule}\n"));
        let own = own_files(&export);
        assert!(
            own == ["members/linked.jpg"]
                || rule.contains("site") && !own.contains(&"members/photo.jpg".into()),
            "{rule}: {own:?}"
        );
        // Those have their place, and pages may need them.
        assert!(export.others().contains(&"assets/a.png".into()), "{rule}");
        let first = &export.report.notes[0].text;
        assert!(first.contains("can't tell"), "{rule}: {first}");
        let line = rule
            .lines()
            .find(|line| !line.contains("RewriteCond") && !line.starts_with('<'));
        assert!(
            first.contains(line.unwrap()) || rule.contains("FilesMatch"),
            "{first}"
        );
    }
}

#[test]
fn the_usual_rules_at_the_top_leave_the_files() {
    let old = [
        // 0.8 and 0.9.
        "RewriteEngine on\nRewriteBase /\n\nRewriteCond %{REQUEST_FILENAME} !-f\n\
         RewriteCond %{REQUEST_FILENAME} !-d\nRewriteRule . index.php [L]\n\n\
         # Prevent file browsing\nOptions -Indexes -MultiViews",
        // 1.0.
        "<IfModule mod_rewrite.c>\nRewriteEngine On\n#RewriteBase /\n\
         RewriteCond %{REQUEST_FILENAME} !-f\nRewriteCond %{REQUEST_FILENAME} !-d\n\
         RewriteRule ^(.*)$ index.php?$1 [L,QSA]\n<IfModule mod_env.c>\n\
         SetEnv PICO_URL_REWRITING 1\n</IfModule>\n</IfModule>\n\
         RewriteRule ^(config|content|content-sample|lib|vendor)/.* - [R=404,L]\n\
         RewriteRule ^(CHANGELOG\\.md|composer\\.(json|lock|phar)) - [R=404,L]\n\
         RewriteRule (^\\.|/\\.) - [R=404,L]",
        PICO_RULES,
    ];
    let own = [
        "",
        "RewriteCond %{HTTPS} off\nRewriteRule ^(.*)$ https://%{HTTP_HOST}%{REQUEST_URI} [L,R=301]",
        "RewriteCond %{HTTPS} !=on\nRewriteRule ^ https://%{HTTP_HOST}%{REQUEST_URI} [L,R=301]",
        "RewriteCond %{SERVER_PORT} 80\nRewriteRule ^(.*)$ https://site.example/$1 [R,L]",
        "RewriteCond %{HTTP:X-Forwarded-Proto} !https\nRewriteRule (.*) https://%{SERVER_NAME}/$1 [R=301,L]",
        "RewriteCond %{HTTP_HOST} ^www\\.(.+)$ [NC]\nRewriteRule ^ https://%1%{REQUEST_URI} [R=301,L]",
        "RewriteCond %{HTTP_HOST} !^www\\. [NC]\nRewriteCond %{HTTP_HOST} !^$\n\
         RewriteRule ^/?(.*) http://www.%{HTTP_HOST}/$1 [L,R,NE]",
        // Nice addresses.
        "RewriteCond %{REQUEST_FILENAME} -f [OR]\nRewriteCond %{REQUEST_FILENAME} -d\n\
         RewriteRule ^ - [L]\nRewriteRule ^(.*)$ index.php?$1 [L,QSA]",
        "RewriteCond %{REQUEST_FILENAME} !-f\nRewriteRule ^([^.]+)/?$ $1.php [L]",
        "RewriteCond %{REQUEST_FILENAME}\\.html -f\nRewriteRule ^(.*)$ $1.html [NC,L]",
        "RewriteCond %{REQUEST_FILENAME} !-d\nRewriteRule ^(.*)/$ /$1 [L,R=301]",
        "RewriteCond %{REQUEST_FILENAME} !-f\nRewriteCond %{REQUEST_URI} !(.*)/$\n\
         RewriteRule ^(.*)$ /$1/ [L,R=301]",
        "RewriteRule ^index\\.php$ - [L]\nRewriteRule ^index\\.(php|html)$ / [R=301,L]",
        "RewriteRule .* - [E=HTTP_AUTHORIZATION:%{HTTP:Authorization}]",
        "RewriteRule ^old-page/?$ /new-page [R=301,L]\nRedirect 301 /old /new\n\
         RedirectMatch 301 ^/blog/(.*)$ /news/$1\nRedirect permanent /feed.xml https://a.example/feed",
        "RewriteCond %{REQUEST_METHOD} ^(TRACE|TRACK)\nRewriteRule .* - [F]",
        "RewriteCond %{QUERY_STRING} (<|%3C)([^s]*s)+cript.*(>|%3E) [NC,OR]\n\
         RewriteCond %{QUERY_STRING} GLOBALS(=|\\[|\\%[0-9A-Z]{0,2})\nRewriteRule .* index.php [F]",
        "RewriteCond %{HTTP_REFERER} !^$\nRewriteCond %{HTTP_REFERER} !^https://site\\.example/ [NC]\n\
         RewriteRule \\.(jpe?g|png)$ - [F,NC]",
        "Redirect / https://site.example/",
        "SSLRequireSSL\nErrorDocument 404 /404\nHeader set X-Frame-Options DENY",
        // The version of PHP, as hosts and their panels write it.
        "<FilesMatch \\.php$>\nSetHandler \"proxy:unix:/run/php/php8.2-fpm.sock|fcgi://localhost\"\n\
         </FilesMatch>",
        "<Files *.php>\nSetHandler php82-fcgi\n</Files>",
        "<FilesMatch \\.php$>\nSetHandler \"proxy:fcgi://127.0.0.1:9000\"\n</FilesMatch>",
        "<IfModule mod_proxy_fcgi.c>\n<FilesMatch \"\\.(?:php|phtml)$\">\n\
         SetHandler proxy:unix:/run/php-fpm/www.sock|fcgi://php-fpm\n</FilesMatch>\n</IfModule>",
        "<FilesMatch \"\\.(php4|php5|php3|php2|php|phtml)$\">\n\
         SetHandler application/x-httpd-alt-php81___lsphp\n</FilesMatch>",
        "<IfModule mime_module>\n\
         AddHandler application/x-httpd-ea-php81 .php .php8 .phtml\n</IfModule>",
        "<FilesMatch \"\\.php$\">\nAddHandler application/x-httpd-ea-php81 .php .php8 .phtml\n\
         </FilesMatch>",
    ];
    for old in old {
        for own in own {
            for rules in [format!("{own}\n{old}"), format!("{old}\n{own}")] {
                // The last line of these is only for what comes after it.
                if own.contains("[OR]\nRewriteCond %{REQUEST_FILENAME} -d")
                    && !rules.starts_with(own)
                {
                    continue;
                }
                let export = with_top_rules(&rules);
                assert_eq!(own_files(&export), ALL_OWN, "{rules}");
                let notes = export.notes("left-out");
                assert!(!notes.contains("can't tell"), "{rules}\n{notes}");
            }
        }
    }
}

#[cfg(unix)]
#[test]
fn top_rules_that_cannot_be_read_leave_only_linked_files() {
    use std::os::unix::fs::PermissionsExt;

    let site = folder(&[
        (".htaccess", "RewriteRule ^members/ - [F]"),
        ("members/photo.jpg", "x"),
    ]);
    let closed = fs::Permissions::from_mode(0o0);
    fs::set_permissions(site.path().join(".htaccess"), closed).unwrap();
    let export = Export::from(site, None);
    assert_eq!(own_files(&export), Vec::<String>::new());
    assert!(export.report.notes[0].text.contains("can't be read"));
}

/// The note about them is the one that the owner has to act on.
#[test]
fn every_entry_of_the_own_folder_is_named() {
    let names: Vec<String> = (10..40)
        .flat_map(|n| [format!("p{n}/a.png"), format!("z{n}.csv")])
        .collect();
    let site: Vec<(&str, &str)> = names.iter().map(|name| (&**name, "x")).collect();
    let notes = Export::of(&site, None).notes("left-out");
    for n in 10..40 {
        assert!(notes.contains(&format!("p{n}/ (1 file)")), "{notes}");
        assert!(notes.contains(&format!("z{n}.csv")), "{notes}");
    }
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
fn templates_of_old_themes_only_come_along_if_they_are_linked() {
    let export = Export::of(
        &[
            (
                "themes/default/index.twig",
                r#"{% include "header.html" %}<a href="{{ theme_url }}/help.html">"#,
            ),
            ("themes/default/header.html", "x"),
            ("themes/default/help.html", "x"),
        ],
        None,
    );
    let files = export.files();
    assert_eq!(
        files,
        ["404.html", "index.html", "themes/default/help.html"]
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

#[test]
fn what_is_left_out_is_named() {
    let export = Export::of(
        &[
            ("private/.htaccess", "Require all denied"),
            ("private/a.png", "x"),
            ("private/b.png", "x"),
            ("backup/a.png", "x"),
            ("images/closed/.htaccess", "Deny from all"),
            ("images/closed/a.png", "x"),
            ("images/a.psd", "x"),
            ("images/b.psd", "x"),
            ("many/1.csv", "x"),
            ("many/2.csv", "x"),
            ("many/3.csv", "x"),
            ("many/4.csv", "x"),
            ("many/5.csv", "x"),
            ("many/6.csv", "x"),
            ("many/7.sql", "x"),
            // What systems leave behind is nobody's.
            ("Thumbs.db", "x"),
            ("images/.DS_Store", "x"),
            ("images/._a.png", "x"),
            ("images/desktop.ini", "x"),
            ("images/thumbs.db", "x"),
            ("__MACOSX/a.png", "x"),
            ("themes/default/index.twig", "<a href='/many/7.sql'>"),
        ],
        None,
    );
    let wanted = "nothing links to them: many/7.sql (linked from /, 404); backup/; images/a.psd, \
                  images/b.psd, images/closed/, closed by its .htaccess; many/1.csv, many/2.csv, \
                  many/3.csv, many/4.csv, many/5.csv and 1 more in many/; private/, closed by its \
                  .htaccess (hint: ";
    let notes = export.notes("left-out");
    assert!(notes.contains(wanted), "{notes}");
}

/// Pico on Apache doesn't send them either.
#[test]
fn an_htaccess_counts_in_assets_and_themes_too() {
    let export = Export::of(
        &[
            ("assets/a.png", "x"),
            ("assets/closed/.htaccess", "Deny from all"),
            ("assets/closed/members.csv", "SECRET"),
            ("assets/closed/deep/a.png", "SECRET"),
            (
                "assets/uploads/.htaccess",
                "<FilesMatch \"\\.php$\">\nDeny from all\n</FilesMatch>",
            ),
            ("assets/uploads/a.png", "x"),
            ("themes/default/a.css", "a {}"),
            ("themes/default/docs/.htaccess", "Require valid-user"),
            ("themes/default/docs/a.png", "SECRET"),
            (
                "themes/default/index.twig",
                "<a href='/assets/closed/members.csv'>",
            ),
        ],
        None,
    );
    let wanted = [
        "assets/a.png",
        "assets/uploads/a.png",
        "themes/default/a.css",
    ];
    assert_eq!(export.others(), wanted);
    let notes = export.notes("left-out");
    for part in [
        "assets/closed/members.csv (linked from /, 404); ",
        "assets/closed/, closed by its .htaccess",
        "themes/default/docs/, closed by its .htaccess",
    ] {
        assert!(notes.contains(part), "{part}: {notes}");
    }
}

#[test]
fn private_kinds_in_assets_and_themes_need_a_link() {
    let export = Export::of(
        &[
            ("assets/dump.sql", "SECRET"),
            ("assets/server.key", "SECRET"),
            ("assets/linked.key", "x"),
            ("assets/prices.csv", "x"),
            ("assets/a.docx", "x"),
            ("themes/default/settings.json", "SECRET"),
            ("themes/default/deploy.sh", "SECRET"),
            ("themes/default/a.svg", "x"),
            ("themes/default/header.html", "x"),
            ("themes/default/index.twig", "<a href='/assets/linked.key'>"),
        ],
        None,
    );
    let wanted = [
        "assets/a.docx",
        "assets/linked.key",
        "assets/prices.csv",
        "themes/default/a.svg",
    ];
    assert_eq!(export.others(), wanted);
    let left = "assets/dump.sql, assets/server.key; themes/default/deploy.sh, \
                themes/default/settings.json";
    let notes = export.notes("left-out");
    assert!(notes.contains(left), "{notes}");
}

#[test]
fn a_file_that_the_top_htaccess_closes_stays_at_home() {
    let rules = "<Files \"Members.csv\">\nRequire all denied\n</Files>\n<Files open.csv>\nRequire all granted\n</Files>\n";
    let export = Export::of(
        &[
            (".htaccess", rules),
            ("members.csv", "SECRET"),
            ("open.csv", "x"),
            ("assets/members.csv", "SECRET"),
            (
                "themes/default/index.twig",
                "<a href='/members.csv'><a href='/open.csv'>",
            ),
        ],
        None,
    );
    assert_eq!(export.others(), ["open.csv"]);
    let notes = export.notes("left-out");
    assert!(
        notes.contains("members.csv (linked from /, 404)"),
        "{notes}"
    );
    assert!(
        notes.contains("assets/members.csv, closed by the site's .htaccess"),
        "{notes}"
    );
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
fn technical_folders_below_the_top_come_along_if_they_are_linked() {
    let export = Export::of(
        &[
            (
                "themes/default/index.twig",
                "<script src='/js/vendor/a.js'></script><link rel=stylesheet href='/css/themes/a.css'>
                 <img src='/images/content/a.png'><script src='/js/lib/deep/a.js'></script>",
            ),
            ("js/vendor/a.js", "x"),
            ("js/vendor/b.js", "x"),
            ("js/lib/deep/a.js", "x"),
            ("js/plugins/a.js", "x"),
            ("js/plugins/deep/b.js", "x"),
            ("css/themes/a.css", "@import '../cache/a.css'; a { b: url(tmp/a.png) }"),
            ("css/themes/tmp/a.png", "x"),
            ("css/cache/a.css", "a {}"),
            ("images/content/a.png", "x"),
            ("images/node_modules/a.png", "x"),
            ("vendor/a.png", "x"),
        ],
        None,
    );
    let wanted = [
        "css/cache/a.css",
        "css/themes/a.css",
        "css/themes/tmp/a.png",
        "images/content/a.png",
        "js/lib/deep/a.js",
        "js/vendor/a.js",
    ];
    assert_eq!(export.others(), wanted);
    let notes = export.notes("left-out");
    assert!(
        notes.contains("them: images/node_modules/; js/plugins/, js/vendor/b.js\n"),
        "{notes}"
    );
}

#[test]
fn what_deserves_a_look_is_named() {
    let export = Export::of(
        &[
            (
                "themes/default/index.twig",
                "<a href='/docs/password-policy.docx'><a href='/docs/config-guide.html'>
                 <a href='/docs/settings.docx'><a href='/docs/a.pdf'><a href='/docs/a.docx'>
                 <a href='/images/password-reset.png'><a href='/docs/passwords.csv'>
                 <a href='/docs/settings.json'><script src='/js/app.js'></script>",
            ),
            ("docs/password-policy.docx", "x"),
            ("docs/config-guide.html", "x"),
            ("docs/settings.docx", "x"),
            ("docs/a.pdf", "x"),
            ("docs/a.docx", "x"),
            ("docs/passwords.csv", "SECRET"),
            ("docs/settings.json", "SECRET"),
            ("docs/unlinked.pdf", "SECRET"),
            ("docs/passwords.pdf", "SECRET"),
            ("images/password-reset.png", "x"),
            ("images/credentials.png", "SECRET"),
            ("images/b.png", "x"),
            ("js/app.js", "x"),
            ("js/app.js.map", "x"),
            ("js/1.js", "x"),
            ("js/2.js", "x"),
            ("js/3.js", "x"),
            ("js/4.js", "x"),
            ("js/5.mjs", "x"),
            ("server.js", "SECRET"),
            ("gulpfile.js", "SECRET"),
            ("webpack.config.js", "SECRET"),
            ("js/config.js", "SECRET"),
            ("sw.js", "x"),
        ],
        None,
    );
    let secret = |name: &String| export.files().contains(name) && export.text(name) == "SECRET";
    let got: Vec<String> = export.files().into_iter().filter(secret).collect();
    assert_eq!(got, Vec::<String>::new());
    assert!(
        export
            .files()
            .contains(&"docs/config-guide.html".to_owned())
    );
    let notes = export.notes("left-out");
    let taken = "taken from the site's own folder: docs/ (5 files), images/ (2 files), js/ (7 files), \
                 sw.js: check that they may be public. Look at these first, for their names or as \
                 nothing links to them: docs/config-guide.html, docs/password-policy.docx, \
                 docs/settings.docx; images/password-reset.png; js/1.js, js/2.js, js/3.js, js/4.js, \
                 js/5.mjs and 1 more in js/; sw.js\n";
    assert!(notes.contains(taken), "{notes}");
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

/// Each rule, and which files it keeps at home.
#[test]
fn rules_for_some_files_close_only_those() {
    let all = [
        "a.css",
        "a.csv",
        "a.js",
        "b.JS",
        "deep/a.csv",
        "logo.png",
        "logo2.png",
    ];
    let csv = &["a.csv", "deep/a.csv"][..];
    let everything = &all[..];
    for (rule, closed) in [
        ("<Files *.twig>", &[][..]),
        ("<FilesMatch \"^\\.\">", &[]),
        ("<Files \"*.psd\">", &[]),
        ("<FilesMatch \"\\.(htaccess|ini|log|sh|bak)$\">", &[]),
        ("<FilesMatch \"^.*\\.(ini|csv)$\">", csv),
        ("<FilesMatch \"(?i)\\.CSV$\">", csv),
        ("<Files ~ \"\\.c(sv|ab)$\">", csv),
        ("<FilesMatch \"^\\.|\\.csv$\">", csv),
        ("<Files ?.csv>", csv),
        ("<FilesMatch \"\\.js$\">", &["a.js", "b.JS"]),
        ("<Files logo.png>", &["logo.png"]),
        (
            "<FilesMatch \"^logo[0-9]*\\.png$\">",
            &["logo.png", "logo2.png"],
        ),
        ("<FilesMatch \"^logo\\d+\\.\">", &["logo2.png"]),
        ("<Files logo*>", &["logo.png", "logo2.png"]),
        ("<FilesMatch \"^(a+)+$\">", &[]),
        (
            "<FilesMatch \"(^#.*#|\\.(bak|conf|dist|fla|in[ci]|log|orig|psd|sh|sql|sw[op])|~)$\">",
            &[],
        ),
        ("<FilesMatch \"^l.*o\\.png$\">", &["logo.png"]),
        ("<FilesMatch \"^l.+2\\.png$\">", &["logo2.png"]),
        ("<FilesMatch \"\\.png.*$\">", &["logo.png", "logo2.png"]),
        ("<FilesMatch \"(.*png)$\">", &["logo.png", "logo2.png"]),
        ("<FilesMatch \"\\.p..$\">", &["logo.png", "logo2.png"]),
        (
            "<FilesMatch \"\\.(?!png)\">",
            &["a.css", "a.csv", "a.js", "b.JS", "deep/a.csv"],
        ),
        // Not understood, or all.
        ("<FilesMatch \"(a)\\1\">", everything),
        ("<FilesMatch \"\\.php|.*\">", everything),
        ("<FilesMatch \".*\">", everything),
        ("<FilesMatch \"\\D\">", everything),
        ("<FilesMatch \"[^a]\">", everything),
        ("<FilesMatch \"\\.(csv\">", everything),
        ("<Files *>", everything),
        ("<Files [a-z].csv>", everything),
    ] {
        let end = if rule.starts_with("<FilesM") {
            "</FilesMatch>"
        } else {
            "</Files>"
        };
        let rules = format!("Options -Indexes\n{rule}\n  Deny from all\n{end}\n");
        let names = all.map(|name| format!("assets/files/{name}"));
        let mut site: Vec<(&str, &str)> = names.iter().map(|name| (&**name, "x")).collect();
        site.push(("assets/files/.htaccess", &rules));
        let made = Export::of(&site, None).others();
        let wanted: Vec<&String> = names
            .iter()
            .filter(|name| !closed.contains(&&name["assets/files/".len()..]))
            .collect();
        assert_eq!(made.iter().collect::<Vec<_>>(), wanted, "{rule}");
    }
}

#[test]
fn patterns_in_the_top_htaccess_count_everywhere() {
    let rules = "<FilesMatch \"\\.csv$\">\nRequire all denied\n</FilesMatch>\n";
    let export = Export::of(
        &[
            (".htaccess", rules),
            ("members.csv", "SECRET"),
            ("docs/members.CSV", "SECRET"),
            ("docs/.htaccess", "<Files *.png>\nDeny from all\n</Files>"),
            ("docs/deep/a.png", "SECRET"),
            ("docs/a.jpg", "x"),
            ("assets/members.csv", "SECRET"),
            (
                "themes/default/index.twig",
                "<a href='/members.csv'><a href='/docs/members.CSV'>",
            ),
        ],
        None,
    );
    assert_eq!(export.others(), ["docs/a.jpg"]);
    let notes = export.notes("left-out");
    for part in [
        "assets/members.csv, closed by the site's .htaccess",
        "docs/deep/a.png, closed by an .htaccess",
    ] {
        assert!(notes.contains(part), "{part}: {notes}");
    }
}

#[test]
fn a_theme_that_is_left_out_as_a_whole_is_an_error() {
    for (rules, is_error) in [
        ("Deny from all", true),
        (
            "<FilesMatch \"\\.(css|js)$\">\nDeny from all\n</FilesMatch>",
            true,
        ),
        ("<Files *.twig>\nDeny from all\n</Files>", false),
    ] {
        let site = folder(&[
            ("themes/default/.htaccess", rules),
            ("themes/default/css/a.css", "a {}"),
            ("themes/default/header.html", "x"),
            ("assets/a.png", "x"),
        ]);
        let out = tempfile::tempdir().unwrap();
        let error = build(site.path(), out.path(), None).error;
        assert_eq!(error.is_some(), is_error, "{rules}: {error:?}");
        if let Some(error) = error {
            assert!(error.contains("none of the theme's files"), "{error}");
            assert!(error.contains(".htaccess"), "{error}");
        }
    }
    // Without files for visitors, nothing is lost.
    let site = folder(&[("themes/default/.htaccess", "Deny from all")]);
    let out = tempfile::tempdir().unwrap();
    assert_eq!(build(site.path(), out.path(), None).error, None);
}

/// A usual rule for sending files in a shorter form.
#[test]
fn rules_that_close_nothing_leave_nothing_out() {
    let shorter = "<FilesMatch \"\\.(js|css|html)$\">\nSetOutputFilter DEFLATE\n</FilesMatch>\n";
    // At the top, what isn't clear is only about the site's own folder.
    let unclear = "<FilesMatch \"\\.(js|css|html)$\">\nSomethingNew yes\n</FilesMatch>\n";
    for (place, rules) in [
        (".htaccess", shorter),
        ("themes/default/.htaccess", shorter),
        (".htaccess", unclear),
    ] {
        let export = Export::of(
            &[
                (place, rules),
                ("themes/default/a.css", "a {}"),
                ("assets/a.js", "x"),
                ("js/a.js", "x"),
            ],
            None,
        );
        let mut wanted = vec!["assets/a.js", "js/a.js", "themes/default/a.css"];
        if rules == unclear {
            wanted.remove(1);
        }
        assert_eq!(export.others(), wanted, "{place}: {rules}");
    }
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
        assert!(took.as_secs() < 10, "{before}: {took:?}");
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
fn an_htaccess_that_is_not_clear_is_not_said_to_close() {
    let odd = "SomethingNew yes";
    let export = Export::of(
        &[
            ("assets/odd/.htaccess", odd),
            ("assets/odd/a.png", "x"),
            (
                "assets/part/.htaccess",
                "<Files a.png>\nSomethingNew yes\n</Files>",
            ),
            ("assets/part/a.png", "x"),
            ("images/.htaccess", odd),
            ("images/a.png", "x"),
            ("pictures/a.png", "x"),
            (
                "pictures/.htaccess",
                "<Files a.png>\nSomethingNew yes\n</Files>",
            ),
            ("closed/.htaccess", "Deny from all"),
            ("closed/a.png", "x"),
        ],
        None,
    );
    assert_eq!(export.others(), Vec::<String>::new());
    let notes = export.notes("left-out");
    for part in [
        "assets/odd/, as Alola doesn't understand all of its .htaccess",
        "assets/part/a.png, as Alola doesn't understand all of an .htaccess",
        "images/, as Alola doesn't understand all of its .htaccess",
        "pictures/a.png, as Alola doesn't understand all of an .htaccess",
        "closed/, closed by its .htaccess",
    ] {
        assert!(notes.contains(part), "{part}: {notes}");
    }
    assert_eq!(notes.matches("closed by").count(), 1, "{notes}");
}

/// Another host can be another server, with a sign-in.
#[test]
fn a_rule_to_another_host_is_only_exempt_for_https_and_www() {
    for rule in [
        "RewriteCond %{REQUEST_URI} ^/members\nRewriteRule ^(.*)$ https://login.example.org/$1 [R,L]",
        "Redirect /members https://intern.example.org/members",
        "RewriteRule ^members https://login.example.org%{REQUEST_URI} [R,L]",
        "RedirectMatch ^/members/(.*)$ https://login.example.org/members/$1",
    ] {
        let export = with_top_rules(&format!("{PICO_RULES}\n{rule}\n"));
        let others = own_files(&export);
        assert!(
            !others.iter().any(|name| name.starts_with("members")),
            "{rule}: {others:?}"
        );
        assert!(
            others.contains(&"images/a.jpg".into()),
            "{rule}: {others:?}"
        );
        let notes = export.notes("left-out");
        assert!(
            notes.contains("members/, closed by the site's .htaccess with"),
            "{notes}"
        );
    }
    for rule in [
        "RewriteCond %{HTTP_COOKIE} !session\nRewriteRule ^(.*)$ https://login.example.org/$1 [R,L]",
        "RewriteCond %{HTTPS} off [OR]\nRewriteCond %{HTTP_COOKIE} !session\n\
         RewriteRule ^(.*)$ https://login.example.org/$1 [R,L]",
        "RewriteCond %{HTTPS} off [OR]\nRewriteCond %{REQUEST_URI} !^/images\n\
         RewriteRule ^(.*)$ https://login.example.org/$1 [R,L]",
        "RewriteCond %{REQUEST_URI} !^/images\nRewriteRule ^(.*)$ https://login.example.org/$1 [R,L]",
        "RewriteCond %{REMOTE_ADDR} !^10\\.\nRewriteRule ^ https://login.example.org%{REQUEST_URI} [R,L]",
        "RewriteCond %{HTTP_USER_AGENT} Chrome\nRewriteRule ^(.*)$ https://login.example.org/$1 [R,L]",
        "RewriteCond %{HTTPS} off\nRewriteCond %{REQUEST_URI} ^/members\n\
         RewriteRule ^(.*)$ https://login.example.org/$1 [R,L]",
        "RewriteRule ^(.*)$ https://login.example.org/$1 [R,L]",
        "RedirectMatch ^/(.*)$ https://login.example.org/$1",
        // For a site in a folder of its server.
        "RedirectMatch ^/site/members/ https://login.example.org/",
        "RedirectMatch ^/site/members/ /site/login",
        "RewriteCond %{HTTPS} off\nRewriteRule ^members/ https://login.example.org%{REQUEST_URI} [R,L]",
    ] {
        let export = with_top_rules(&format!("{PICO_RULES}\n{rule}\n"));
        let own = own_files(&export);
        assert!(
            !own.contains(&"members/photo.jpg".into()),
            "{rule}: {own:?}"
        );
        let first = &export.report.notes[0].text;
        assert!(first.contains("can't tell"), "{rule}: {first}");
        // Its pages stay.
        assert!(export.files().contains(&"index.html".into()), "{rule}");
    }
    for rule in [
        "RewriteCond %{HTTPS} off\nRewriteCond %{REQUEST_URI} !^/\\.well-known/acme-challenge/\n\
         RewriteRule ^(.*)$ https://%{HTTP_HOST}/$1 [R=301,L]",
        "RewriteCond %{HTTP:X-Forwarded-Proto} =http [OR]\nRewriteCond %{HTTPS} off\n\
         RewriteRule ^ https://%{HTTP_HOST}%{REQUEST_URI} [R=301,L]",
        "RewriteBase /notes/\nRewriteCond %{HTTPS} off\n\
         RewriteRule ^(.*)$ https://site.example/notes/$1 [R=301,L]",
        "Redirect permanent / https://site.example/",
    ] {
        let export = with_top_rules(&format!("{PICO_RULES}\n{rule}\n"));
        assert_eq!(own_files(&export), ALL_OWN, "{rule}");
        assert!(!export.notes("left-out").contains("can't tell"), "{rule}");
    }
}

/// Lines that look harmless, but can put a door in front of files or pages.
#[test]
fn harmless_lines_with_something_odd_in_them_are_not_clear() {
    for rule in [
        "php_value auto_prepend_file \"/home/me/login.php\"",
        "php_value auto_append_file login.php",
        "AddHandler application/x-httpd-php .php .jpg",
        "AddType application/x-httpd-php .jpg",
        "AddHandler cgi-script .jpg",
        "ForceType application/x-httpd-php",
        "RewriteRule ^members/ - [T=application/x-httpd-php]",
        "RewriteRule ^members/ - [T=cgi-script]",
        "RewriteRule ^members/ - [R]",
        "RewriteCond %{REMOTE_ADDR} ^1\nRewriteRule ^members/ - [F]",
        "RewriteCond %{REQUEST_FILENAME} !-F\nRewriteRule ^members/ - [F]",
        "<Files index.php>\nRequire valid-user\n</Files>",
        "AddHandler my-door .jpg",
        "SetOutputFilter PHP",
        "DirectoryIndex login.php index.php",
        // PHP for more than its own files, and a handler that may be a door.
        "SetHandler application/x-httpd-php",
        "<FilesMatch \".\">\nSetHandler application/x-httpd-php\n</FilesMatch>",
        "<FilesMatch \"\\.php$\">\nSetHandler my-door\n</FilesMatch>",
        "<FilesMatch \"\\.php$\">\nSetHandler /login.php\n</FilesMatch>",
        "<FilesMatch \"\\.php$\">\nSetHandler proxy:http://php.example.org/\n</FilesMatch>",
        // The line about PHP opens nothing.
        "<FilesMatch \"\\.php$\">\nSetHandler application/x-httpd-php\nRequire valid-user\n\
         </FilesMatch>",
        "<Files index.php>\nRequire valid-user\n</Files>\n\
         <FilesMatch \"\\.php$\">\nSetHandler application/x-httpd-php\n</FilesMatch>",
        "<Files index.php>\nRequire valid-user\n</Files>\n\
         <FilesMatch \"\\.php$\">\nHeader set X-Robots-Tag none\n</FilesMatch>",
    ] {
        let export = with_top_rules(&format!("{PICO_RULES}\n{rule}\n"));
        assert_eq!(own_files(&export), ["members/linked.jpg"], "{rule}");
        let first = &export.report.notes[0].text;
        assert!(first.contains("can't tell"), "{rule}: {first}");
    }
    for rule in [
        "AddHandler application/x-httpd-php81 .php .phtml",
        "AddType application/x-httpd-php .php",
        "AddType image/webp .webp",
        "AddType application/javascript .js\nAddType text/html .shtml\nAddHandler server-parsed .shtml",
        "DirectoryIndex index.php index.html\nAddOutputFilterByType DEFLATE text/html",
        "php_value auto_prepend_file none\nphp_value memory_limit 128M",
        "<FilesMatch \"\\.php$\">\nDeny from all\n</FilesMatch>\n<Files index.php>\nAllow from all\n</Files>",
    ] {
        let export = with_top_rules(&format!("{PICO_RULES}\n{rule}\n"));
        assert_eq!(own_files(&export), ALL_OWN, "{rule}");
    }
}

fn with_pages(rules: &str) -> TempDir {
    folder(&[
        (".htaccess", rules),
        ("content/index.md", "Front"),
        ("content/about.md", "About"),
        ("content/intern/index.md", "SECRET"),
        ("content/intern/deep.md", "SECRET"),
        (
            "themes/default/index.twig",
            "{{ content }}{% for page in pages %}<a href='{{ page.url }}'>{% endfor %}",
        ),
    ])
}

#[test]
fn pages_that_the_top_htaccess_closes_stay_at_home() {
    for rule in [
        "RewriteRule ^intern(/|$) - [F]",
        "RewriteRule ^intern(/|$) - [G]",
        "RewriteRule ^intern(/|$) - [R=404,L]",
        "RewriteRule ^intern/ - [F]\nRewriteRule ^intern$ - [F]",
        "RewriteCond %{REQUEST_URI} ^/intern\nRewriteRule ^ - [F]",
        "RewriteRule ^intern(/.*)?$ https://login.example.org/ [R,L]",
        "RewriteRule ^intern https://login.example.org%{REQUEST_URI} [R,L]",
        "RewriteCond %{HTTP_COOKIE} !session\nRewriteRule ^intern - [F]",
        "Redirect 403 /intern",
        "Redirect 404 /intern/",
        "Redirect gone /intern",
        "Redirect /intern https://login.example.org/intern",
        "RedirectMatch 403 ^/intern",
    ] {
        for rules in [
            format!("{PICO_RULES}\n{rule}\n"),
            format!("{rule}\n{PICO_RULES}"),
        ] {
            let export = Export::from(with_pages(&rules), None);
            assert_eq!(
                export.files(),
                ["404.html", "about/index.html", "index.html"],
                "{rules}"
            );
            for name in ["intern/index", "intern/deep"] {
                assert_eq!(export.skipped(name), "closed", "{rules}");
            }
            let page = &export.report.skipped[0];
            let line = rule.lines().last().unwrap();
            assert!(page.file.as_deref().unwrap().starts_with("content/intern/"));
            assert!(
                page.text.contains(line) || rule.lines().any(|line| page.text.contains(line)),
                "{}",
                page.text
            );
            let notes = export.notes("left-out");
            assert!(
                notes.contains(
                    "the site's .htaccess closes it, but its title or description may show"
                ),
                "{notes}"
            );
        }
    }
}

/// Apache looks into a folder with the same name first.
#[test]
fn a_page_in_the_place_of_a_closed_folder_stays_at_home() {
    for (rules, has_intern) in [("Deny from all", false), ("SomethingNew yes", true)] {
        let site = with_pages(PICO_RULES);
        write(site.path(), "intern/.htaccess", rules);
        let export = Export::from(site, None);
        let made = export.files();
        assert_eq!(
            made.contains(&"intern/deep/index.html".into()),
            has_intern,
            "{made:?}"
        );
        assert!(made.contains(&"about/index.html".into()), "{made:?}");
        let said = match has_intern {
            false => export.report.skipped[0].text.clone(),
            true => export.report.notes[0].text.clone(),
        };
        assert!(said.contains("a line in intern/.htaccess"), "{said}");
    }
}

#[test]
fn other_rules_leave_the_pages() {
    let all = [
        "404.html",
        "about/index.html",
        "index.html",
        "intern/deep/index.html",
        "intern/index.html",
    ];
    for (rule, is_clear) in [
        ("", true),
        ("RewriteRule ^(config|intern)(/|$) index.php [L]", true),
        (
            "RewriteRule ^(.*)/$ https://site.example/$1 [R=301,L]",
            true,
        ),
        ("RewriteRule ^(.*)/$ /$1 [R=301,L]", true),
        ("RewriteRule ^(.*[^/])$ /$1/ [R=301,L]", true),
        ("RewriteRule ^public/ - [F]", true),
        ("RewriteRule ^intern(/|$) /login [R,L]", false),
        ("RewriteRule ^intern(/|$) gate.php [L]", false),
        ("Redirect /intern /login", false),
        ("RewriteCond %{HTTPS} on\nRewriteRule ^intern - [F]", false),
        ("RedirectMatch 403 ^/site/intern", false),
        ("SomethingNew yes", false),
    ] {
        let export = Export::from(with_pages(&format!("{rule}\n{PICO_RULES}")), None);
        assert_eq!(export.files(), all, "{rule}");
        let notes = export.notes("left-out");
        assert_eq!(notes.contains("can't tell"), !is_clear, "{rule}: {notes}");
    }
}

#[test]
fn a_closed_front_page_is_said_first_and_a_closed_site_stops_the_export() {
    let export = Export::from(with_pages("RewriteRule ^$ - [F]"), None);
    assert!(!export.files().contains(&"index.html".into()));
    let first = &export.report.notes[0].text;
    assert!(
        first.contains("closes the front page") && first.contains("RewriteRule ^$ - [F]"),
        "{first}"
    );
    let site = with_pages("RewriteRule .* - [F]");
    let out = tempfile::tempdir().unwrap();
    let error = build(site.path(), out.path(), None).error.unwrap();
    assert!(error.contains(".htaccess closes"), "{error}");
}

#[test]
fn the_first_note_says_what_goes_along_all_the_same() {
    let first = |rules: &str| with_top_rules(rules).report.notes[0].text.clone();
    let unclear = first("SomethingNew yes");
    assert!(unclear.contains("Files in assets/ and the theme, linked files and all pages that no clear rule closes go along"), "{unclear}");
    assert!(!unclear.contains("password"), "{unclear}");
    for rules in [
        "AuthType Basic\nAuthUserFile /home/me/.htpasswd\nRequire valid-user",
        "Order deny,allow\nDeny from all\nAllow from 10.0.0.1",
    ] {
        let text = first(rules);
        assert!(text.contains("An export has no password"), "{text}");
    }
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
        assert!(took.as_secs() < 10, "{between}: {took:?}");
    }
}

/// Everybody has these lines, and no visitor with a browser meets them.
#[test]
fn rules_against_bots_close_nothing_and_those_for_browsers_are_not_clear() {
    let with = |wanted: &str| {
        with_top_rules(&format!(
            "RewriteCond %{{HTTP_USER_AGENT}} {wanted}\nRewriteRule .* - [F]\n{PICO_RULES}"
        ))
    };
    for bots in [
        "BadBot",
        "^BadBot [NC]",
        "(ahrefsbot|semrushbot|mj12bot) [NC]",
        "^$",
        "^(HTTrack|Wget) [NC,OR]\nRewriteCond %{HTTP_USER_AGENT} libwww-perl",
    ] {
        let export = with(bots);
        assert_eq!(own_files(&export), ALL_OWN, "{bots}");
        assert!(!export.notes("left-out").contains("can't tell"), "{bots}");
        assert!(export.files().contains(&"index.html".into()));
    }
    for browsers in [
        "!BadBot",
        "!^$",
        "Mozilla",
        "(BadBot|Firefox)",
        "chrome/9 [NC]",
        "[Cc]hrome/9",
        "Safari",
        "Edg",
        ".*",
        "^.+$",
        "[a-z]",
        "(a)\\1",
        "BadBot [OR]\nRewriteCond %{HTTPS} on",
    ] {
        let export = with(browsers);
        assert_eq!(own_files(&export), ["members/linked.jpg"], "{browsers}");
        assert!(
            export.report.notes[0].text.contains("can't tell"),
            "{browsers}"
        );
    }
}

#[test]
fn an_htaccess_above_the_site_is_named() {
    let place = folder(&[
        (".htaccess", "RewriteRule ^pico/assets/secret - [F]"),
        ("pico/.htaccess", "Options -Indexes"),
        ("pico/content/index.md", "x"),
        ("pico/themes/default/index.twig", "x"),
        ("pico/assets/secret/a.png", "x"),
    ]);
    let out = tempfile::tempdir().unwrap();
    let report = out.path().join("report.json");
    let mut command = Command::new(env!("CARGO_BIN_EXE_alola"));
    command
        .arg("build")
        .arg("--root")
        .arg(place.path().join("pico"));
    command.arg("--out").arg(out.path().join("out"));
    let run = command.arg("--report").arg(&report).output().unwrap();
    assert!(run.status.success());
    let said = String::from_utf8(run.stderr).unwrap();
    let file = place.path().join(".htaccess");
    let wanted = format!(
        "warning: {}: this is above the site, so Alola doesn't read it",
        file.display()
    );
    assert!(said.contains(&wanted), "{said}");
    assert!(!said.contains("pico/.htaccess: this"), "{said}");
    // The report is for others too, and this is a place on somebody's computer.
    let text = fs::read_to_string(&report).unwrap();
    assert!(!text.contains("above the site"), "{text}");
    // Its rules aren't judged.
    assert!(out.path().join("out/assets/secret/a.png").exists());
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
        assert!(start.elapsed() < Duration::from_secs(10), "{part}");
    }
    // Each has another name.
    let names: String = (0..150_000).map(|n| format!(" a{n}=b")).collect();
    let start = Instant::now();
    with_template(&format!("<head{names}><p{names}>"));
    assert!(start.elapsed() < Duration::from_secs(10));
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

/// As a web server sends it.
#[test]
fn a_linked_folder_comes_along_with_its_index() {
    let all = [
        "cv/_bg.png",
        "cv/cv long.pdf",
        "cv/cv.css",
        "cv/index.html",
        "js/_cv.js",
        "talks/index.htm",
        "talks/one/index.html",
    ];
    for (link, wanted) in [
        ("/cv", "../cv/"),
        ("/cv/", "../cv/"),
        ("../cv", "../cv/"),
        ("cv/?a=b#c", "../cv/?a=b#c"),
        ("https://old.example/cv", "../cv/"),
        ("%base_url%/cv?print#c", "../cv/?print#c"),
        ("/cv/index.html", "../cv/index.html"),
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
        let files = export.files();
        let own = ["cv/", "talks/", "js/"];
        let own = files
            .iter()
            .filter(|name| own.iter().any(|top| name.starts_with(top)));
        assert_eq!(Vec::from_iter(own), all, "{link}");
        // It is the owner's, to the last byte.
        assert_eq!(export.raw("cv/index.html"), CV[0].1);
        let notes = export.notes("left-out");
        for left in ["cv/notes.pdf", "talks/two/index.html"] {
            assert!(notes.contains(left), "{notes}");
        }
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
    let export = with_cv(&[("content/about.md", "[a](/talks)")], None);
    let made = export.text("about/index.html");
    // Not all hosts look for this name.
    assert!(made.contains("href=\"../talks/index.htm\""), "{made}");
    assert!(export.files().contains(&"cv/index.html".into()));

    let export = with_cv(&[], None);
    // A style sheet needs no link, but the page does.
    assert_eq!(
        export.files(),
        ["404.html", "cv/_bg.png", "cv/cv.css", "index.html"]
    );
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
    assert!(!notes.contains("assets") && !export.files().contains(&"list/a.pdf".into()));
}

/// Pico's own rules only hand over what isn't there.
#[test]
fn a_folder_wins_over_a_page_with_its_address() {
    let list = "{% for p in pages %}<a href='{{ p.url }}'></a>{% endfor %}{{ content }}";
    let more = |rules: &'static str| {
        [
            (".htaccess", rules),
            ("content/cv.md", "The page"),
            ("content/cv/more.md", "More"),
            ("content/talks/index.md", "The page"),
            ("content/tool.md", "The page"),
            ("tool/index.php", "<?php"),
            ("themes/default/index.twig", list),
        ]
    };
    for config in ["", "rewrite_url: false"] {
        let mut more = more(PICO_RULES).to_vec();
        more.push(("config/a.yml", config));
        let export = with_cv(&more, None);
        assert_eq!(export.raw("cv/index.html"), CV[0].1);
        assert!(!export.files().contains(&"talks/index.html".into()));
        assert!(export.files().contains(&"talks/index.htm".into()));
        assert!(export.text("cv/more/index.html").contains("More"));
        for page in ["cv", "talks/index"] {
            assert_eq!(export.skipped(page), "no-address");
        }
        let front = export.text("index.html");
        assert!(
            front.contains("'cv/'") && front.contains("'talks/index.htm'"),
            "{front}"
        );
        // Nobody can run this one, so the page is better than nothing.
        assert!(export.text("tool/index.html").contains("The page"));
        assert!(export.notes("php").contains("tool/index.php"));
    }
    // Here Pico answers for the folder.
    let rules = "RewriteEngine on\nRewriteRule ^cv(/|$) index.php [L]\n";
    let export = with_cv(&more(rules), None);
    assert!(export.text("cv/index.html").contains("The page"));
}

/// Neither the file nor what it links to.
#[test]
fn a_closed_folder_stays_closed_if_it_is_linked() {
    let secret = "<!-- SECRET --><img src=b.png><a href=deep/>a</a>";
    let site = |rules: &str, own: &str, name: &str| {
        let root = folder(&[
            (".htaccess", &format!("{PICO_RULES}\n{rules}\n")),
            ("content/index.md", &format!("[a](/{name}) [b](/{name}/)")),
        ]);
        write(root.path(), &format!("{name}/index.html"), secret);
        write(root.path(), &format!("{name}/deep/index.html"), secret);
        write(root.path(), &format!("{name}/b.pdf"), secret);
        if !own.is_empty() {
            write(root.path(), &format!("{name}/.htaccess"), own);
        }
        root
    };
    for (rules, own, name) in [
        ("", "Require all denied", "cv"),
        ("", "Deny from all", "cv"),
        ("", "AuthType Basic\nRequire valid-user", "cv"),
        ("", "SomethingNew yes", "cv"),
        (
            "",
            "<Files index.html>\nRequire all denied\n</Files>\nRedirect 403 /",
            "cv",
        ),
        (
            "<FilesMatch \"\\.html$\">\nRequire all denied\n</FilesMatch>",
            "",
            "cv",
        ),
        ("RewriteRule ^cv/ - [F]", "", "cv"),
        ("RewriteRule ^cv(/|$) index.php [L]", "", "cv"),
        (
            "RewriteRule ^cv(/|$) https://login.example/ [R,L]",
            "",
            "cv",
        ),
        ("Redirect 404 /cv", "", "cv"),
        // Lines that Alola can't read, and that close the folder.
        (
            "<If \"%{REQUEST_URI} =~ m#^/cv#\">\nRequire all denied\n</If>",
            "",
            "cv",
        ),
        (
            "SetEnvIf Request_URI \"^/cv\" priv\nOrder allow,deny\nAllow from all\nDeny from env=priv",
            "",
            "cv",
        ),
        (
            "SetEnvIf Request_URI \"^/cv\" priv\n<RequireAll>\nRequire all granted\n\
             Require not env priv\n</RequireAll>",
            "",
            "cv",
        ),
        ("RewriteRule ^cv - [F,S=1]", "", "cv"),
        ("RewriteRule ^cv(?<!x) - [F]", "", "cv"),
        ("<Limit GET>\nRequire all denied\n</Limit>", "", "cv"),
        ("Order allow,deny\nAllow from all\nDeny from 127", "", "cv"),
        // The server takes the folder for a file with this name, or with none.
        ("<Files cv>\nRequire all denied\n</Files>", "", "cv"),
        (
            "<FilesMatch \"^[^.]+$\">\nRequire all denied\n</FilesMatch>",
            "",
            "cv",
        ),
        (
            "",
            "<FilesMatch \"^$\">\nRequire all denied\n</FilesMatch>",
            "cv",
        ),
        ("", "<Files cv>\nRequire all denied\n</Files>", "cv"),
        // It is no link on the disk, but it is a folder.
        (
            "RewriteCond %{REQUEST_FILENAME} !-l\nRewriteRule ^cv/?$ - [F]",
            "",
            "cv",
        ),
        (
            "RewriteCond %{REQUEST_FILENAME} -l\nRewriteRule ^ - [L]\nRewriteRule ^cv/?$ - [F]",
            "",
            "cv",
        ),
        // These look as if they were about the last `/`.
        (
            "RewriteRule ^(.+)/$ https://login.example/?to=$1 [R,L]",
            "",
            "cv",
        ),
        ("RewriteRule ^(.+)/$ /login/$1 [R=301,L]", "", "cv"),
        (
            "RewriteCond %{REQUEST_FILENAME} -d\nRewriteRule /$ /login.txt [R,L]",
            "",
            "cv",
        ),
        (
            "RewriteRule ^cv$ /cv/ [R=301,L]\nRewriteRule ^cv/$ - [F]",
            "",
            "cv",
        ),
        // The server would send visitors round and round.
        ("RedirectMatch 301 ^/(.*)/index\\.html$ /$1/", "", "cv"),
        // Only the address of the folder.
        ("RewriteRule ^cv/?$ - [F]", "", "cv"),
        ("RewriteRule ^cv/?$ index.php [L]", "", "cv"),
        ("RewriteRule ^cv/?$ gate.php [L]", "", "cv"),
        ("RewriteRule ^cv$ - [F]", "", "cv"),
        ("RedirectMatch 403 ^/cv/?$", "", "cv"),
        ("RedirectMatch ^/cv/?$ /login", "", "cv"),
        (
            "RewriteCond %{HTTP_COOKIE} !session\nRewriteRule ^cv/?$ - [F]",
            "",
            "cv",
        ),
        (
            "RewriteCond %{HTTPS} on\nRewriteRule ^cv/?$ - [F]",
            "",
            "cv",
        ),
        ("", "", "backup"),
        ("", "", "drafts"),
        ("", "", ".cv"),
        ("", "", "vendor"),
    ] {
        let export = Export::from(site(rules, own, name), None);
        assert_eq!(
            export.files(),
            ["404.html", "index.html"],
            "{rules} {own} {name}"
        );
        let all: String = export
            .report
            .notes
            .iter()
            .map(|note| note.text.clone())
            .collect();
        assert!(!all.contains("SECRET"));
        assert!(
            all.contains(&format!("{name}/")) || all.contains(&format!("{name} is")),
            "{all}"
        );
        assert!(!all.contains(&format!("{name} isn't there")), "{all}");
    }
    // Rules that only tidy addresses close nothing.
    for rules in [
        "",
        "RewriteCond %{THE_REQUEST} /index\\.html\nRewriteRule ^(.*)index\\.html$ /$1 [R=301,L]",
        "RewriteCond %{THE_REQUEST} ^[A-Z]{3,9}\\ /.*index\\.html\\ HTTP/\n\
         RewriteRule ^(.*)index\\.html$ https://%{HTTP_HOST}/$1 [R=301,L]",
        "RewriteCond %{THE_REQUEST} \\s/+(.*/)?index\\.html[\\s?]\n\
         RewriteRule ^(.*/)?index\\.html$ /$1 [R=301,L]",
        "RewriteRule ^cv$ /cv/ [R=301,L]",
        "RedirectMatch 301 ^/cv$ /cv/",
        "RewriteRule ^cv/?$ cv/index.html [L]",
        "RewriteCond %{REQUEST_FILENAME} -d\nRewriteRule [^/]$ %{REQUEST_URI}/ [R=301,L]",
        "RewriteCond %{REQUEST_FILENAME} -d\nRewriteRule ^(.+[^/])$ https://%{HTTP_HOST}/$1/ [R=301]",
        "RewriteCond %{REQUEST_FILENAME} !-f\nRewriteRule ^(.*[^/])$ /$1/ [R=301,L]",
        "RewriteCond %{REQUEST_FILENAME} !-d\nRewriteRule ^(.*)/$ /$1 [R=301,L]",
    ] {
        let export = Export::from(site(rules, "", "cv"), None);
        assert!(
            export.files().contains(&"cv/deep/index.html".into()),
            "{rules}"
        );
    }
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
    assert_eq!(Export::from(site, None).files(), ["404.html", "index.html"]);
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
    assert!(
        start.elapsed() < Duration::from_secs(20),
        "{:?}",
        start.elapsed()
    );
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
                 <form action=/send.php></form><a href=/both>x</a><img src=/content/b.png>",
            ),
            ("content/b.png", "x"),
            ("pictures/a.png", "x"),
            ("both/index.html", "x"),
            ("both/index.php", "<?php"),
            ("assets/demo/index.html", "<a href=/talk/>x</a>"),
            ("talk/index.html", "x"),
            // One of the theme's templates is no page of the owner's.
            ("themes/default/old.html", "<a href=/never>x</a>"),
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
        "content/b.png is left out, but it is linked from cv/index.html",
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
fn a_closed_address_of_a_folder_has_its_line_in_the_note() {
    let rule = "RewriteRule ^cv/?$ - [F]";
    let rules = format!("{PICO_RULES}\n{rule}\n");
    let export = with_cv(&[(".htaccess", &rules), ("content/a.md", "[a](/cv)")], None);
    let notes = export.notes("left-out");
    let text = format!(
        "cv/ is left out, but it is linked from a. The site's .htaccess closes its address with {rule}"
    );
    assert!(notes.contains(&text), "{notes}");
}

/// What ordinary sites have in their `.htaccess` for speed and good order.
#[test]
fn common_lines_do_not_keep_a_linked_folder_out() {
    for lines in [
        "<IfModule mod_expires.c>\nExpiresActive On\nExpiresDefault \"access plus 1 month\"\n\
         ExpiresByType text/html \"access plus 0 seconds\"\n</IfModule>",
        "<IfModule mod_deflate.c>\nAddOutputFilterByType DEFLATE text/html text/css\n\
         SetOutputFilter DEFLATE\nSetEnvIfNoCase Request_URI \\.(?:gif|jpe?g|png)$ no-gzip dont-vary\n\
         BrowserMatch ^Mozilla/4 gzip-only-text/html\nHeader append Vary User-Agent env=!dont-vary\n\
         </IfModule>",
        "<IfModule mod_headers.c>\n<FilesMatch \"\\.(js|css|png|jpg|woff2?)$\">\n\
         Header set Cache-Control \"max-age=31536000, public\"\n</FilesMatch>\n\
         Header always set Strict-Transport-Security \"max-age=31536000\" env=HTTPS\n\
         Header set X-Frame-Options SAMEORIGIN\nHeader unset ETag\n</IfModule>\nFileETag None",
        "<IfModule mod_mime.c>\nAddType font/woff2 .woff2\nAddType image/svg+xml svg svgz\n\
         AddEncoding gzip svgz\nAddCharset utf-8 .css .js\n</IfModule>\nAddDefaultCharset utf-8",
        "RewriteCond %{HTTPS} !=on\nRewriteRule ^(.*)$ https://%{HTTP_HOST}/$1 [R=301,L]",
        "RewriteCond %{HTTPS} off\nRewriteRule .* https://%{HTTP_HOST}%{REQUEST_URI} [L,R=301]",
        "RewriteCond %{HTTP:X-Forwarded-Proto} !https\n\
         RewriteRule ^ https://%{HTTP_HOST}%{REQUEST_URI} [L,R=301]",
        "RewriteCond %{HTTP_HOST} !^www\\. [NC]\nRewriteRule ^(.*)$ https://www.%{HTTP_HOST}/$1 [R=301,L]",
        "RewriteCond %{HTTP_HOST} ^www\\.(.+)$ [NC]\nRewriteRule ^ https://%1%{REQUEST_URI} [R=301,L]",
        "RewriteCond %{HTTP_USER_AGENT} ^.*(AhrefsBot|SemrushBot|HTTrack).*$ [NC]\nRewriteRule .* - [F,L]",
        "RewriteCond %{REQUEST_METHOD} ^(TRACE|TRACK)\nRewriteRule .* - [F]",
        "<FilesMatch \"(^\\.|\\.(bak|conf|ini|log|sh|sql|sw[op])|~)$\">\nRequire all denied\n</FilesMatch>",
        "<Files .htaccess>\nOrder allow,deny\nDeny from all\n</Files>",
        "<IfModule mod_php.c>\nphp_value upload_max_filesize 64M\nphp_flag display_errors Off\n</IfModule>",
        "<IfModule mime_module>\nAddHandler application/x-httpd-ea-php81 .php .php8 .phtml\n</IfModule>",
        "ErrorDocument 404 /404.html\nServerSignature Off\nOptions +FollowSymLinks -Indexes",
        "DirectoryIndex index.html index.htm index.php\nDefaultLanguage en",
        "Order allow,deny\nAllow from all\nDeny from 203.0.113.9 198.51.100.0/24 192.0.2.",
        "<RequireAll>\nRequire all granted\nRequire not ip 203.0.113.9 2001:db8::/32\n</RequireAll>",
        "Redirect 301 /old.html /new",
        "RewriteRule ^old/(.*)$ /new/$1 [R=301,L]",
        "RewriteCond %{HTTP_USER_AGENT} Chrome\nRewriteRule ^members/ - [F]",
    ] {
        let rules = format!("{lines}\n{PICO_RULES}");
        let export = with_cv(&[(".htaccess", &rules), ("content/a.md", "[a](/cv)")], None);
        let notes = export.notes("left-out");
        for name in ["cv/index.html", "cv/cv long.pdf", "talks/one/index.html"] {
            assert!(
                export.files().contains(&name.into()),
                "{name}: {lines}\n{notes}"
            );
        }
        let is_loud = lines.contains("Chrome") || lines.contains("%1");
        assert!(is_loud || !notes.contains("can't tell"), "{lines}\n{notes}");
    }
}

/// Nobody can tell what this closes, so the owner's own HTML opens nothing.
#[test]
fn with_a_line_that_is_not_clear_only_links_by_name_from_pages_count() {
    let rules = format!("{PICO_RULES}\nSomethingNew yes\n");
    let page = "[a](/cv/index.html) [b](/talks) [c](/cv/notes.pdf)";
    let export = with_cv(&[(".htaccess", &rules), ("content/a.md", page)], None);
    let own = [
        "404.html",
        "a/index.html",
        "cv/index.html",
        "cv/notes.pdf",
        "index.html",
    ];
    assert_eq!(export.files(), own);
    let notes = export.notes("left-out");
    for text in [
        "cv/cv long.pdf (linked from cv/index.html)",
        "talks/ is left out, but it is linked from a, cv/index.html. The site's .htaccess may close its address \
         with SomethingNew yes",
        "links to them by their names",
    ] {
        assert!(notes.contains(text), "{text}\n{notes}");
    }
}

/// As the web server would show that folder, or nothing.
#[test]
fn a_page_behind_a_folder_is_never_made_up_for() {
    let site = |rules: &str, more: &[(&str, &str)]| {
        let rules = format!("{rules}\n{PICO_RULES}");
        let files = [(".htaccess", &*rules), ("content/cv.md", "The page")];
        with_cv(&[&files, more].concat(), None)
    };
    // No link leads there, but visitors know the address of the page.
    let export = site("", &[]);
    assert_eq!(export.raw("cv/index.html"), CV[0].1);
    assert!(export.files().contains(&"cv/cv long.pdf".into()));
    assert_eq!(export.skipped("cv"), "no-address");
    let text = |export: &Export| {
        let page = export.report.skipped.iter().find(|page| page.what == "cv");
        page.map(|page| page.text.clone()).unwrap_or_default()
    };
    assert!(text(&export).contains("so visitors see cv/index.html there"));
    assert!(!text(&export).contains("lost"));
    let export = site("", &[("config/b.yml", "rewrite_url: false")]);
    assert!(
        text(&export).contains("the page at ?cv, and that is lost"),
        "{}",
        text(&export)
    );

    // Neither of them.
    for (rules, more, reason) in [
        ("RewriteRule ^cv/?$ - [F]", None, "closes this page"),
        (
            "RewriteRule ^cv/?$ /login [R]",
            None,
            "closes its address with RewriteRule",
        ),
        (
            "SomethingNew yes",
            None,
            "may close its address with SomethingNew yes",
        ),
        (
            "<Files index.html>\nRequire all denied\n</Files>",
            None,
            "closed by an .htaccess",
        ),
        (
            "DirectoryIndex disabled",
            None,
            "a DirectoryIndex in an .htaccess doesn't name it",
        ),
        (
            "",
            Some(("cv/.htaccess", "Require all denied")),
            "a line in cv/.htaccess",
        ),
        (
            "",
            Some(("cv/.htaccess", "SomethingNew yes")),
            "may close its address with a line in cv/.htaccess",
        ),
    ] {
        let export = site(rules, more.as_slice());
        assert!(!export.files().contains(&"cv/index.html".into()), "{rules}");
        assert!(text(&export).contains(reason), "{rules}: {}", text(&export));
    }
    // Pico answers, and not the folder.
    let export = site("RewriteRule ^cv(/|$) index.php [L]", &[]);
    assert!(export.text("cv/index.html").contains("The page"));
    let private = [
        ("content/backup.md", "The page"),
        ("backup/index.html", "SECRET"),
    ];
    assert_eq!(site("", &private).skipped("backup"), "no-address");
}

/// A block for names of files counts for a page too.
#[test]
fn a_page_that_a_block_for_files_closes_stays_at_home() {
    let block = |name: &str| format!("<Files {name}>\nRequire all denied\n</Files>\n{PICO_RULES}");
    for (name, there, is_closed) in [
        ("a", None, true),
        ("b", None, false),
        ("b", Some("a/x.png"), true),
    ] {
        let mut files = vec![
            (".htaccess", block(name)),
            ("content/a/b.md", "SECRET".into()),
        ];
        files.extend(there.map(|there| (there, "x".into())));
        let files: Vec<(&str, &str)> = files.iter().map(|(name, text)| (*name, &**text)).collect();
        let export = Export::of(&files, None);
        assert_eq!(
            export.files().contains(&"a/b/index.html".into()),
            !is_closed,
            "{name}"
        );
        if is_closed {
            assert_eq!(export.skipped("a/b"), "closed");
        }
    }
}

/// A host sends the file for the address of the folder too.
#[test]
fn an_index_with_a_closed_address_stays_out_by_its_name_too() {
    let page = ("content/a.md", "[a](/cv/index.html) [b](/cv/)");
    let rules = format!("{PICO_RULES}\nRewriteRule ^cv/?$ - [F]\n");
    let export = with_cv(&[(".htaccess", &rules), page], None);
    assert!(!export.files().contains(&"cv/index.html".into()));
    let rules = format!("{PICO_RULES}\nRewriteCond %{{HTTPS}} on\nRewriteRule ^cv/?$ - [F]\n");
    let export = with_cv(&[(".htaccess", &rules), page], None);
    assert!(export.files().contains(&"cv/index.html".into()));
    let notes = export.notes("left-out");
    assert!(!notes.contains("cv/ is left out"), "{notes}");
    assert!(
        notes.contains("cv/index.html goes along all the same"),
        "{notes}"
    );
    let files = [
        (".htaccess", "RewriteRule ^assets/demo/?$ - [F]"),
        ("assets/demo/index.html", "SECRET"),
        ("assets/a.png", "x"),
    ];
    let export = Export::of(&files, None);
    assert_eq!(export.others(), ["assets/a.png"]);
}

#[test]
fn a_directory_index_says_what_a_folder_shows() {
    let files = [
        ("content/index.md", "[a](/cv)"),
        ("cv/index.html", "old"),
        ("cv/index.php", "<?php"),
        ("cv/start.html", "new"),
    ];
    let own = |export: &Export| -> Vec<String> {
        let files = export.files().into_iter();
        files.filter(|name| name.starts_with("cv/")).collect()
    };
    for (line, wanted) in [
        ("", &["cv/index.html"][..]),
        ("DirectoryIndex index.html index.php", &["cv/index.html"]),
        ("DirectoryIndex start.html index.html", &["cv/start.html"]),
        (
            "DirectoryIndex index.none\nDirectoryIndex index.html",
            &["cv/index.html"],
        ),
        (
            "<IfModule mod_dir.c>\nDirectoryIndex start.html\n</IfModule>",
            &["cv/start.html"],
        ),
        (
            "<IfModule mod_odd.c>\nDirectoryIndex start.html\n</IfModule>",
            &["cv/index.html"],
        ),
        ("DirectoryIndex index.php index.html", &[]),
        ("DirectoryIndex disabled", &[]),
        ("DirectoryIndex index.none /index.php", &[]),
    ] {
        for place in [".htaccess", "cv/.htaccess"] {
            let export = Export::of(&[&files[..], &[(place, line)]].concat(), None);
            assert_eq!(own(&export), wanted, "{place}: {line}");
            if let ["cv/start.html"] = wanted {
                assert!(export.text("index.html").contains("\"cv/start.html\""));
            }
            let php = export.notes("php").contains("cv/index.php");
            assert_eq!(
                php,
                line.is_empty() || line.contains("odd") || line.contains("index.php index.html"),
                "{line}"
            );
        }
    }
}

/// At the top it also says what the front page is.
#[test]
fn a_directory_index_that_hides_the_front_page_is_loud() {
    let page = ("content/index.md", "[a](/cv)");
    let line = (".htaccess", "DirectoryIndex start.html index.php");
    let cv = ("cv/start.html", "new");
    let export = Export::of(&[page, line, cv], None);
    assert!(export.files().contains(&"cv/start.html".into()));
    assert!(!export.notes("left-out").contains("can't tell"));
    let export = Export::of(&[page, line, cv, ("start.html", "x")], None);
    assert!(!export.files().contains(&"cv/start.html".into()));
    let notes = export.notes("left-out");
    assert!(
        notes.contains("can't tell what: DirectoryIndex start.html"),
        "{notes}"
    );
    // A program can ask for a password.
    let line = (".htaccess", "DirectoryIndex gate.php start.html");
    let export = Export::of(&[page, line, cv], None);
    assert!(!export.files().contains(&"cv/start.html".into()));
    // This is no page of Pico's.
    let line = (".htaccess", "DirectoryIndex /default.html");
    let more = [
        ("content/cv.md", "The page"),
        ("cv/index.html", "x"),
        ("default.html", "x"),
    ];
    let export = Export::of(&[&[page, line], &more[..]].concat(), None);
    assert!(!export.files().contains(&"cv/index.html".into()));
    // The folder is closed, whatever its index is called.
    let lines = "DirectoryIndex start.html index.php\nRewriteRule ^cv/?$ /login [R]";
    let files = [
        page,
        (".htaccess", lines),
        cv,
        ("content/cv.md", "The page"),
    ];
    let export = Export::of(&files, None);
    assert!(!export.files().iter().any(|name| name.starts_with("cv/")));
    assert_eq!(export.skipped("cv"), "no-address");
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
fn files_that_only_the_owners_html_links_to_are_named() {
    let page = "[a](/cv) [b](/cv/notes.pdf)";
    let notes = with_cv(&[("content/a.md", page)], None).notes("left-out");
    let start = "taken although no page of Pico links to them";
    let note = notes
        .lines()
        .find(|note| note.starts_with(start))
        .unwrap_or_default();
    for text in [
        "cv/cv long.pdf (linked from cv/index.html)",
        "talks/index.htm (linked from cv/index.html)",
        "talks/one/index.html (linked from talks/index.htm)",
    ] {
        assert!(note.contains(text), "{text}\n{notes}");
    }
    assert!(!note.contains("notes.pdf"), "{note}");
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
    assert_eq!(export.report.assets, 6000);
    // Nobody reads that many notes.
    assert!(export.report.notes.len() < 50);
    assert!(export.notes("other").contains("5975 more links to folders"));
    assert!(
        start.elapsed() < Duration::from_secs(15),
        "{:?}",
        start.elapsed()
    );
}
