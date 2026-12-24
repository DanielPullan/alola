//! Whole sites: from a request to a page.

mod support;

use std::path::{Path, PathBuf};
use std::time::Instant;

use alola::site::{PageRequest, Site};
use alola::theme::ThemeEnv;
use support::{folder, get, request, shown, site, write};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn default_site() -> Site {
    Site::load(&fixture("site_basic")).unwrap()
}

/// The page with every run of blanks as one space.
fn squeezed(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn default_theme() {
    let site = default_site();
    for (url, status, parts) in [
        (
            "/",
            200,
            &[
                "<title>Home | Pico</title>",
                "<link rel=\"canonical\" href=\"http://x/\" />",
                "href=\"http://x/themes/default/css/style.css\"",
                "<body>",
                "<li class=\"active\"> <a href=\"http://x/\">Home</a> </li>",
                "<h1>Pico</h1>",
            ][..],
        ),
        (
            "/sub/page",
            200,
            &["<link rel=\"canonical\" href=\"http://x/sub/page\" />"][..],
        ),
        ("/?sub/page", 200, &["href=\"http://x/sub/page\" />"]),
        ("/?sub%2Fpage&x=1", 200, &["href=\"http://x/sub/page\" />"]),
        ("/?x=1", 200, &["href=\"http://x/\" />"]),
        ("/caf%C3%A9", 200, &["href=\"http://x/caf%C3%A9\" />"]),
        ("/nope", 404, &["<div id=\"main\""]),
        ("/404", 404, &["<div id=\"main\""]),
        ("/sub/nope", 404, &["<div id=\"main\""]),
        ("/_hidden", 404, &["<div id=\"main\""]),
        ("/../escape", 404, &["<div id=\"main\""]),
    ] {
        let page = get(&site, url);
        let body = squeezed(&page.body);
        assert_eq!(page.status, status, "{url}: {body}");
        assert_eq!(page.content_type, "text/html; charset=utf-8");
        for part in parts {
            assert!(body.contains(part), "{url} lacks {part}: {body}");
        }
        assert!(body.starts_with("<!DOCTYPE html>") && body.ends_with("</html>"));
        assert_eq!(body.contains("rel=\"canonical\""), status == 200, "{url}");
        assert!(page.warnings.is_empty(), "{:?}", page.warnings);
    }
}

#[test]
fn title_and_theme_settings() {
    let theme = include_str!("fixtures/site_basic/themes/default/index.twig");
    let site = site(&[
        ("themes/default/index.twig", theme),
        (
            "themes/default/pico-theme.yml",
            include_str!("fixtures/site_basic/themes/default/pico-theme.yml"),
        ),
        (
            "config/config.yml",
            "site_title: My <Site>\ntheme_config:\n  widescreen: true\n",
        ),
        (
            "content/index.md",
            "---\nTitle: Welcome\nDescription: A <b>bold</b> \"site\"\n---\nHi",
        ),
        (
            "content/_meta.md",
            "---\nLogo: \"%theme_url%/l.png\"\nTagline: \"*Hey*\"\nSocial:\n  - {title: Git, url: \"http://g/\", icon: oct}\n---\n",
        ),
        ("content/b.md", "---\nTitle: B\nHidden: true\n---\n"),
    ]);
    let body = squeezed(&get(&site, "/").body);
    for part in [
        "<title>Welcome | My &lt;Site&gt;</title>",
        "content=\"A bold &quot;site&quot;\"",
        "<body class=\"widescreen\">",
        "<img src=\"http://x/themes/default/l.png\" alt=\"\" />",
        "<div id=\"title\" class=\"tagline\">",
        "<p><em>Hey</em></p>",
        "<a href=\"http://g/\" title=\"Git\" role=\"button\"> <span class=\"icon-oct\"",
        "<p>Hi</p>",
    ] {
        assert!(body.contains(part), "no {part} in {body}");
    }
    assert!(!body.contains(">B</a>"));
}

#[test]
fn built_in_error_page() {
    let site = site(&[(
        "themes/default/index.twig",
        "{{ meta.title }}|{{ meta.robots }}|{{ content }}|{{ current_page is null ? 'none' }}{{ previous_page }}{{ next_page }}{{ is_front_page ? 'front' }}",
    )]);
    let page = get(&site, "/nope");
    assert_eq!(page.status, 404);
    assert_eq!(
        page.body,
        "Error 404|noindex,nofollow|<h1>Error 404</h1>\n<p>Woops. Looks like this page doesn't exist.</p>|none"
    );
    assert_eq!(get(&site, "/").body, "Home||<p>Welcome</p>|");
}

#[test]
fn nearest_error_page() {
    let site = site(&[
        ("content/404.md", "Top %site_title%"),
        ("content/sub/404.md", "---\nTemplate: other\n---\nSub"),
        ("content/sub/a.md", "A"),
        ("themes/default/other.twig", "[{{ content }}]"),
    ]);
    for (url, body) in [
        ("/nope", "<p>Top Pico</p>"),
        ("/sub/nope", "[<p>Sub</p>]"),
        ("/sub/404", "[<p>Sub</p>]"),
        ("/404", "<p>Top Pico</p>"),
        ("/?sub/nope", "[<p>Sub</p>]"),
        ("/?%FF", "<p>Top Pico</p>"),
        ("/%FF", "<p>Top Pico</p>"),
    ] {
        let page = get(&site, url);
        assert_eq!((page.status, page.body.as_str()), (404, body), "{url}");
    }
}

#[test]
fn templates_by_name() {
    let site = site(&[
        (
            "themes/default/about.twig",
            "ABOUT-TEMPLATE {{ meta.title }}",
        ),
        (
            "themes/default/in/deep.twig",
            "DEEP {% include 'in/../about.twig' %}{% include 'in/./x.twig' %}",
        ),
        ("themes/default/in/x.twig", "X"),
        ("themes/other/index.twig", "OTHER THEME"),
        ("themes/secret.twig", "SECRET"),
        ("content/about.md", "---\nTitle: A\nTemplate: about\n---\n"),
        ("content/deep.md", "---\nTemplate: in/deep\n---\n"),
        ("content/up.md", "---\nTemplate: ../other/index\n---\n"),
        ("content/up2.md", "---\nTemplate: in/../../secret\n---\n"),
        ("content/abs.md", "---\nTemplate: /etc/passwd\n---\n"),
        (
            "content/back.md",
            "---\nTemplate: '..\\other\\index'\n---\n",
        ),
        ("content/none.md", "---\nTemplate: <b>\n---\n"),
        ("content/list.md", "---\nTemplate: [a]\n---\n"),
        ("content/zero.md", "---\nTemplate: 0\n---\nZero"),
    ]);
    assert_eq!(get(&site, "/about").body, "ABOUT-TEMPLATE A");
    assert_eq!(get(&site, "/deep").body, "DEEP ABOUT-TEMPLATE X");
    assert_eq!(get(&site, "/zero").body, "<p>Zero</p>");
    for (url, name) in [
        ("/up", "../other/index.twig"),
        ("/up2", "in/../../secret.twig"),
        ("/abs", "/etc/passwd.twig"),
        ("/back", "..\\other\\index.twig"),
        ("/none", "<b>.twig"),
    ] {
        // It is as if the page named none.
        let page = get(&site, url);
        assert_eq!((page.status, &*page.body), (200, ""), "{url}");
        let wanted = format!("the theme has no template \"{name}\"");
        let warnings = site.warnings.join("\n");
        assert!(warnings.contains(&wanted), "{url}: {warnings}");
    }
    assert!(
        get(&site, "/list")
            .body
            .contains("content/list.md: the template must be a name")
    );
}

#[test]
fn includes_stay_in_the_theme() {
    for name in [
        "../other/index.twig",
        "/etc/passwd",
        "..\\x.twig",
        "a/../../x.twig",
    ] {
        for source in [
            format!("{{% include '{}' %}}", name.replace('\\', "\\\\")),
            format!("{{% extends '{}' %}}", name.replace('\\', "\\\\")),
            format!("{{% include '{}' only %}}", name.replace('\\', "\\\\")),
        ] {
            let site = site(&[
                ("themes/default/index.twig", &source),
                ("themes/other/index.twig", "OTHER"),
                ("themes/x.twig", "OTHER"),
            ]);
            let page = get(&site, "/");
            assert_eq!(page.status, 500, "{source}");
            assert!(
                page.body.contains("themes/default/index.twig:1: "),
                "{source}: {}",
                page.body
            );
        }
    }
}

#[cfg(unix)]
#[test]
fn links_out_of_the_theme_are_left_out() {
    use std::os::unix::fs::symlink;
    let root = folder(&[
        ("themes/default/real.twig", "REAL"),
        ("secret.twig", "SECRET"),
        ("dir/a.twig", "SECRET"),
    ]);
    let theme = root.path().join("themes/default");
    symlink(root.path().join("secret.twig"), theme.join("out.twig")).unwrap();
    symlink(theme.join("real.twig"), theme.join("in.twig")).unwrap();
    symlink(root.path().join("dir"), theme.join("dir")).unwrap();
    symlink(theme.join("nowhere"), theme.join("gone.twig")).unwrap();
    let env = ThemeEnv::load(&theme).unwrap();
    assert!(env.has("in.twig") && env.has("real.twig") && env.has("./real.twig"));
    assert!(!env.has("out.twig") && !env.has("dir/a.twig") && !env.has("gone.twig"));
    assert_eq!(env.warnings.len(), 3, "{:?}", env.warnings);

    // A theme which is itself a link to outside `themes`.
    symlink(root.path().join("dir"), root.path().join("themes/linked")).unwrap();
    write(root.path(), "config/config.yml", "theme: linked");
    let error = Site::load(root.path()).unwrap_err().to_string();
    assert!(error.contains("outside"), "{error}");
}

#[test]
fn bad_theme_names() {
    for name in [
        "../content",
        "..",
        ".",
        "/etc",
        "a/../..",
        "none",
        "'a\\b'",
        "default/../../x",
        "\"a\\0b\"",
    ] {
        let root = folder(&[("config/config.yml", &format!("theme: {name}"))]);
        let error = format!("{:#}", Site::load(root.path()).unwrap_err());
        assert!(error.contains("setting \"theme\""), "{name}: {error}");
    }
}

#[test]
fn hosts() {
    let site = site(&[(
        "themes/default/index.twig",
        "{{ base_url }} {{ current_page.url }}",
    )]);
    for (host, https, url) in [
        ("example.com", false, "http://example.com"),
        ("example.com:8080", false, "http://example.com:8080"),
        ("example.com:80", false, "http://example.com"),
        ("example.com", true, "https://example.com"),
        ("example.com:443", false, "https://example.com"),
        ("example.com:80", true, "https://example.com:80"),
        ("127.0.0.1:3000", false, "http://127.0.0.1:3000"),
        ("[::1]:3000", false, "http://[::1]:3000"),
        ("[::1]", false, "http://[::1]"),
        ("", false, "http://localhost"),
        ("a b", false, "http://localhost"),
        ("evil.com/x", false, "http://localhost"),
        ("a\"><script>", false, "http://localhost"),
        ("a@b", false, "http://localhost"),
        ("a:b", false, "http://localhost"),
        ("a:", false, "http://localhost"),
        ("a:0", false, "http://localhost"),
        ("a:99999", false, "http://localhost"),
        ("a:80:80", false, "http://localhost"),
        ("[::1", false, "http://localhost"),
        ("[x]", false, "http://localhost"),
        ("é.com", false, "http://localhost"),
        ("%62ase_url%", false, "http://localhost"),
        (&"a".repeat(300), true, "https://localhost"),
    ] {
        let req = PageRequest {
            path: "/".into(),
            query: None,
            host: host.into(),
            https,
        };
        assert_eq!(site.handle(&req).body, format!("{url} {url}/"), "{host}");
    }
}

#[test]
fn urls_from_settings() {
    let show = "{{ base_url }} {{ theme_url }} {{ assets_url }} {{ plugins_url }} {{ config.base_url }} {{ config.themes_url }} {{ pages['sub/page'].url }} {{ 'sub/page'|link({a: 1})|raw }}";
    let body = |config: &str, url: &str| {
        let site = site(&[
            ("config/config.yml", config),
            ("themes/default/index.twig", show),
            ("content/sub/page.md", ""),
        ]);
        get(&site, url).body
    };
    assert_eq!(
        body(
            "base_url: https://e.com/pico\nassets_dir: files/public",
            "/"
        ),
        "https://e.com/pico https://e.com/pico/themes/default https://e.com/pico/files/public https://e.com/pico/plugins https://e.com/pico/ https://e.com/pico/themes/ https://e.com/pico/sub/page https://e.com/pico/sub/page?a=1"
    );
    assert_eq!(
        body(
            "rewrite_url: false\nthemes_url: /t\nassets_url: http://cdn/a/\nplugins_url: p",
            "/"
        ),
        "http://x /t/default http://cdn/a http://x/p http://x/ /t/ http://x/?sub%2Fpage http://x/?sub%2Fpage&a=1"
    );
    // Pico never sees such a path without rewriting.
    let site = site(&[
        ("config/config.yml", "rewrite_url: false"),
        ("content/a.md", "A"),
    ]);
    assert_eq!(get(&site, "/a").status, 404);
    assert_eq!(get(&site, "/?a").body, "<p>A</p>");
    assert_eq!(get(&site, "/index.php?a").body, "<p>A</p>");
}

#[test]
fn which_page_a_request_is_for() {
    let site = site(&[
        ("content/a.md", "A"),
        ("content/b.md", "B"),
        ("content/0.md", "Zero"),
        ("content/s/index.md", "S"),
    ]);
    for (url, body) in [
        ("", "Welcome"),
        ("/index.php", "Welcome"),
        ("/a", "A"),
        ("/a/", "A"),
        ("/a?x=1", "A"),
        ("/a?", "A"),
        // As in Pico, the query comes first.
        ("/a?b", "B"),
        ("/a?b&x=1", "B"),
        ("/?/b/", "B"),
        ("/a?x=1&b", "A"),
        ("/a?0", "A"),
        ("/0", "Welcome"),
        ("/s", "S"),
        ("/?s", "S"),
        ("/?index", "Welcome"),
    ] {
        let page = get(&site, url);
        assert_eq!(
            (page.status, page.body),
            (200, format!("<p>{body}</p>")),
            "{url}"
        );
    }
    assert_eq!(get(&site, "/?&b").status, 404);
    // Also if the path still has its query.
    let mut req = request("/a");
    req.path = "/a?x=1".into();
    assert_eq!(site.handle(&req).status, 200);
}

#[test]
fn placeholders_get_the_settings_of_the_request() {
    let site = site(&[(
        "content/index.md",
        "---\nTitle: Home\n---\n`%config.base_url%|%config.themes_url%|%config.rewrite_url%|%config.debug%|%config.timezone%|%config.content_ext%|%theme_url%|%base_url%?a|%version%|%meta.title%`",
    )]);
    assert_eq!(
        get(&site, "/").body,
        "<p><code>http://x/|http://x/themes/|1||UTC|.md|http://x/themes/default|http://x/a|2.1.4|Home</code></p>"
    );
}

#[test]
fn warnings_name_the_file() {
    let long = "x".repeat(600 * 1024);
    let root = folder(&[
        (
            "content/a.md",
            "---\nTitle: A\nDate: nonsense\n---\n%config.long% %config.long% %config.long%",
        ),
        (
            "config/config.yml",
            &format!("long: {}", &long[..200 * 1024]),
        ),
        (
            "content/b.md",
            &format!("---\nTitle: B\n---\n{}", "%config.long% ".repeat(9)),
        ),
    ]);
    let site = Site::load(root.path()).unwrap();
    assert!(
        site.warnings.iter().any(|w| w.contains("a.md:3: ")),
        "{:?}",
        site.warnings
    );
    assert!(get(&site, "/a").warnings.is_empty());
    let warnings = get(&site, "/b").warnings;
    assert_eq!(warnings.len(), 1);
    assert!(
        warnings[0].starts_with("content/b.md: placeholder %config.long%"),
        "{warnings:?}"
    );
}

#[test]
fn one_broken_page() {
    let site = site(&[
        (
            "content/broken.md",
            "---\nTitle: ok\nx: [1\n---\nBody of *it*",
        ),
        ("content/latin.md", ""),
        (
            "themes/default/index.twig",
            "{{ content }}{% for p in pages %}{{ p.id }}={{ p.title }} {% endfor %}{{ 'broken'|content }}{{ pages.broken.meta.YAML_ParseError ? '!' }}",
        ),
    ]);
    let page = get(&site, "/broken");
    assert_eq!(page.status, 500);
    assert!(
        page.body.contains("<pre>content/broken.md:"),
        "{}",
        page.body
    );
    // Visitors don't see where the site is.
    assert!(!page.body.contains(&shown(&site.root)));
    assert_eq!(
        get(&site, "/").body,
        "<p>Welcome</p>index=Home broken= latin= <p>Body of <em>it</em></p>!"
    );
    assert!(site.warnings.iter().any(|w| w.contains("broken.md:")));
}

#[test]
fn errors_name_the_line_of_the_theme() {
    let error = &ThemeEnv::load(&fixture("bad_theme")).unwrap_err()[0];
    assert!(error.file.ends_with("bad_theme/index.twig"), "{error}");
    assert_eq!(error.line, 2);

    let site = site(&[
        (
            "themes/default/index.twig",
            "<p>\n{# a\n b #}\n{% include 'part.twig' %}",
        ),
        (
            "themes/default/part.twig",
            "\n\n{% for i in 1..2 %}\n{{ '<x>' + 1 }}{% endfor %}",
        ),
        (
            "themes/default/base.twig",
            "{% block a %}{% endblock %}\n{% import 'm.twig' as m %}\n{{ m.go() }}",
        ),
        (
            "themes/default/m.twig",
            "{% macro go() %}\n\n{{ pages }}{% endmacro %}",
        ),
        (
            "themes/default/child.twig",
            "{% extends 'base.twig' %}\n{% block a %}\n\n{{ list ~ 1/0 }}{% endblock %}",
        ),
        (
            "themes/default/only.twig",
            "\n{% include 'part.twig' only %}",
        ),
        (
            "themes/default/macro.twig",
            "{% import 'm.twig' as m %}\n{{ m.go() }}",
        ),
        ("content/child.md", "---\nTemplate: child\n---\n"),
        ("content/only.md", "---\nTemplate: only\n---\n"),
    ]);
    for (url, place) in [
        (
            "/",
            "themes/default/part.twig:4: &quot;&lt;x&gt;&quot; is not a number",
        ),
        ("/child", "themes/default/child.twig:4: division by zero"),
        ("/only", "themes/default/part.twig:4: "),
    ] {
        let page = get(&site, url);
        assert_eq!(page.status, 500);
        assert!(page.body.contains(place), "{url}: {}", page.body);
    }
}

#[test]
fn twig_settings() {
    let load = |theme: &str, config: &str| {
        let root = folder(&[
            ("themes/default/pico-theme.yml", theme),
            (
                "themes/default/index.twig",
                "{{ meta.title }}{{ config.twig_config.autoescape }}{{ config.theme_config.a }}{{ config.theme_config.b }}{{ config.theme_config.meta }}",
            ),
            ("content/index.md", "---\nTitle: <b>\nMy Head: x\n---\n"),
            ("config/config.yml", config),
        ]);
        Site::load(root.path()).map_err(|e| format!("{e:#}"))
    };
    for (theme, config, wanted) in [
        ("api_version: 3", "", "&lt;b&gt;html"),
        (
            "api_version: 3\ntwig_config: {autoescape: false}",
            "",
            "<b>",
        ),
        (
            "api_version: 3\ntwig_config: {autoescape: false}",
            "twig_config: {autoescape: true}",
            "&lt;b&gt;html",
        ),
        (
            "api_version: 3\na: 1\nb: 2",
            "theme_config: {a: 5}",
            "&lt;b&gt;html52",
        ),
    ] {
        let site = load(theme, config).unwrap();
        assert_eq!(get(&site, "/").body, wanted, "{theme} {config}");
        assert_eq!(site.warnings, Vec::<String>::new());
    }
    for (config, part) in [
        (
            "twig_config: {autoescape: js}",
            "autoescape \"js\" is not supported",
        ),
        (
            "twig_config: {charset: latin1}",
            "charset \"latin1\" is not supported",
        ),
    ] {
        let error = load("api_version: 3", config).unwrap_err();
        assert!(error.contains(part), "{error}");
    }
    let warns = |theme: &str, config: &str| load(theme, config).unwrap().warnings.join("\n");
    assert!(warns("api_version: 3", "twig_config: {foo: 1}").contains("\"foo\""));
}

#[test]
fn headers_of_the_theme() {
    let site = site(&[
        (
            "themes/default/pico-theme.yml",
            "api_version: 3\nmeta:\n  My Head: my_head\n  Title: other\n",
        ),
        (
            "themes/default/index.twig",
            "{{ meta.my_head }}|{{ meta.title }}|{{ meta.date_formatted }}|{{ pages.a.meta.my_head is defined ? 1 }}{{ pages.a.date_formatted }}",
        ),
        (
            "config/config.yml",
            "date_format: '%d.%m.%Y %H'\ntimezone: Europe/London",
        ),
        (
            "content/index.md",
            "---\nMy Head: x\nTitle: T\nDate: 2020-07-01T00:00Z\n---\n",
        ),
        ("content/a.md", "---\nDate: 2020-07-02\n---\n"),
    ]);
    assert_eq!(get(&site, "/").body, "x|T|01.07.2020 01|102.07.2020 01");
}

#[test]
fn a_site_can_be_used_from_many_threads() {
    let site = default_site();
    let first = get(&site, "/").body;
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                for _ in 0..20 {
                    assert_eq!(get(&site, "/").body, first);
                }
            });
        }
    });
}

