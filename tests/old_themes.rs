//! Themes made for versions of Pico before 2.1. What is wanted here is what
//! Pico 2.1.4 gives with its plugin PicoDeprecated 2.1.4.

mod support;

use std::fs;

use alola::site::Site;
use alola::theme::ThemeVersion;
use serde_json::json;
use support::{folder, get, shown, site};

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

/// As Pico reads them, but for -1 and those above 3. Pico has no part for
/// these in PicoDeprecated and stops.
#[test]
fn a_theme_has_one_of_four_versions() {
    assert_eq!(
        ThemeVersion::read(None),
        ThemeVersion::read(Some(&json!(0)))
    );
    // Whether it is old, whether it is older than Pico 2.0, and whether there
    // is a warning that it is no version.
    for (yaml, wanted) in [
        ("api_version: 0", (true, true, false)),
        ("api_version: '1'", (true, true, false)),
        ("api_version: 2", (true, false, false)),
        ("api_version: 3", (false, false, false)),
        ("api_version: '3'", (false, false, false)),
        // Pico stops at these two.
        ("api_version: 4", (false, false, false)),
        ("api_version: 99999999999999999999", (false, false, false)),
        ("api_version: ~", (true, true, false)),
        ("a: 1", (true, true, false)),
        ("", (true, true, false)),
        ("api_version: '+3'", (true, true, true)),
        ("api_version: x", (true, true, true)),
        ("api_version: 2.5", (true, true, true)),
        // And at this one.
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

/// The home page of a site whose title is `<b>`, and the warnings.
fn with_autoescape(theme: &str, own: &str, more: &[(&str, &str)]) -> (String, String) {
    let config = format!("twig_config: {{autoescape: {own}}}");
    let files = [
        (THEME, theme),
        (INDEX, "{{ meta.title }}"),
        ("content/index.md", "---\nTitle: <b>\n---\n"),
        ("config/config.yml", &config),
    ];
    let site = site(&[&files, more].concat());
    (get(&site, "/").body, site.warnings.join("\n"))
}

/// PicoDeprecated has code to let it win, but its part for old themes is loaded
/// after the settings, and never hears of them.
#[test]
fn the_sites_own_autoescape_changes_nothing_without_plugins() {
    // Neither of these is for an older version.
    let plugins = [
        ("plugins/PicoDeprecated/PicoDeprecated.php", ""),
        ("plugins/DummyPlugin.php", ""),
    ];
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
            for more in [&[][..], &plugins] {
                let (body, warnings) = with_autoescape(theme, own, more);
                assert_eq!(body, "<b>", "{own}, {theme}");
                let has_warning = warnings.contains("autoescape has no effect, as in Pico");
                assert_eq!(has_warning, warns, "{own}, {theme}: {warnings}");
            }
        }
    }
}

/// A plugin for an older version brings that part in before the settings.
/// Which version it is for can't be told here.
#[test]
fn with_a_plugin_the_sites_own_html_escapes() {
    let plugins = [
        ("plugins/PicoDeprecated/PicoDeprecated.php", ""),
        ("plugins/10-Search/Search.php", ""),
        ("plugins/PicoTags.php", ""),
    ];
    for version in 0..3 {
        let theme = format!("api_version: {version}");
        let (body, warnings) = with_autoescape(&theme, "html", &plugins);
        assert_eq!(body, "&lt;b&gt;", "{version}");
        assert!(
            warnings.contains("Pico only does so if a plugin for an older version"),
            "{warnings}"
        );
        assert!(
            warnings.contains("one of these is: PicoTags, Search"),
            "{warnings}"
        );
        assert!(!warnings.contains("has no effect"), "{warnings}");
        // Pico turns `true` into `html`, and then doesn't know it again.
        for own in ["true", "false", "~"] {
            let (body, warnings) = with_autoescape(&theme, own, &plugins);
            assert_eq!(body, "<b>", "{version} {own}");
            let has_warning = warnings.contains("autoescape has no effect, as in Pico, because");
            assert_eq!(has_warning, own == "true", "{own}: {warnings}");
        }
    }
    // The theme's own option isn't the site's.
    let theme = "api_version: 2\ntwig_config: {autoescape: html}";
    assert_eq!(with_autoescape(theme, "~", &plugins).0, "<b>");
}

