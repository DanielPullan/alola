//! Themes made for versions of Pico before 2.1. What is wanted here is what
//! Pico 2.1.4 gives with its plugin PicoDeprecated 2.1.4.

mod support;

use std::fs;

use alola::site::Site;
use alola::theme::ThemeVersion;
use serde_json::json;
use support::{folder, get, site};

const THEME: &str = "themes/default/pico-theme.yml";
const INDEX: &str = "themes/default/index.twig";

/// The home page of a site with this version, template and front matter.
fn home(version: i64, template: &str, front_matter: &str) -> String {
    let site = site(&[
        (THEME, &format!("api_version: {version}")),
        (INDEX, template),
        ("content/index.md", &format!("---\n{front_matter}\n---\n")),
    ]);
    get(&site, "/").body
}

#[test]
fn a_theme_without_a_file_is_version_0_and_works() {
    let root = folder(&[(
        INDEX,
        "{{ meta.logo }}{{ content }}{{ is_front_page ? 'front' }}",
    )]);
    fs::remove_file(root.path().join(THEME)).unwrap();
    let site = Site::load(root.path()).unwrap();
    assert_eq!(get(&site, "/").body, "<p>Welcome</p>front");
    assert_eq!(site.warnings, Vec::<String>::new());
}

#[test]
fn versions_are_read_as_in_pico() {
    assert_eq!(
        ThemeVersion::read(None),
        ThemeVersion::read(Some(&json!(0)))
    );
    // Whether it is old, whether it is older than Pico 2.0, and whether there
    // is a warning as it can't be read.
    for (yaml, wanted) in [
        ("api_version: 0", (true, true, false)),
        ("api_version: '1'", (true, true, false)),
        ("api_version: 2", (true, false, false)),
        ("api_version: 3", (false, false, false)),
        ("api_version: '3'", (false, false, false)),
        ("api_version: 4", (false, false, false)),
        ("api_version: 99999999999999999999", (false, false, false)),
        ("api_version: ~", (true, true, false)),
        ("a: 1", (true, true, false)),
        ("", (true, true, false)),
        ("api_version: '+3'", (true, true, true)),
        ("api_version: x", (true, true, true)),
        ("api_version: 2.5", (true, true, true)),
        ("api_version: -1", (true, true, true)),
        ("api_version: [3]", (true, true, true)),
    ] {
        let site = site(&[
            (THEME, yaml),
            (
                INDEX,
                "{{ prev_page is defined ? 1 }},{{ rewrite_url ? 1 }}",
            ),
        ]);
        let body = get(&site, "/").body;
        let (old, older) = body.split_once(',').unwrap();
        let warnings = site.warnings.join("\n");
        let warns = warnings.contains("pico-theme.yml: api_version isn't a version number");
        assert_eq!(
            (old == "1", older == "1", warns),
            wanted,
            "{yaml}: {warnings}"
        );
        assert!(warns || warnings.is_empty(), "{yaml}: {warnings}");
    }
}

#[test]
fn versions_1_and_2_differ_as_in_pico() {
    let template = "{{ meta.Thumbnail }},{{ meta.thumbnail }},{{ meta.title }},\
                    {{ rewrite_url ? 1 }},{{ is_front_page ? 1 }},{{ base_dir ? 1 }}";
    for (version, wanted) in [
        (0, "a.jpg,a.jpg,T,1,1,1"),
        (1, "a.jpg,a.jpg,T,1,1,1"),
        (2, "a.jpg,,,,,1"),
    ] {
        let got = home(version, template, "Thumbnail: a.jpg\nTITLE: T");
        assert_eq!(got, wanted, "{version}");
    }
}

#[test]
fn old_themes_do_not_escape() {
    let template =
        "{{ meta.title }}{{ meta.title|e }}{% autoescape %}{{ meta.title }}{% endautoescape %}";
    for (version, wanted) in [
        (0, "<b>&lt;b&gt;&lt;b&gt;"),
        (1, "<b>&lt;b&gt;&lt;b&gt;"),
        (2, "<b>&lt;b&gt;&lt;b&gt;"),
        (3, "&lt;b&gt;&lt;b&gt;&lt;b&gt;"),
    ] {
        assert_eq!(home(version, template, "Title: <b>"), wanted, "{version}");
    }
}

