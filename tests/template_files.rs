//! Templates whose files don't end with `.twig`. What is wanted here is what
//! Pico 2.1.4 gives with its plugin PicoDeprecated 2.1.4.

mod support;

use std::sync::Arc;
use std::time::{Duration, Instant};

use alola::site::Site;
use alola::watch::watch;
use arc_swap::ArcSwap;
use support::{folder, get, shown, site, write};

const THEME: &str = "themes/default/pico-theme.yml";
const INDEX: &str = "themes/default/index.twig";
const PAGE: (&str, &str) = ("content/index.md", "---\nTitle: <T>\n---\nx");

/// What the home page of a theme for Pico 2.1 is. The index comes first.
fn home(files: &[(&str, &str)]) -> String {
    let files: Vec<_> = files
        .iter()
        .map(|(name, text)| (format!("themes/default/{name}"), *text))
        .collect();
    let mut files: Vec<_> = files.iter().map(|(name, text)| (&**name, *text)).collect();
    files.push(PAGE);
    // The folder has to stay until the page is made.
    let root = folder(&files);
    get(&Site::load(root.path()).unwrap(), "/").body
}

#[test]
fn an_html_include_works() {
    let got = home(&[
        (
            "index.twig",
            "{% include 'header.html' %}|{{ include('b.txt') }}",
        ),
        ("header.html", "<h1>{{ meta.title }}</h1>"),
        ("b.txt", "T{{ 3 }}"),
    ]);
    assert_eq!(got, "<h1>&lt;T&gt;</h1>|T3");
}

#[test]
fn an_html_include_of_an_html_include_works() {
    let got = home(&[
        ("index.twig", "{% include 'a.html' %}"),
        ("a.html", "a{% include './sub//b.html' %}"),
        ("sub/b.html", "b{% include 'sub/c.html' %}"),
        (
            "sub/c.html",
            "c{% if false %}{% include 'a.html' %}{% endif %}",
        ),
    ]);
    assert_eq!(got, "abc");
}

#[test]
fn every_tag_which_names_a_file_takes_any_ending() {
    let got = home(&[
        (
            "index.twig",
            "{% extends 'base.html' %}{% import 'm.html' as m %}{% from 'n.html' import b %}\
             {% block a %}{{ m.a(1) }}{{ b(2) }}{% endblock %}",
        ),
        ("base.html", "[{% block a %}{% endblock %}]"),
        ("m.html", "{% macro a(x) %}<{{ x }}>{% endmacro %}"),
        ("n.html", "{% macro b(x) %}({{ x }}){% endmacro %}"),
    ]);
    assert_eq!(got, "[<1>(2)]");
}

#[test]
fn a_name_in_a_condition_or_list_counts() {
    for (index, wanted) in [
        ("{% include true ? 'a.html' : 'b.html' %}", "A"),
        ("{% include false ? 'a.html' : 'b.html' %}", "B"),
        ("{% include none ?? 'b.html' %}", "B"),
        ("{% include ''|default('b.html') %}", "B"),
        ("{% include ['no.html', 'b.html'] %}", "B"),
        ("{% include [none ?? 'no.html', 'b.html'] only %}", "B"),
        ("{% include 'no.html' ignore missing %}!", "!"),
        ("{% include 'a.html' only %}", "A"),
    ] {
        let got = home(&[("index.twig", index), ("a.html", "A"), ("b.html", "B")]);
        assert_eq!(got, wanted, "{index}");
    }
}

