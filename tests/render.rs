//! Whole sites: from a request to a page.

mod support;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Instant;

use alola::site::{PageRequest, Site};
use alola::theme::ThemeEnv;
use support::{folder, get, render_at, request, site, small_site, write};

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
    assert_eq!(get(&site, "/").body, "Home||<p>Welcome</p>|front");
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
        ("/none", "&lt;b&gt;.twig"),
    ] {
        let page = get(&site, url);
        let wanted = format!("content{url}.md: the theme has no template &quot;{name}&quot;");
        assert_eq!(page.status, 500, "{url}");
        assert!(page.body.contains(&wanted), "{url}: {}", page.body);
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
    assert!(!page.body.contains(site.root.to_str().unwrap()));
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

/// Renders one hostile template from a thread with a small stack.
fn hostile(files: &[(&str, &str)]) -> String {
    hostile_at(small_site(), files)
}

fn hostile_at(site: &'static Site, files: &[(&str, &str)]) -> String {
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
    std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(move || {
            let files: Vec<(&str, &str)> = files
                .iter()
                .map(|(a, b)| (a.as_str(), b.as_str()))
                .collect();
            render_at(site, "/", &files, true)
        })
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn hostile_templates_end_with_an_error() {
    let deep = "nested";
    let work = "too much work";
    let long = "over the limit";
    let rows = [
        ("{% include 'a' %}", deep),
        ("{% include 'a' only %}", "nested"),
        (
            "{% macro m() %}{{ _self.m() }}{% endmacro %}{{ _self.m() }}",
            deep,
        ),
        (
            "{% macro m(a) %}{{ _self.m(a)|upper|trim }}{% endmacro %}{{ _self.m(1) }}",
            deep,
        ),
        ("{% block b %}{{ block('b') }}{% endblock %}", deep),
        ("{% for a in 1..9999999 %}{% endfor %}", long),
        (
            "{% for a in 1..99999 %}{% for b in 1..99999 %}{% endfor %}{% endfor %}",
            work,
        ),
        (
            "{% for a in 1..99999 %}{{ content }}{% for b in pages %}{{ b.content }}{% endfor %}{% endfor %}",
            "",
        ),
        (
            "{% set s = 'aaaaaaaaaaaaaaaa' %}{% for a in 1..99 %}{% set s = s ~ s %}{% endfor %}",
            long,
        ),
        (
            "{% set s = 'a' %}{% for a in 1..99 %}{% set s = s|replace({a: 'aaaaaaaaaaaaaaaaaa'}) %}{% endfor %}",
            long,
        ),
        (
            "{% set s = '&' %}{% for a in 1..99 %}{% set s = (s ~ s)|e %}{% endfor %}",
            long,
        ),
        (
            "{% set s = '\n' %}{% for a in 1..99 %}{% set s = s|nl2br|replace({b: \"\n\"}) %}{% endfor %}",
            work,
        ),
        (
            "{% set s = ['a'] %}{% for a in 1..99 %}{% set s = [s|join('aaaaaaaaaaaaaaaaaa'), s|join('a')] %}{% endfor %}",
            long,
        ),
        (
            "{% set s = ['a'] %}{% for a in 1..99 %}{% set s = s|merge(s) %}{% endfor %}",
            work,
        ),
        (
            "{% set s = 'a' %}{% for a in 1..24 %}{% set s = s ~ s %}{% endfor %}{{ s|split('')|length }}",
            long,
        ),
        (
            "{% set a = [] %}{% for i in 1..99999 %}{% set a = [a] %}{% endfor %}",
            deep,
        ),
        (
            "{% set a = [] %}{% for i in 1..99999 %}{% set a = [a ?? 1] %}{% endfor %}",
            deep,
        ),
        (
            "{% set a = {} %}{% for i in 1..99999 %}{% set a = {b: a} %}{% endfor %}",
            deep,
        ),
        (
            "{% set a = [] %}{% for i in 1..99999 %}{% set a = [t ? a : 1] %}{% endfor %}",
            deep,
        ),
        (
            "{% set a = [] %}{% for i in 1..99999 %}{% set a = [a|default(1)] %}{% endfor %}",
            deep,
        ),
        (
            "{% set a = [] %}{% for i in 1..99999 %}{% set a = [[[a]]] %}{% endfor %}",
            deep,
        ),
        (
            "{% set a = [] %}{% for i in 1..99999 %}{% set a = [a|raw|merge([a])] %}{% endfor %}",
            "",
        ),
        (
            "{% set a = [] %}{% for i in 1..99999 %}{% set a = [a]|batch(1) %}{% endfor %}",
            deep,
        ),
        (
            "{% set a = [1] %}{% for i in 1..200 %}{% set a = [a, a] %}{% endfor %}",
            work,
        ),
        (
            "{% set a = [1] %}{% for i in 1..30 %}{% set a = [a, a] %}{% endfor %}{{ a == [a, a] }}",
            work,
        ),
        (
            "{% set a = [1] %}{% for i in 1..22 %}{% set a = [a, a] %}{% endfor %}{{ a|json_encode }}",
            "",
        ),
        (
            "{% for i in 1..99999 %}{% for j in 1..999 %}{% if (1..50000)|sort is empty %}{% endif %}{% endfor %}{% endfor %}",
            work,
        ),
        (
            "{% for i in 1..99999 %}{{ pages()|length }}{{ pages|sort_by('id')|length }}{% endfor %}",
            "",
        ),
    ];
    let loops = |code: &str| {
        format!(
            "{{% for i in 1..99999 %}}{{% for j in 1..999 %}}{{% if ({code}) is null %}}{{% endif %}}{{% endfor %}}{{% endfor %}}"
        )
    };
    let slow = [
        "'%config.'|markdown",
        "'%config.setting1%'|markdown",
        "'a'|markdown",
        "'a'|markdown(singleLine=true)",
        "pages('', 0, 1000)|length",
        "pages('', n, 1000)|length",
        "'%base_url%/a'|url",
        "'d1/p1'|content|length",
        "0|date('cccccccccccccccccccccccccccc')",
        "(1..99999)[99998]",
    ]
    .map(loops);
    let small = rows.iter().map(|(a, b)| (small_site(), *a, *b));
    let big = slow
        .iter()
        .map(|source| (big_site(), source.as_str(), work));
    for (site, source, part) in small.chain(big) {
        // Not a part of the time.
        big_site();
        let start = Instant::now();
        let got = hostile_at(site, &[("a", source)]);
        let place = got.starts_with("a:");
        let is_error = place && got.contains(part);
        assert!(
            is_error || part.is_empty(),
            "{source}\n{}",
            &got[..got.len().min(300)]
        );
        let limit = if cfg!(debug_assertions) { 120 } else { 15 };
        assert!(
            start.elapsed().as_secs() < limit,
            "{source}: {:?}",
            start.elapsed()
        );
        println!("{:?} {source}", start.elapsed());
    }
    // Includes that go round.
    let got = hostile(&[
        ("a", "{% include 'b' only %}"),
        ("b", "{% include 'a' only %}"),
    ]);
    assert!(got.contains("nested"), "{got}");
    let got = hostile(&[("a", "{% extends 'b' %}"), ("b", "{% extends 'a' %}")]);
    assert!(got.starts_with(['a', 'b']) && got.contains(':'), "{got}");
}

/// A site with many settings and pages.
fn big_site() -> &'static Site {
    static SITE: OnceLock<Site> = OnceLock::new();
    SITE.get_or_init(|| {
        let config: String = (0..10_000)
            .map(|i| format!("setting{i}: value{i}\n"))
            .collect();
        assert!(config.len() > 189 * 1024);
        let mut files = vec![("config/config.yml".to_owned(), config)];
        for i in 0..1000 {
            files.push((format!("content/d{}/p{i}.md", i % 30), "Text".to_owned()));
        }
        let files: Vec<(&str, &str)> = files.iter().map(|(a, b)| (&**a, &**b)).collect();
        site(&files)
    })
}

/// Calls which take long count for more than one step. The number is one of
/// calls which must be too many. Without their charge, each of these loops
/// ends without an error.
#[test]
fn slow_calls_count_for_more() {
    let text = "{% set t = (1..30000)|join('é<') %}";
    let mut wrong = Vec::new();
    for (site, calls, setup, code) in [
        (big_site(), 600, "", "'%config.'|markdown"),
        (big_site(), 99_999, "", "pages('', 0, 1000)|length"),
        (big_site(), 5200, "", "pages('', n, 1000)|length"),
        (small_site(), 99_999, "", "'a'|markdown"),
        (small_site(), 99_999, "", "'a'|markdown(singleLine=true)"),
        (small_site(), 200, text, "t|markdown|length"),
        (small_site(), 200, text, "pages(t)|length"),
        (
            small_site(),
            5000,
            "{% set f = (1..2000)|join('c') %}",
            "0|date(f)|length",
        ),
    ] {
        let source = format!(
            "{setup}{{% for i in 1..{calls} %}}{{% if ({code}) is null %}}{{% endif %}}{{% endfor %}}"
        );
        let start = Instant::now();
        let got = hostile_at(site, &[("a", &source)]);
        println!("{:?} {code}", start.elapsed());
        if !got.contains("too much work") {
            wrong.push(format!("{calls} times {code}: {got}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// What costs one step must not go through a whole list.
#[test]
fn quick_steps_are_quick() {
    for (setup, calls, code) in [
        // A map with the names that a macro has is not written out each time.
        (
            "{% set m = {arguments: (1..99999)|merge([1]), caller: 1, x: 1} %}",
            9000,
            "m is iterable",
        ),
        ("{% set r = 1..99999 %}", 30_000, "r[99998] == 99999"),
        ("{% set r = 1..99999 %}", 1, "r == r"),
    ] {
        let start = Instant::now();
        let loops =
            format!("{{% for i in 1..{calls} %}}{{% if {code} %}}{{% endif %}}{{% endfor %}}");
        let got = hostile(&[("a", &format!("{setup}{loops}{{{{ {code} }}}}"))]);
        assert_eq!(got, "1", "{code}");
        let limit = if cfg!(debug_assertions) { 60 } else { 5 };
        println!("{:?} {code}", start.elapsed());
        assert!(
            start.elapsed().as_secs() < limit,
            "{code}: {:?}",
            start.elapsed()
        );
    }
}

/// Ordinary themes stay well inside the limits.
#[test]
fn ordinary_nesting_is_fine() {
    let macros = "{% macro menu(n) %}{% if n > 0 %}<ul>{{ _self.menu(n - 1) }}</ul>{% endif %}{% endmacro %}{{ _self.menu(20) }}";
    assert_eq!(hostile(&[("a", macros)]).matches("<ul>").count(), 20);
    let files = [
        ("a", "{% include 'b' %}"),
        ("b", "{% include 'c' %}"),
        ("c", "{% include 'd' only %}"),
        ("d", "{% include 'e' only %}"),
        ("e", "{% include 'f' %}"),
        ("f", "end"),
    ];
    assert_eq!(hostile(&files), "end");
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