/// PicoDeprecated has code to let it win, but that only runs if a plugin for an
/// older version of Pico is there. Otherwise its part for old themes is loaded
/// after the settings, and never hears of them.
#[test]
fn the_sites_own_autoescape_changes_nothing() {
    for (own, warns) in [
        ("html", true),
        ("true", true),
        ("js", true),
        ("false", false),
    ] {
        for theme in [
            "api_version: 2",
            "api_version: 0\ntwig_config: {autoescape: html}",
        ] {
            let site = site(&[
                (THEME, theme),
                (INDEX, "{{ meta.title }}"),
                ("content/index.md", "---\nTitle: <b>\n---\n"),
                (
                    "config/config.yml",
                    &format!("twig_config: {{autoescape: {own}}}"),
                ),
            ]);
            assert_eq!(get(&site, "/").body, "<b>", "{own}, {theme}");
            let warnings = site.warnings.join("\n");
            let has_warning = warnings.contains("autoescape has no effect");
            assert_eq!(has_warning, warns, "{own}, {theme}: {warnings}");
        }
    }
}

#[test]
fn names_are_lower_case_as_well() {
    let meta = "{% for name, value in meta %}{% if value is not same as('') %}\
                {{ name }}={{ value }};{% endif %}{% endfor %}";
    for (front_matter, wanted) in [
        ("Thumbnail: a.jpg", "Thumbnail=a.jpg;thumbnail=a.jpg;"),
        // The name in lower case keeps its own value, wherever it is.
        ("Thumbnail: A\nthumbnail: b", "Thumbnail=A;thumbnail=b;"),
        ("thumbnail: b\nThumbnail: A", "thumbnail=b;Thumbnail=A;"),
        ("Thumbnail: A\nthumbnail: 0", "Thumbnail=A;thumbnail=0;"),
        ("Thumbnail: A\nthumbnail: ''", "Thumbnail=A;thumbnail=A;"),
        ("Thumbnail: A\nthumbnail: ~", "Thumbnail=A;thumbnail=A;"),
        // Of two others the first counts, but an empty one doesn't.
        (
            "THUMBNAIL: B\nThumbnail: A",
            "THUMBNAIL=B;Thumbnail=A;thumbnail=B;",
        ),
        ("Thumbnail: ''\nTHUMBNAIL: B", "THUMBNAIL=B;thumbnail=B;"),
        ("My Key: 1", "My Key=1;my key=1;"),
        // Only the letters A to Z change.
        ("ÉTÉ: 1", "ÉTÉ=1;ÉtÉ=1;"),
        ("0: x\n1: y\nX: z", "0=x;1=y;X=z;x=z;"),
        // Registered headers.
        ("TITLE: x", "TITLE=x;title=x;"),
        ("TITLE: x\nTitle: y", "TITLE=x;title=y;"),
        ("TITLE: x\nTitle: ''", "TITLE=x;title=x;"),
        ("TITLE: x\ntItLe: y", "TITLE=x;tItLe=y;title=x;"),
        ("TITLE: ''\ntItLe: y", "tItLe=y;title=y;"),
        (
            "FORMATTED DATE: soon",
            "FORMATTED DATE=soon;date_formatted=soon;",
        ),
        // Pico works out the time before this.
        ("DATE: 2020-01-02", "DATE=1577923200;date=1577923200;"),
    ] {
        assert_eq!(home(0, meta, front_matter), wanted, "{front_matter}");
    }
    let first = "{{ meta.A.Bee }}{{ meta.a.Bee }}{{ meta.a.bee }}";
    assert_eq!(home(0, first, "A: {Bee: 1}"), "11");
}