#[test]
fn source_gives_the_text_as_it_is() {
    let raw = "<b>{{ x }}</b>\r\n{% broken";
    for (index, wanted) in [
        ("{{ source('raw.html') }}", raw),
        (
            "{{ source('raw.html')|upper }}",
            "&lt;B&gt;{{ X }}&lt;/B&gt;\r\n{% BROKEN",
        ),
        ("{{ source('raw.html')|length }}", "25"),
        (
            "{% set s = source('raw.html') %}{{ s }}",
            "&lt;b&gt;{{ x }}&lt;/b&gt;\r\n{% broken",
        ),
        ("[{{ source('no.html', true) }}]", "[]"),
        ("[{{ source('no.html', ignore_missing = true) }}]", "[]"),
        (
            "[{{ source('no.html', ignoreMissing = true) is null }}]",
            "[1]",
        ),
        ("{{ true ? source('raw.html') : 'x' }}", raw),
        (
            "{{ source('raw.html')|nl2br }}",
            "<b>{{ x }}</b><br />\r\n{% broken",
        ),
        (
            "{{ source('raw.html') ~ '<' }}",
            "&lt;b&gt;{{ x }}&lt;/b&gt;\r\n{% broken&lt;",
        ),
        ("{{ source('a' ~ '.x', true) ?: 'none' }}", "none"),
        ("{{ source('index.twig')|length }}", "33"),
    ] {
        let theme = [("index.twig", index), ("raw.html", raw)];
        assert_eq!(home(&theme), wanted, "{index}");
    }
    let site = site(&[
        (INDEX, "{% if false %}{{ source('raw.html') }}{% endif %}ok"),
        ("themes/default/raw.html", raw),
    ]);
    assert_eq!(get(&site, "/").body, "ok");
    assert_eq!(site.warnings, Vec::<String>::new());
}

#[test]
fn a_file_can_be_text_and_a_template() {
    let got = home(&[
        (
            "index.twig",
            "{{ source('a.html') }}={% include 'a.html' %}",
        ),
        ("a.html", "{{ 1 + 1 }}"),
    ]);
    assert_eq!(got, "{{ 1 + 1 }}=2");
}

#[test]
fn source_without_its_file_is_an_error_in_its_place() {
    let got = home(&[("index.twig", "\n{{ source('no.html') }}")]);
    let wanted = "themes/default/index.twig:2: the theme has no template &quot;no.html&quot;";
    assert!(got.contains(wanted), "{got}");
}

/// Visitors see this one.
#[test]
fn a_text_that_cannot_be_read_does_not_name_the_folders_of_the_server() {
    let root = folder(&[(INDEX, "{{ source('parts/a.html') }}")]);
    std::fs::create_dir(root.path().join("themes/default/parts")).unwrap();
    std::fs::write(root.path().join("themes/default/parts/a.html"), b"1\n\xff").unwrap();
    let site = Site::load(root.path()).unwrap();
    let got = get(&site, "/").body;
    assert!(
        got.contains(": parts/a.html:2: the text is not valid UTF-8"),
        "{got}"
    );
    let place = shown(root.path());
    assert!(!got.contains(&place), "{got}");
    // The owner gets the whole path.
    let warnings = site.warnings.join("\n");
    let whole = root.path().join("themes/default/parts/a.html:2:");
    assert!(warnings.contains(&shown(&whole)), "{warnings}");
}

/// The home page and `/post`, whose template is `template`.
fn pages(version: i64, template: &str, files: &[(&str, &str)]) -> [String; 2] {
    let root = folder(files);
    std::fs::remove_file(root.path().join(INDEX)).unwrap();
    for (name, text) in files.iter().chain(&[
        (THEME, &*format!("api_version: {version}")),
        (
            "content/post.md",
            &*format!("---\nTemplate: {template}\n---\n"),
        ),
    ]) {
        write(root.path(), name, text);
    }
    match Site::load(root.path()) {
        Ok(site) => ["/", "/post"].map(|url| get(&site, url).body),
        Err(e) => [format!("{e:#}"), String::new()],
    }
}

#[test]
fn a_page_template_may_be_html_below_version_2() {
    const POST: &str = "themes/default/post.html";
    const SUB: &str = "themes/default/sub/post.html";
    let html = ("themes/default/index.html", "H{{ content }}");
    let twig = (INDEX, "T");
    for version in [0, 1] {
        let [index, post] = pages(version, "post", &[html, (POST, "P")]);
        assert_eq!((&*index, &*post), ("H<p>Welcome</p>", "P"), "{version}");
        for (template, files, wanted) in [
            // The `.twig` file comes first.
            ("index", vec![twig, html], "T"),
            // Without its folder, as in Pico.
            ("sub/post", vec![twig, (POST, "top"), (SUB, "sub")], "top"),
            ("a.b", vec![twig, ("themes/default/a.b.html", "ab")], "ab"),
        ] {
            let got = pages(version, template, &files);
            assert_eq!(got, ["T", wanted], "{version} {template}");
        }
        let [_, post] = pages(version, "sub/post", &[twig, (SUB, "sub")]);
        assert_eq!(post, "T");
    }
    for version in [2, 3] {
        let [index, _] = pages(version, "post", &[html]);
        assert!(index.contains("the theme has no templates"), "{index}");
        let [_, post] = pages(version, "post", &[twig, (POST, "P")]);
        assert_eq!(post, "T");
    }
}

