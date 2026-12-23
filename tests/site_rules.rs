//! What stops a site from loading, what stops one page, and what doesn't
//! stop anything.

mod support;

use alola::site::{PageRequest, Site};
use alola::theme::ThemeEnv;
use support::{folder, get, request, site, write};

fn load_error(files: &[(&str, &str)]) -> String {
    let root = folder(files);
    match Site::load(root.path()) {
        Ok(_) => "it loaded".into(),
        Err(e) => format!("{e:#}"),
    }
}

#[cfg(unix)]
#[test]
fn settings_may_not_be_links_to_outside() {
    use std::os::unix::fs::symlink;
    let make = |link: &str, target: &str| {
        let root = folder(&[
            ("outside/a.yml", "api_version: 3\nsite_title: SECRET"),
            ("config/real.yml", "site_title: Real"),
            ("themes/default/own.yml", "api_version: 3\nmine: 5"),
        ]);
        let link = root.path().join(link);
        let _ = std::fs::remove_file(&link);
        let target = match target.strip_prefix("ROOT/") {
            Some(path) => root.path().join(path),
            None => target.into(),
        };
        symlink(target, link).unwrap();
        root
    };
    for (link, target) in [
        ("themes/default/pico-theme.yml", "ROOT/outside/a.yml"),
        ("themes/default/pico-theme.yml", "../../outside/a.yml"),
        ("themes/default/pico-theme.yml", "../../config/real.yml"),
        ("config/config.yml", "ROOT/outside/a.yml"),
        ("config/zz.yml", "../outside/a.yml"),
        ("config/zz.yml", "nowhere.yml"),
    ] {
        let root = make(link, target);
        let error = match Site::load(root.path()) {
            Ok(_) => "it loaded".into(),
            Err(e) => format!("{e:#}"),
        };
        assert!(error.contains(link), "{link} to {target}: {error}");
        assert!(!error.contains("SECRET"), "{error}");
    }
    // A link which stays inside is fine.
    for (link, target) in [
        ("themes/default/pico-theme.yml", "own.yml"),
        ("config/config.yml", "real.yml"),
    ] {
        let root = make(link, target);
        Site::load(root.path()).unwrap_or_else(|e| panic!("{link} to {target}: {e:#}"));
    }

    // The whole folder.
    let root = folder(&[("site/themes/default/index.twig", "x")]);
    write(
        root.path(),
        "site/themes/default/pico-theme.yml",
        "api_version: 3",
    );
    write(root.path(), "outside/config.yml", "site_title: SECRET");
    symlink(root.path().join("outside"), root.path().join("site/config")).unwrap();
    let error = Site::load(&root.path().join("site")).map(drop).unwrap_err();
    assert!(format!("{error:#}").contains("config"), "{error:#}");
}

const BAD: &str = "<p>\n{% if a matches 'b' %}{% endif %}";