/// `cargo test --release --test render a_large_site -- --nocapture` gives
/// the time.
#[test]
fn a_large_site() {
    let root = folder(&[(
        "themes/default/index.twig",
        include_str!("fixtures/site_basic/themes/default/index.twig"),
    )]);
    for i in 0..1000 {
        let text = format!(
            "---\nTitle: Page {i}\nDate: 2020-01-02\n---\n# Page {i}\n\n{}",
            "Some *text* with [a link](%base_url%?a).\n\n".repeat(20)
        );
        write(root.path(), &format!("content/p{i}.md"), &text);
    }
    let start = Instant::now();
    let site = Site::load(root.path()).unwrap();
    let loaded = start.elapsed();
    let mut times: Vec<_> = (0..50)
        .map(|_| {
            let start = Instant::now();
            let page = get(&site, "/");
            assert_eq!(page.status, 200, "{}", page.body);
            assert_eq!(page.body.matches("<li>").count(), 1000);
            start.elapsed()
        })
        .collect();
    times.sort();
    println!(
        "load {loaded:?}, `/` median {:?}, longest {:?}",
        times[25], times[49]
    );
}

/// Twig tries the values of a map, and an empty list is an error.
#[test]
fn include_takes_maps_and_empty_lists_as_twig_does() {
    let show = |source: &str| {
        let files = [("a", source), ("b", "wrong"), ("c", "right")];
        support::render_at(support::small_site(), "/", &files, true)
    };
    for source in [
        "{% include {b: 'c'} %}",
        "{{ include({b: 'c'}) }}",
        "{% include {b: 'c'} only %}",
        "{% include {b: 'c'} ignore missing %}",
        "{% include {b: 'no', x: 'c'} with {y: 1} %}",
        "{% set m = {b: 'c'} %}{% include m %}",
        "{% set m = {b: 'c'} %}{{ include(m) }}",
        "{% set m = {b: 'c'} %}{% include m only %}",
        "{% include {b: 'c'}|merge({}) %}",
    ] {
        assert_eq!(show(source), "right", "{source}");
    }
    for name in ["[]", "{}", "e", "f"] {
        let set = "{% set e = [] %}{% set f = {} %}";
        for tag in [
            format!("{{% include {name} %}}"),
            format!("{{{{ include({name}) }}}}"),
            format!("{{% include {name} only %}}"),
        ] {
            let got = show(&format!("{set}{tag}"));
            assert!(
                got.starts_with("a:1: `include` got an empty list"),
                "{tag}: {got}"
            );
        }
        for tag in [
            format!("{{% include {name} ignore missing %}}"),
            format!("{{% include {name} ignore missing only %}}"),
            format!("{{{{ include({name}, ignore_missing=true) }}}}"),
        ] {
            assert_eq!(show(&format!("{set}{tag}")), "", "{tag}");
        }
    }
}