/// Pico shows an error. A theme that somebody else has made seldom has the templates
/// that the pages of a site name.
#[test]
fn a_page_whose_template_is_not_there_gets_the_index() {
    let post = ("content/post.md", "---\nTitle: P\nTemplate: post\n---\nx");
    let files = [
        post,
        ("content/two.md", post.1),
        ("content/404.md", "---\nTemplate: lost\n---\ngone"),
        (INDEX, "I{{ content }}{{ meta.template }}"),
    ];
    let site = support::site(&files);
    assert_eq!(get(&site, "/post").body, "I<p>x</p>post");
    let nowhere = get(&site, "/nowhere");
    assert_eq!((nowhere.status, &*nowhere.body), (404, "I<p>gone</p>lost"));
    let count = |name: &str| site.warnings.iter().filter(|w| w.contains(name)).count();
    assert_eq!((count("post.twig"), count("lost.twig")), (1, 1));
    assert!(get(&site, "/post").warnings.is_empty());

    // Nothing else is forgiven: a template that is broken, one that includes what
    // isn't there, and a name that is none.
    for (path, text, page) in [
        ("themes/default/post.twig", "{% if %}", post.1),
        (
            "themes/default/post.twig",
            "{% include 'no.twig' %}",
            post.1,
        ),
        (
            "themes/default/other.twig",
            "",
            "---\nTemplate: [post]\n---\n",
        ),
        (INDEX, "{% if %}", post.1),
    ] {
        let site = support::site(&[(INDEX, "I"), ("content/post.md", page), (path, text)]);
        assert_eq!(get(&site, "/post").status, 500, "{path}: {text}");
    }

    // Without an index, it is an error as before.
    let root = folder(&[post, ("themes/default/other.twig", "")]);
    std::fs::remove_file(root.path().join(INDEX)).unwrap();
    let site = Site::load(root.path()).unwrap();
    let page = get(&site, "/post");
    assert_eq!(page.status, 500);
    assert!(
        page.body.contains("no template &quot;post.twig&quot;"),
        "{}",
        page.body
    );
    let warnings = site.warnings.join("\n");
    assert!(
        warnings.contains("so this page shows an error: content/post.md"),
        "{warnings}"
    );
}

/// The page is only made with the other file if the first isn't there.
#[test]
fn a_broken_page_template_is_not_replaced_by_html() {
    let html = ("themes/default/index.html", "H");
    for index in [
        "{% include 'x' %}",
        "{% extends 'x' %}",
        "{{ 1 matches 2 }}",
    ] {
        let [got, _] = pages(0, "index", &[(INDEX, index), html]);
        assert!(got.contains("themes/default/index.twig:1"), "{got}");
    }
}

#[test]
fn what_an_html_page_template_names_is_loaded() {
    let files = [
        ("themes/default/index.html", "{% include 'nav.html' %}"),
        ("themes/default/nav.html", "nav{{ base_dir ? 1 }}"),
    ];
    assert_eq!(pages(0, "index", &files), ["nav1", "nav1"]);
    let root = folder(&files);
    std::fs::remove_file(root.path().join(INDEX)).unwrap();
    std::fs::remove_file(root.path().join(THEME)).unwrap();
    let warnings = Site::load(root.path()).unwrap().warnings;
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("nav.html: this uses base_dir"));
}