#[test]
fn a_bad_template_only_stops_the_pages_which_use_it() {
    let site = site(&[
        ("themes/default/bad.twig", BAD),
        ("themes/default/in/open.twig", "\n\n{% for a in b %}"),
        ("themes/default/include.twig", "{% include 'bad.twig' %}"),
        (
            "themes/default/missing.twig",
            "{% include 'bad.twig' ignore missing %}",
        ),
        ("themes/default/only.twig", "{% include 'bad.twig' only %}"),
        (
            "themes/default/list.twig",
            "{% include ['none', 'bad.twig'] %}",
        ),
        ("themes/default/extends.twig", "{% extends 'bad.twig' %}"),
        (
            "themes/default/import.twig",
            "{% import 'bad.twig' as m %}never called",
        ),
        (
            "themes/default/from.twig",
            "{% from 'bad.twig' import m %}never called",
        ),
        ("themes/default/deep.twig", "{% include 'in/open.twig' %}"),
        ("content/bad.md", "---\nTemplate: bad\n---\n"),
        ("content/include.md", "---\nTemplate: include\n---\n"),
        ("content/missing.md", "---\nTemplate: missing\n---\n"),
        ("content/only.md", "---\nTemplate: only\n---\n"),
        ("content/list.md", "---\nTemplate: list\n---\n"),
        ("content/extends.md", "---\nTemplate: extends\n---\n"),
        ("content/import.md", "---\nTemplate: import\n---\n"),
        ("content/from.md", "---\nTemplate: from\n---\n"),
        ("content/deep.md", "---\nTemplate: deep\n---\n"),
    ]);
    assert_eq!(get(&site, "/").body, "<p>Welcome</p>");
    let warned = |parts: &[&str]| {
        let has_all = |w: &&String| parts.iter().all(|part| w.contains(part));
        site.warnings.iter().filter(has_all).count()
    };
    assert_eq!(
        warned(&["themes/default/bad.twig:2:", "matches", "hint: "]),
        1,
        "{:?}",
        site.warnings
    );
    assert_eq!(warned(&["in/open.twig:3:", "hint: "]), 1);
    assert_eq!(site.warnings.len(), 2, "{:?}", site.warnings);

    for url in [
        "/bad", "/include", "/missing", "/only", "/list", "/extends", "/import", "/from",
    ] {
        let page = get(&site, url);
        assert_eq!(page.status, 500, "{url}: {}", page.body);
        assert!(
            page.body.contains("themes/default/bad.twig:2: "),
            "{url}: {}",
            page.body
        );
        assert!(page.body.contains("matches"), "{url}: {}", page.body);
    }
    let page = get(&site, "/deep");
    assert!(
        page.body.contains("themes/default/in/open.twig:3: "),
        "{}",
        page.body
    );
}

#[test]
fn a_template_which_cannot_be_read_only_stops_its_pages() {
    let root = folder(&[("content/latin.md", "---\nTemplate: latin\n---\n")]);
    std::fs::write(root.path().join("themes/default/latin.twig"), b"a\n\xe9").unwrap();
    let site = Site::load(root.path()).unwrap_or_else(|e| panic!("{e:#}"));
    assert_eq!(get(&site, "/").status, 200);
    let page = get(&site, "/latin");
    assert_eq!(page.status, 500);
    assert!(
        page.body
            .contains("latin.twig:2: the text is not valid UTF-8"),
        "{}",
        page.body
    );
    assert!(site.warnings.iter().any(|w| w.contains("latin.twig:2:")));
}

/// For a command which checks a theme.
#[test]
fn a_strict_load_gives_every_error() {
    let root = folder(&[
        ("themes/default/a.twig", BAD),
        ("themes/default/b.twig", "{% for a in b %}"),
    ]);
    let theme = root.path().join("themes/default");
    let errors = ThemeEnv::load(&theme).unwrap_err();
    let places: Vec<String> = errors
        .iter()
        .map(|e| format!("{}:{}", e.file.rsplit('/').next().unwrap(), e.line))
        .collect();
    assert_eq!(places, ["a.twig:2", "b.twig:1"]);
}

#[test]
fn a_theme_without_templates_is_refused() {
    let root = folder(&[]);
    std::fs::remove_file(root.path().join("themes/default/index.twig")).unwrap();
    let error = format!("{:#}", Site::load(root.path()).map(drop).unwrap_err());
    assert!(
        error.contains("\"default\"") && error.contains("no templates"),
        "{error}"
    );
}

#[test]
fn theme_settings_can_be_a_list() {
    let site = site(&[
        ("config/config.yml", "theme_config: [a, b]"),
        (
            "themes/default/pico-theme.yml",
            "api_version: 3\nwide: 1\n0: no\n2: c",
        ),
        (
            "themes/default/index.twig",
            "{{ config.theme_config|json_encode|raw }}",
        ),
    ]);
    assert_eq!(
        get(&site, "/").body,
        "{\"0\":\"a\",\"1\":\"b\",\"wide\":1,\"2\":\"c\"}"
    );
}

#[test]
fn a_first_parameter_called_0_is_empty_to_pico() {
    let site = site(&[("content/a.md", "A"), ("content/b.md", "B")]);
    // It then takes the whole query as the name.
    assert_eq!(get(&site, "/?0&b").status, 404);
    assert_eq!(get(&site, "/a?0&b").status, 404);
    assert_eq!(get(&site, "/a?0&x=1").body, "<p>A</p>");
    assert_eq!(get(&site, "/a?0").body, "<p>A</p>");
}