/// What Pico 3 has besides.
#[test]
fn names_of_pico_3() {
    let index = "{% for page in ['index', 'sub/a', 'none'] %}[{{ page(page).title }}]{% endfor %}\
        {{ page('none') is null ? 'null' }}{{ page('sub/a').meta.title }}\
        {{ [1, 2]|map(v => v * 2)|join(',') }}{{ {a: 1}|map((v, k) => k ~ v)|json_encode|raw }}\
        {{ pages|map(p => p.id)|join(',') }}|{{ pages|map('id')|join(',') }}{{ content }}\
        {{ 'sub/a'|content }}{{ '%page_id%'|markdown }}";
    let site = site(&[
        ("themes/default/pico-theme.yml", "api_version: 4"),
        ("themes/default/index.twig", index),
        (
            "content/index.md",
            "---\nTitle: Home\n---\n[%page_id%][%page_url%][%page_path%]",
        ),
        (
            "content/sub/a.md",
            "---\nTitle: A\n---\n[%page_id%][%page_url%][%page_path%]",
        ),
    ]);
    assert_eq!(
        get(&site, "/").body,
        "[Home][A][]nullA2,4{\"a\":\"a1\"}index,sub/a|index,sub/a<p>[index][][]</p>\
         <p>[sub/a][sub/a][sub]</p><p>%page_id%</p>"
    );
    assert!(site.warnings.is_empty(), "{:?}", site.warnings);
}