/// An old theme of `.html` files with this `autoescape` of the site.
fn html_theme(own: &str, more: &[(&str, &str)]) -> tempfile::TempDir {
    let config = format!("twig_config: {{autoescape: {own}}}");
    let files = [
        ("themes/default/index.html", "{{ meta.title }}"),
        ("plugins/PicoDeprecated/PicoDeprecated.php", ""),
        ("config/config.yml", &config),
        PAGE,
    ];
    let root = folder(&[&files, more].concat());
    std::fs::remove_file(root.path().join(INDEX)).unwrap();
    std::fs::remove_file(root.path().join(THEME)).unwrap();
    root
}

#[test]
fn an_html_theme_escapes_as_other_old_themes_do() {
    let plugin = [("plugins/PicoTags.php", "")];
    for (own, more, wanted, warning) in [
        ("~", &[][..], "<T>", None),
        ("html", &[][..], "<T>", Some("autoescape has no effect")),
        ("html", &plugin, "&lt;T&gt;", Some("autoescape is on")),
        ("true", &plugin, "<T>", Some("autoescape has no effect")),
    ] {
        let site = Site::load(html_theme(own, more).path()).unwrap();
        assert_eq!(get(&site, "/").body, wanted, "{own}");
        let warnings = site.warnings.join("\n");
        assert_eq!(warnings.matches("autoescape").count(), warning.iter().len());
        assert!(warnings.contains(warning.unwrap_or("")), "{warnings}");
        assert!(warnings.contains("Themes for older versions work without it"));
    }
}

/// It keeps its escaping, and waits for the files of the theme on the disk.
#[test]
fn an_html_theme_that_is_kept_stays_as_it_is() {
    for (own, wanted) in [("html", "&lt;T&gt;"), ("true", "<T>")] {
        let next = [
            ("plugins/PicoTags.php", ""),
            ("themes/b/index.twig", "{% include 'late.html' %}"),
        ];
        let root = html_theme(own, &next);
        let site = Arc::new(ArcSwap::from_pointee(Site::load(root.path()).unwrap()));
        let _watching = watch(root.path().to_owned(), site.clone()).unwrap();
        let settings = "theme: b\ntwig_config: {autoescape: false}";
        write(root.path(), "config/config.yml", settings);
        let start = Instant::now();
        while !site.load().keeps_theme() {
            assert!(start.elapsed() < LIMIT);
            std::thread::sleep(Duration::from_millis(10));
        }
        wait_for(&site, wanted);
        write(root.path(), "themes/b/late.html", "late");
        wait_for(&site, "late");
    }
}

/// Losing `pico-theme.yml` makes this theme an old one.
#[test]
fn a_theme_with_html_parts_says_that_it_stops_escaping() {
    let root = folder(&[
        PAGE,
        (INDEX, "{% include 'a.html' %}"),
        ("themes/default/a.html", "{{ meta.title }}"),
    ]);
    let site = Site::load(root.path()).unwrap();
    assert_eq!(get(&site, "/").body, "&lt;T&gt;");
    std::fs::remove_file(root.path().join(THEME)).unwrap();
    let site = site.reload().unwrap();
    assert_eq!(get(&site, "/").body, "<T>");
    let warnings = site.warnings.join("\n");
    assert!(warnings.contains("no longer escape text"), "{warnings}");
}

#[test]
fn unused_html_files_are_left_alone() {
    let broken = "{% if %}{{ a matches 'x' }}";
    for version in [0, 3] {
        let root = folder(&[
            (THEME, &format!("api_version: {version}")),
            (INDEX, "ok"),
            ("themes/default/index.html", broken),
            ("themes/default/demo.html", broken),
            ("themes/default/docs/licence.txt", "{%"),
        ]);
        let theme = root.path().join("themes/default");
        std::fs::write(theme.join("photo.html"), b"\xff\xfe").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("/etc/hosts", theme.join("away.html")).unwrap();
        let site = Site::load(root.path()).unwrap();
        assert_eq!(get(&site, "/").body, "ok");
        assert_eq!(site.warnings, Vec::<String>::new(), "{version}");
    }
}