/// Of two headers which only differ in their letters, the last one counts.
#[test]
fn headers_of_the_theme_match_in_any_letters() {
    let site = site(&[
        (THEME, "meta: {My Logo: Logo, title: other}"),
        (
            INDEX,
            "{{ meta.Logo }},{{ meta.logo }},{{ meta.other }},{{ meta.title }}",
        ),
        (
            "content/index.md",
            "---\nMY LOGO: m\nTITLE: t\nLOGO: q\n---\n",
        ),
    ]);
    assert_eq!(get(&site, "/").body, "m,q,t,");
}

/// A page whose header has other letters, as others see it.
#[test]
fn other_pages_see_such_a_title_only_in_the_meta_data() {
    let files = [
        (THEME, "api_version: 1"),
        (
            INDEX,
            "{% for p in pages %}{{ p.id }}:{{ p.title }},{{ p.meta.title }},\
             {{ p.hidden ? 1 }},{{ p.meta.hidden ? 1 }};{% endfor %}",
        ),
        ("content/index.md", "---\nTitle: H\n---\n"),
        ("content/z.md", "---\nx: 1\nHIDDEN: true\nTITLE: A\n---\n"),
    ];
    let site = site(&files);
    assert_eq!(get(&site, "/").body, "index:H,H,,;z:,A,,1;");
    assert_eq!(get(&site, "/z").body, "index:H,H,,;z:A,A,1,1;");
    // Pico hides it from the order of the pages only while it is shown.
    let warnings = site.warnings.join("\n");
    assert!(warnings.contains("z.md:3: "), "{warnings}");
    assert!(warnings.contains("\"HIDDEN\" only counts"), "{warnings}");
}

#[test]
fn the_order_of_pages_sees_the_lower_names() {
    for (version, wanted) in [(0, "b c a index "), (2, "c index a b ")] {
        let site = site(&[
            (THEME, &format!("api_version: {version}")),
            (INDEX, "{% for p in pages %}{{ p.id }} {% endfor %}"),
            (
                "config/config.yml",
                "pages_order_by: meta\npages_order_by_meta: rank",
            ),
            ("content/a.md", "---\nRANK: 3\n---\n"),
            ("content/b.md", "---\nRank: 1\n---\n"),
            ("content/c.md", "---\nrank: 2\n---\n"),
        ]);
        assert_eq!(get(&site, "/").body, wanted, "{version}");
    }
}

#[test]
fn a_page_with_bad_front_matter_has_its_error_under_both_names() {
    let site = site(&[
        (THEME, "api_version: 1"),
        (
            INDEX,
            "{{ pages.a.meta.YAML_ParseError ? 1 }}{{ pages.a.meta.yaml_parseerror ? 1 }}",
        ),
        ("content/a.md", "---\na: [\n---\n"),
    ]);
    assert_eq!(get(&site, "/").body, "11");
}

#[test]
fn placeholders_see_the_lower_names() {
    let text =
        "---\nThumbnail: a.jpg\nTITLE: T\n---\n%meta.thumbnail% %meta.title% %meta.Thumbnail%";
    for (version, wanted) in [
        (0, "<p>a.jpg T a.jpg</p>"),
        (1, "<p>a.jpg T a.jpg</p>"),
        (2, "<p>%meta.thumbnail%  a.jpg</p>"),
    ] {
        let site = site(&[
            (THEME, &format!("api_version: {version}")),
            ("content/index.md", text),
        ]);
        assert_eq!(get(&site, "/").body, wanted, "{version}");
    }
}

#[test]
fn a_template_can_be_named_in_any_letters() {
    let files = [
        ("themes/default/post.twig", "post"),
        (INDEX, "index"),
        ("content/index.md", "---\nTEMPLATE: post\n---\n"),
    ];
    for (theme, wanted) in [("api_version: 1", "post"), ("api_version: 2", "index")] {
        let site = site(&[&files[..], &[(THEME, theme)]].concat());
        assert_eq!(get(&site, "/").body, wanted, "{theme}");
    }
}