#[test]
fn the_reason_for_a_500_is_given_as_plain_text() {
    let site = site(&[
        ("themes/default/bad.twig", "\n{{ '<x>' + 1 }}"),
        ("content/a.md", "---\nTemplate: bad\n---\n"),
        ("content/b.md", "---\nx: [1\n---\n"),
    ]);
    assert_eq!(get(&site, "/").error, None);
    assert_eq!(get(&site, "/none").error, None);
    assert_eq!(
        get(&site, "/a").error.as_deref(),
        Some("themes/default/bad.twig:2: \"<x>\" is not a number")
    );
    let error = get(&site, "/b").error.unwrap_or_default();
    assert!(error.starts_with("content/b.md:"), "{error}");
}

#[test]
fn strict_variables_stop_the_load() {
    let theme = |yaml| ("themes/default/pico-theme.yml", yaml);
    let config = |yaml| ("config/config.yml", yaml);
    let strict = "api_version: 3\ntwig_config: {strict_variables: true}";
    for files in [
        vec![config("twig_config: {strict_variables: true}")],
        vec![theme(strict)],
        vec![theme(strict), config("twig_config: {strict_variables: 1}")],
    ] {
        let error = load_error(&files);
        assert!(error.contains("strict_variables"), "{files:?}: {error}");
    }
    assert_eq!(
        load_error(&[
            theme(strict),
            config("twig_config: {strict_variables: false}")
        ]),
        "it loaded"
    );
}

/// What a visitor sends may give an odd page, but never an error.
#[test]
fn no_visitor_can_break_a_working_page() {
    let site = site(&[(
        "themes/default/index.twig",
        "{% for name in ['a', 'b', 'none'] %}\
         {{ url_param(name, 'int', 1, 'none') }}{{ url_param(name, 'int', {min_range: 1, max_range: 9}) }}\
         {{ url_param(name, 'float', {min_range: 0.5}) }}{{ url_param(name, 'bool', n, 'null_on_failure') }}\
         {{ url_param(name, 'string') }}{{ url_param(name, 'special_chars') }}{{ url_param(name, 'unsafe_raw') }}\
         {{ url_param(name, 'number_int') }}{{ url_param(name) }}{{ form_param(name, 'string') }}\
         {% endfor %}{{ base_url }}{{ 'x'|link({q: url_param('a', 'unsafe_raw')}) }}{{ current_page.url }}\
         {{ content }}{% for p in pages %}{{ p.url }}{% endfor %}{{ pages[url_param('a', 'unsafe_raw')].title }}",
    )]);
    let long = "9".repeat(5000);
    let odd = [
        "",
        "0",
        "-0",
        "1e999",
        "-1e999",
        "nan",
        "9223372036854775808",
        &long,
        "%00",
        "%FF%FE",
        "%3C",
        "%3C?",
        "%3C?php%20(%22",
        "%3C?xml%20?%3E",
        "%3C!--",
        "%3C!doctype",
        "%26%23",
        "%F0%9F%90%8D",
        "%C3%A9%26",
        "[",
        "]",
        "[]",
        "%25config.x%25",
        "+",
        "a=b=c",
        "%",
        "%%%",
        "..%2F..",
    ];
    for text in odd {
        for (path, query) in [
            ("/", format!("a={text}&b={text}")),
            ("/", format!("a[]={text}&b[{text}")),
            ("/", format!("{text}={text}")),
            ("/", format!("{text}&{text}")),
            (text, "x=1".into()),
            (&*format!("/{text}/{text}"), String::new()),
        ] {
            let mut req: PageRequest = request("/");
            req.path = path.into();
            req.query = Some(query.clone());
            req.host = text.into();
            let page = site.handle(&req);
            assert!(
                [200, 404].contains(&page.status),
                "{path:.60} {query:.60}: {}",
                page.body
            );
        }
    }
}