#[test]
fn a_broken_html_include_is_named_with_its_line() {
    let site = site(&[
        (INDEX, "{% if false %}{% include 'a.html' %}{% endif %}ok"),
        ("themes/default/a.html", "\n{{ a matches 'x' }}"),
    ]);
    assert_eq!(get(&site, "/").body, "ok");
    let warnings = site.warnings.join("\n");
    assert!(warnings.contains("a.html:2:"), "{warnings}");
}

/// Pico would show these files. Alola doesn't know them, and mustn't leave
/// them out without a word.
#[test]
fn a_name_made_while_rendering_says_what_is_wrong() {
    for tag in [
        "{% include 'a' ~ '.html' %}",
        "{% include 'a' ~ '.html' ignore missing %}",
        "{% include 'a' ~ '.html' only %}",
        "{% include 'a' ~ '.html' ignore missing only %}",
        "{% include ['a' ~ '.html', 'b.twig'] %}",
        "{% include ['a' ~ '.html', 'b.twig'] only %}",
        "{% extends 'a' ~ '.html' %}",
        "{% import 'a' ~ '.html' as m %}",
        "{% from 'a' ~ '.html' import m %}",
        "{{ source('a' ~ '.html') }}",
        "{{ source('a' ~ '.html', true) }}",
        "{{ source('b' ~ '.twig', true) }}",
    ] {
        let got = home(&[
            ("index.twig", &format!("\n{tag}")),
            ("a.html", "A"),
            ("b.twig", "B"),
        ]);
        let name = if tag.contains("'b' ~") {
            "b.twig"
        } else {
            "a.html"
        };
        let wanted = format!(
            "themes/default/index.twig:2: the theme has the file &quot;{name}&quot;, but it \
             isn&#039;t loaded"
        );
        let got = got.replace("&#39;", "&#039;").replace("&#x27;", "&#039;");
        assert!(got.contains(&wanted), "{tag}: {got}");
        assert!(!got.contains("no template"), "{tag}: {got}");
    }
    // Once a tag names it, any other can use it.
    let known = "{% if false %}{% include 'a.html' %}{% endif %}{% include 'a' ~ '.html' %}";
    assert_eq!(home(&[("index.twig", known), ("a.html", "A")]), "A");
    // The first that is there comes first, and one that isn't is no error.
    for (tag, wanted) in [
        ("{% include ['b.twig', 'a' ~ '.html'] %}", "B"),
        ("{% include ['c' ~ '.html', 'b.twig'] %}", "B"),
        ("{% include 'c' ~ '.html' ignore missing %}!", "!"),
    ] {
        let theme = [("index.twig", tag), ("a.html", "A"), ("b.twig", "B")];
        assert_eq!(home(&theme), wanted, "{tag}");
    }
}

#[test]
fn hidden_html_files_are_refused_as_hidden() {
    for name in [".a.html", ".parts/a.html", "a.html~"] {
        for tag in ["{% include", "{% import"] {
            let end = if tag.ends_with("import") {
                "as m %}"
            } else {
                "%}"
            };
            let index = format!("{tag} '{name}' {end}");
            let got = home(&[("index.twig", &index), (name, "A")]);
            assert!(got.contains("hidden files are not loaded"), "{name}: {got}");
        }
    }
}

#[cfg(unix)]
#[test]
fn a_linked_html_file_outside_the_theme_is_refused() {
    use std::os::unix::fs::symlink;
    let root = folder(&[
        (INDEX, "{% include 'in.html' %}{% include 'out.html' %}"),
        ("themes/default/parts/real.html", "in"),
        ("secret.html", "secret"),
    ]);
    let theme = root.path().join("themes/default");
    symlink("parts/real.html", theme.join("in.html")).unwrap();
    symlink("../../secret.html", theme.join("out.html")).unwrap();
    let site = Site::load(root.path()).unwrap();
    let body = get(&site, "/").body;
    assert!(!body.contains("secret"), "{body}");
    assert!(body.contains("no template &quot;out.html&quot;"), "{body}");
    let warnings = site.warnings.join("\n");
    assert!(
        warnings.contains("out.html: left out, as it is a link to outside the theme"),
        "{warnings}"
    );

    write(
        root.path(),
        INDEX,
        "{% include 'in.html' %}{{ source('out.html', true) }}",
    );
    let site = Site::load(root.path()).unwrap();
    assert_eq!(get(&site, "/").body, "in");
    let warnings = site.warnings.iter();
    let warnings: Vec<_> = warnings.filter(|w| w.contains("out.html")).collect();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
}