/// PicoDeprecated looks at the plugins before the settings switch one off.
#[test]
fn a_plugin_that_is_switched_off_counts_for_this_as_well() {
    let more = [
        ("plugins/PicoTags.php", ""),
        ("config/more.yml", "PicoTags.enabled: false"),
    ];
    let (body, warnings) = with_autoescape("api_version: 1", "html", &more);
    assert_eq!(body, "&lt;b&gt;");
    assert!(warnings.contains("one of these is: PicoTags"), "{warnings}");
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
        (THEME, "meta:\n  My Logo: Logo\n  title: other\n"),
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

/// The key of a header in other letters, which isn't the name of one.
#[test]
fn other_pages_see_such_a_date_only_in_the_meta_data() {
    let site = site(&[
        (THEME, "api_version: 1"),
        (
            INDEX,
            "{% for p in pages %}{{ p.date_formatted }},{{ p.meta.date_formatted }};{% endfor %}",
        ),
        ("content/a.md", "---\nDATE_FORMATTED: soon\n---\n"),
        ("content/b.md", "---\nDate_Formatted: later\n---\n"),
    ]);
    assert_eq!(get(&site, "/").body, ",;,soon;,later;");
    assert_eq!(get(&site, "/a").body, ",;soon,soon;,later;");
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
    let real = shown(&root.path().canonicalize().unwrap());
    let real = real.trim_start_matches("//?/");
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

/// It holds the folders too, whatever name is asked for.
#[test]
fn all_variables_have_the_folders() {
    let index = "{{ _context['base_' ~ 'dir'] ? 1 }}";
    let site = site(&[(THEME, "api_version: 1"), (INDEX, index)]);
    assert_eq!(get(&site, "/").body, "1");
    let [warning] = &site.warnings[..] else {
        panic!("{:?}", site.warnings);
    };
    assert!(warning.contains("base_dir and theme_dir"), "{warning}");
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

/// The settings of a running theme decide for it, not those for the next one.
#[test]
fn an_old_theme_that_is_kept_escapes_as_before() {
    let root = folder(&[
        (THEME, "api_version: 1"),
        (INDEX, "{{ meta.title }}"),
        ("content/index.md", "---\nTitle: <b>\n---\n"),
        ("plugins/PicoTags.php", ""),
        ("themes/b/index.twig", "{{ a matches 'x' }}"),
    ]);
    for (own, wanted) in [("true", "<b>"), ("html", "&lt;b&gt;")] {
        let settings = format!("twig_config: {{autoescape: {own}}}");
        support::write(root.path(), "config/config.yml", &settings);
        let mut site = Site::load(root.path()).unwrap();
        let next = "theme: b\ntwig_config: {autoescape: false}";
        support::write(root.path(), "config/config.yml", next);
        for _ in 0..2 {
            site = site.reload().unwrap();
            assert!(site.keeps_theme());
            assert_eq!(get(&site, "/").body, wanted, "{own}");
        }
    }
}

/// Its settings file may only have got lost.
#[test]
fn a_running_theme_that_becomes_an_old_one_says_that_it_stops_escaping() {
    let stops = |site: &Site| {
        let mut warnings = site.warnings.iter();
        warnings.find(|w| w.contains("no longer escape")).cloned()
    };
    let start = |config: &str| {
        let root = folder(&[
            (INDEX, "{{ meta.title }}"),
            ("content/index.md", "---\nTitle: <b>\n---\n"),
            ("config/config.yml", config),
        ]);
        let site = Site::load(root.path()).unwrap();
        (root, site)
    };
    let (root, site) = start("");
    assert_eq!(get(&site, "/").body, "&lt;b&gt;");
    fs::remove_file(root.path().join(THEME)).unwrap();
    let site = site.reload().unwrap();
    assert_eq!(get(&site, "/").body, "<b>");
    let warning = stops(&site).unwrap();
    for part in ["\"default\"", "was for version 3", "for version 0,"] {
        assert!(warning.contains(part), "no {part} in {warning}");
    }
    // It is no news the next time.
    assert_eq!(stops(&site.reload().unwrap()), None);

    // Nothing changes for a site that didn't escape.
    let off = "twig_config: {autoescape: false}";
    let (root, site) = start(off);
    support::write(root.path(), THEME, "api_version: 2");
    assert_eq!(stops(&site.reload().unwrap()), None);

    // The version isn't the reason if the site or the theme now asks for it.
    for (config, theme) in [(off, ""), ("", off)] {
        let (root, site) = start("");
        support::write(root.path(), "config/config.yml", config);
        support::write(root.path(), THEME, &format!("api_version: 2\n{theme}"));
        let site = site.reload().unwrap();
        assert_eq!(get(&site, "/").body, "<b>");
        assert_eq!(stops(&site), None);
    }
}

/// Pico then takes every theme for one of version 3.
#[test]
fn without_pico_deprecated_no_theme_is_an_old_one() {
    let template = "{{ meta.title }},{{ meta.Foo }},{{ meta.foo }},{{ prev_page is defined ? 1 }},\
                    {{ base_dir ? 1 }},{{ rewrite_url ? 1 }},{{ is_front_page is defined ? 1 }}";
    let files = |config| {
        [
            (THEME, "api_version: 0"),
            (INDEX, template),
            ("content/index.md", "---\nTitle: <b>\nFoo: x\n---\n"),
            ("config/config.yml", config),
        ]
    };
    let (old, new) = ("<b>,x,x,1,1,1,1", "&lt;b&gt;,x,,,,,");
    for (config, wanted) in [
        ("PicoDeprecated.enabled: false", new),
        ("PicoDeprecated: {enabled: false}", new),
        ("PicoDeprecated.enabled: 0", new),
        ("PicoDeprecated.enabled: ~", old),
        (
            "PicoDeprecated.enabled: true\nPicoDeprecated: {enabled: false}",
            old,
        ),
        ("PicoDeprecated.enabled: 'false'", old),
    ] {
        let site = site(&files(config));
        assert_eq!(get(&site, "/").body, wanted, "{config}");
        let warnings = site.warnings.join("\n");
        assert_eq!(warnings.contains("base_dir"), wanted == old, "{warnings}");
        assert!(!warnings.contains("unknown setting"), "{warnings}");
    }

    // There are no `.html` templates either.
    let root = folder(&files("PicoDeprecated.enabled: false"));
    let theme = root.path().join("themes/default");
    fs::rename(theme.join("index.twig"), theme.join("index.html")).unwrap();
    assert!(Site::load(root.path()).is_err());

    let root = folder(&files("PicoDeprecated.enabled: false"));
    let site = Site::load(root.path()).unwrap();
    support::write(root.path(), "config/config.yml", "");
    let warnings = site.reload().unwrap().warnings.join("\n");
    assert!(
        warnings
            .contains("(hint: `PicoDeprecated.enabled: false` in the settings brings that back)"),
        "{warnings}"
    );
}

#[test]
fn version_3_is_unchanged() {
    let template = "{{ meta.title }},{{ meta.Thumbnail }},{{ meta.thumbnail }},{{ prev_page is defined ? 1 }}\
                    {{ base_dir }}{{ theme_dir }}{{ rewrite_url }}{{ is_front_page is defined ? 1 }}";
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