#[test]
fn old_variables_are_there() {
    let root = folder(&[
        (THEME, "api_version: 2"),
        (
            INDEX,
            "{{ prev_page.id }},{{ previous_page.id }},{{ base_dir }},{{ theme_dir }}",
        ),
        ("themes/default/other.twig", "{{ base_dir }}"),
        ("content/a.md", "a"),
    ]);
    let real = root.path().canonicalize().unwrap();
    let real = real.display();
    let site = Site::load(root.path()).unwrap();
    let wanted = |previous: &str| format!("{previous},{real},{real}/themes/default");
    assert_eq!(get(&site, "/").body, wanted(","));
    assert_eq!(get(&site, "/a").body, wanted("index,index"));
    // One warning, however many templates use them.
    let [warning] = &site.warnings[..] else {
        panic!("{:?}", site.warnings);
    };
    for part in ["themes/default/index.twig", "base_dir or theme_dir"] {
        assert!(warning.contains(part), "{warning}");
    }
}

#[test]
fn the_front_page_of_an_old_theme() {
    let theme = "{{ is_front_page ? 'front' : 'not' }}";
    let files = [
        (THEME, "api_version: 1"),
        (INDEX, theme),
        ("content/sub/index.md", "a"),
    ];
    let with = site(&files);
    for (url, wanted) in [
        ("/", "front"),
        ("/index", "front"),
        ("/?index", "front"),
        ("/sub", "not"),
        ("/nope", "not"),
        ("/?nope", "not"),
    ] {
        assert_eq!(get(&with, url).body, wanted, "{url}");
    }
    // Without a home page there is a 404, and it still is the front page.
    let root = folder(&files);
    fs::remove_file(root.path().join("content/index.md")).unwrap();
    let without = Site::load(root.path()).unwrap();
    for (url, wanted) in [("/", "front"), ("/index", "front"), ("/nope", "not")] {
        let page = get(&without, url);
        assert_eq!((page.status, &*page.body), (404, wanted), "{url}");
    }
}

#[test]
fn rewrite_url_is_the_sites_own_setting() {
    for (config, wanted) in [("", "yes"), ("rewrite_url: false", "no")] {
        let site = site(&[
            (THEME, "api_version: 1"),
            (INDEX, "{{ rewrite_url ? 'yes' : 'no' }}"),
            ("config/config.yml", config),
        ]);
        assert_eq!(get(&site, "/").body, wanted, "{config}");
    }
}

/// Someone may be halfway through copying the new theme.
#[test]
fn an_old_theme_that_is_kept_stays_an_old_one() {
    let root = folder(&[
        (THEME, "api_version: 1"),
        (INDEX, "{{ meta.title }}{{ meta.logo }}"),
        ("content/index.md", "---\nTitle: <b>\nLogo: l\n---\n"),
    ]);
    let site = Site::load(root.path()).unwrap();
    assert_eq!(get(&site, "/").body, "<b>l");
    support::write(root.path(), THEME, "api_version: 3");
    support::write(root.path(), INDEX, "{{ a matches 'x' }}");
    let site = site.reload().unwrap();
    assert!(site.keeps_theme());
    assert_eq!(get(&site, "/").body, "<b>l");
    support::write(root.path(), INDEX, "{{ meta.title }}{{ meta.logo }}");
    let site = site.reload().unwrap();
    assert_eq!(get(&site, "/").body, "&lt;b&gt;");
}

#[test]
fn version_3_is_unchanged() {
    let template = "{{ meta.title }},{{ meta.Thumbnail }},{{ meta.thumbnail }},{{ prev_page is defined ? 1 }}\
                    {{ base_dir }}{{ theme_dir }}{{ rewrite_url }}";
    let site = site(&[
        (INDEX, template),
        (
            "content/index.md",
            "---\nTitle: <b>\nTHUMBNAIL: a\nThumbnail: b\n---\n",
        ),
        ("content/a.md", "---\nHIDDEN: true\n---\n"),
    ]);
    assert_eq!(get(&site, "/").body, "&lt;b&gt;,b,,");
    assert_eq!(site.warnings, Vec::<String>::new());
}