/// Writing the name in full doesn't help with these.
#[cfg(unix)]
#[test]
fn a_link_that_is_not_followed_is_named_as_such() {
    use std::os::unix::fs::symlink;
    let root = folder(&[
        (INDEX, ""),
        ("secret.html", "secret"),
        ("away/x.html", "x"),
        ("themes/default/real/x.html", "x"),
    ]);
    let theme = root.path().join("themes/default");
    symlink("../../secret.html", theme.join("out.html")).unwrap();
    symlink("../../secret.html", theme.join("out.twig")).unwrap();
    symlink("../../away", theme.join("away")).unwrap();
    symlink("real", theme.join("in")).unwrap();
    symlink("nowhere.html", theme.join("gone.html")).unwrap();
    let outside = "it is a link to outside the theme";
    let folders = "links to folders are not followed";
    for (tag, name, reason) in [
        ("{% include 'out' ~ '.html' %}", "out.html", outside),
        (
            "{% include 'out' ~ '.html' ignore missing %}",
            "out.html",
            outside,
        ),
        ("{{ source('out' ~ '.html', true) }}", "out.html", outside),
        ("{{ source('out.twig') }}", "out.twig", outside),
        ("{% include 'away/x.html' %}", "away/x.html", folders),
        ("{% include 'in/x.html' only %}", "in/x.html", folders),
        (
            "{% include 'in/x' ~ '.html' ignore missing %}",
            "in/x.html",
            folders,
        ),
        ("{{ source('in/x.html') }}", "in/x.html", folders),
    ] {
        write(root.path(), INDEX, tag);
        let site = Site::load(root.path()).unwrap();
        let got = get(&site, "/").body.replace("&quot;", "'");
        let wanted = format!("the theme has the file '{name}', but it is left out, as {reason}");
        assert!(got.contains(&wanted), "{tag}: {got}");
        assert!(!got.contains("hint"), "{tag}: {got}");
    }
    write(
        root.path(),
        INDEX,
        "{% include 'gone.html' ignore missing %}ok",
    );
    let site = Site::load(root.path()).unwrap();
    assert_eq!(get(&site, "/").body, "ok");
    let warnings = site.warnings.join("\n");
    let wanted = "gone.html: left out, as it is a link to no file";
    assert!(warnings.contains(wanted), "{warnings}");
}

/// The disk of a Mac takes `A.html` and `a.html` as the same name.
#[test]
fn a_name_in_full_never_gets_the_advice_to_write_it_in_full() {
    let root = folder(&[(INDEX, "{% include 'late.html' %}")]);
    let site = Site::load(root.path()).unwrap();
    write(root.path(), "themes/default/late.html", "late");
    let got = get(&site, "/").body.replace("&quot;", "'");
    let wanted = "the theme has the file 'late.html', but there was none of exactly this name when \
                  the site was read (hint: look at capital and small letters)";
    assert!(got.contains(wanted), "{got}");
}

#[test]
fn a_file_too_large_to_read_is_an_error_of_its_own() {
    let large = "x".repeat(4 * 1024 * 1024 + 1);
    let index = "{% if meta.title %}{{ source('a.html') }}{% endif %}";
    let got = home(&[("index.twig", index), ("a.html", &large)]);
    assert!(
        got.contains("a.html") && got.contains("larger than 4 MiB"),
        "{got}"
    );
}

const LIMIT: Duration = Duration::from_secs(30);