/// Makes the file `name` this many bytes long, without writing them.
fn stretch(root: &std::path::Path, name: &str, length: u64) {
    let file = std::fs::File::options()
        .write(true)
        .open(root.join(name))
        .unwrap();
    file.set_len(length).unwrap();
}

#[test]
fn a_page_file_over_4_mib_is_an_error_on_that_page() {
    const LIMIT: u64 = 4 * 1024 * 1024;
    // Windows wants room for all of it on the disk.
    const HUGE: u64 = if cfg!(windows) { 1 << 30 } else { 200 << 30 };
    let huge = HUGE.to_string();
    let root = folder(&[
        (
            "themes/default/index.twig",
            "{{ content }}{% for p in pages %}[{{ p.id }}]{% endfor %}",
        ),
        ("themes/default/other.twig", "{{ 'big'|content }}"),
        ("content/other.md", "---\nTemplate: other\n---\n"),
        ("content/big.md", "a"),
        ("content/huge.md", "a"),
        ("content/full.md", "a"),
        ("content/sub/404.md", "a"),
    ]);
    stretch(root.path(), "content/big.md", LIMIT + 1);
    // Reading this one would use up the memory.
    stretch(root.path(), "content/huge.md", HUGE);
    stretch(root.path(), "content/sub/404.md", LIMIT + 1);
    stretch(root.path(), "content/full.md", LIMIT);
    let site = Site::load(root.path()).unwrap_or_else(|e| panic!("{e:#}"));

    let home = get(&site, "/");
    assert_eq!(home.status, 200);
    let all = "[index][big][full][huge][other]";
    assert_eq!(home.body, format!("<p>Welcome</p>{all}"));
    let full = site.pages.iter().find(|page| page.id == "full").unwrap();
    assert!(full.error.is_none(), "{:?}", full.error);

    for (url, file, size) in [
        ("/big", "content/big.md", "4194305"),
        ("/huge", "content/huge.md", &*huge),
        ("/sub/none", "content/sub/404.md", "4194305"),
        // The `content` filter.
        ("/other", "content/big.md", "4194305"),
    ] {
        let page = get(&site, url);
        let error = page.error.unwrap_or_default();
        assert_eq!(page.status, 500, "{url}: {error}");
        for part in [file, size, "4 MiB"] {
            assert!(error.contains(part), "{url}: no {part} in {error}");
        }
        assert!(page.body.contains("4 MiB"), "{url}");
        let warned = |w: &String| w.contains(file) && w.contains(size);
        assert!(site.warnings.iter().any(warned), "{:?}", site.warnings);
    }
}

#[test]
fn a_folder_without_a_site_says_how_to_make_one() {
    let root = tempfile::tempdir().unwrap();
    let error = format!("{:#}", Site::load(root.path()).unwrap_err());
    assert!(
        error.contains("has no site (hint: `alola new FOLDER` makes one"),
        "{error}"
    );
    write(root.path(), "content/index.md", "x");
    let error = format!("{:#}", Site::load(root.path()).unwrap_err());
    assert!(error.contains("setting \"theme\""), "{error}");
}

#[test]
fn a_template_that_is_not_there_is_named_at_the_start() {
    let page = "---\nTemplate: blog\n---\n";
    let site = site(&[("content/a.md", page), ("content/b.md", page)]);
    let warnings = site.warnings.join("\n");
    assert!(
        warnings.contains("the theme has no template \"blog.twig\", so these pages show an error: content/a.md, content/b.md"),
        "{warnings}"
    );
}

#[test]
fn a_function_for_map_is_named() {
    let site = site(&[(
        "themes/default/index.twig",
        "\n{{ [1]|map(x => x + 1)|join }}{{ pages|map('title')|join }}",
    )]);
    assert!(get(&site, "/").body.starts_with("\n1"));
    let warnings = site.warnings.join("\n");
    assert!(
        warnings.contains("index.twig:2: `map` gives the list back as it is"),
        "{warnings}"
    );
    assert_eq!(
        warnings.matches("gives the list back").count(),
        1,
        "{warnings}"
    );
}