fn wait_for(site: &ArcSwap<Site>, wanted: &str) {
    let start = Instant::now();
    loop {
        let body = get(&site.load(), "/").body;
        if body == wanted {
            return;
        }
        assert!(start.elapsed() < LIMIT, "no {wanted:?}: {body}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn changing_an_html_include_reloads() {
    let root = folder(&[
        (INDEX, "{% include 'a.html' %}{{ source('b.svg', true) }}"),
        ("themes/default/a.html", "1"),
    ]);
    let site = Arc::new(ArcSwap::from_pointee(Site::load(root.path()).unwrap()));
    let _watching = watch(root.path().to_owned(), site.clone()).unwrap();
    wait_for(&site, "1");
    write(root.path(), "themes/default/a.html", "2");
    wait_for(&site, "2");
    // One which wasn't there, and one which was never used.
    write(root.path(), "themes/default/b.svg", "<svg>");
    wait_for(&site, "2<svg>");
    write(root.path(), "themes/default/c.html", "3");
    write(
        root.path(),
        "themes/default/a.html",
        "{% include 'c.html' %}",
    );
    wait_for(&site, "3<svg>");
    write(root.path(), "themes/default/c.html", "4");
    wait_for(&site, "4<svg>");
}

/// Links to a file which comes later, or has other links on the way.
#[cfg(unix)]
#[test]
fn a_linked_file_which_comes_later_or_changes_reloads() {
    use std::os::unix::fs::symlink;
    let root = folder(&[
        (
            INDEX,
            "{% include 'a.html' ignore missing %}{% include 'b.twig' ignore missing %}!",
        ),
        ("themes/default/parts/other.html", ""),
        ("themes/default/parts/one.html", "1"),
    ]);
    let theme = root.path().join("themes/default");
    symlink("parts/next.html", theme.join("a.html")).unwrap();
    symlink("late.html", theme.join("parts/next.html")).unwrap();
    symlink("parts/late2.html", theme.join("b.twig")).unwrap();
    let site = Arc::new(ArcSwap::from_pointee(Site::load(root.path()).unwrap()));
    let _watching = watch(root.path().to_owned(), site.clone()).unwrap();
    wait_for(&site, "!");
    for (name, text, wanted) in [
        ("late.html", "a", "a!"),
        ("late2.html", "b", "ab!"),
        ("late.html", "c", "cb!"),
        ("late2.html", "d", "cd!"),
    ] {
        write(&theme, &format!("parts/{name}"), text);
        wait_for(&site, wanted);
    }
    std::fs::remove_file(theme.join("parts/late.html")).unwrap();
    wait_for(&site, "d!");
    // The link in between leads elsewhere.
    symlink("one.html", theme.join("parts/new")).unwrap();
    std::fs::rename(theme.join("parts/new"), theme.join("parts/next.html")).unwrap();
    wait_for(&site, "1d!");
}

/// The running theme stays while the new one lacks a file, and has to go once
/// that file comes.
#[test]
fn an_html_include_which_comes_later_ends_the_wait() {
    let root = folder(&[(INDEX, "old")]);
    let site = Arc::new(ArcSwap::from_pointee(Site::load(root.path()).unwrap()));
    let _watching = watch(root.path().to_owned(), site.clone()).unwrap();
    write(root.path(), INDEX, "{% include 'late.html' %}");
    let start = Instant::now();
    while !site.load().keeps_theme() {
        assert!(start.elapsed() < LIMIT);
        std::thread::sleep(Duration::from_millis(10));
    }
    wait_for(&site, "old");
    write(root.path(), "themes/default/late.html", "new");
    wait_for(&site, "new");
}

#[test]
fn an_html_page_template_which_changes_reloads() {
    let root = folder(&[("themes/default/index.html", "1")]);
    std::fs::remove_file(root.path().join(INDEX)).unwrap();
    std::fs::remove_file(root.path().join(THEME)).unwrap();
    let site = Arc::new(ArcSwap::from_pointee(Site::load(root.path()).unwrap()));
    let _watching = watch(root.path().to_owned(), site.clone()).unwrap();
    write(root.path(), "themes/default/index.html", "2");
    wait_for(&site, "2");
    // One which breaks doesn't take the place of the running one.
    write(
        root.path(),
        "themes/default/index.html",
        "{{ a matches 'x' }}",
    );
    let start = Instant::now();
    while !site.load().keeps_theme() {
        assert!(start.elapsed() < LIMIT);
        std::thread::sleep(Duration::from_millis(10));
    }
    wait_for(&site, "2");
}
