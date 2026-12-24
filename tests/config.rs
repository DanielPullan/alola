mod support;

use std::path::{Path, PathBuf};

use alola::config::Config;
use serde_json::json;
use support::shown;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/config")
        .join(name)
}

fn load(name: &str) -> (Config, Vec<String>) {
    Config::load(&fixture(name)).unwrap()
}

#[test]
fn defaults_when_no_config_dir() {
    let (c, w) = load("empty");
    assert_eq!(c.site_title, "Pico");
    assert_eq!(c.base_url, None);
    assert_eq!(c.rewrite_url, None);
    assert_eq!(c.theme, "default");
    assert_eq!(c.content_ext, ".md");
    assert_eq!(c.pages_order_by, "alpha");
    assert_eq!(c.pages_order_by_meta.as_deref(), Some("author"));
    assert_eq!(c.pages_order, "asc");
    assert_eq!(c.date_format, "%D %T");
    assert_eq!(c.content_dir, fixture("empty").join("content"));
    assert!(w.is_empty(), "{w:?}");
}

#[test]
fn defaults_are_visible_in_raw() {
    let (c, _) = load("empty");
    assert_eq!(c.raw["site_title"], "Pico");
    assert_eq!(c.raw["theme"], "default");
    assert_eq!(c.raw["base_url"], json!(null));
    assert_eq!(
        c.raw["content_config"],
        json!({"extra": true, "breaks": false, "escape": false, "auto_urls": true})
    );
    let dir = |d: &str| format!("{}/", shown(&fixture("empty").join(d)));
    assert_eq!(c.raw["content_dir"], dir("content"));
    assert_eq!(c.raw["assets_dir"], dir("assets"));
}

#[test]
fn first_file_to_set_a_key_wins() {
    // config.yml says A, b.yml says B, zz.yml says Z.
    let (c, _) = load("merge");
    assert_eq!(c.site_title, "A");
    assert_eq!(c.raw["only_in_zz"], "found");
    // Maps are not deep-merged.
    assert_eq!(c.raw["theme_config"], json!({"widescreen": true}));
}

#[test]
fn partial_content_config_keeps_other_defaults() {
    let (c, _) = load("content_config");
    assert_eq!(c.raw["content_config"]["breaks"], true);
    assert_eq!(c.raw["content_config"]["extra"], true);
    assert_eq!(c.raw["content_config"]["auto_urls"], true);
}

#[test]
fn unknown_keys_kept_in_raw_and_warned() {
    let (c, w) = load("unknown");
    assert_eq!(c.raw["my_plugin"]["enabled"], true);
    assert!(w.iter().any(|m| m.contains("my_plugin")), "{w:?}");
}

#[test]
fn bom_and_crlf_config_parses() {
    let (c, _) = load("crlf_bom");
    assert_eq!(c.site_title, "Windows Site");
    assert_eq!(c.theme, "windows");
}

#[test]
fn picos_own_template_parses() {
    // The template has an unquoted `date_format: %D %T`, which Pico accepts.
    let (c, w) = load("template");
    assert_eq!(c.date_format, "%D %T");
    assert_eq!(c.rewrite_url, None);
    assert_eq!(c.raw["theme_config"]["widescreen"], false);
    assert_eq!(c.raw["my_custom_setting"], "Hello World!");
    assert_eq!(w.len(), 2, "{w:?}");
    assert!(w.iter().any(|m| m.contains("DummyPlugin.enabled")));
    assert!(w.iter().any(|m| m.contains("my_custom_setting")));
}

#[test]
fn invalid_yaml_names_file_and_line() {
    let e = Config::load(&fixture("broken")).unwrap_err().to_string();
    assert!(e.contains("config.yml:2: invalid YAML"), "{e}");
}

#[test]
fn content_sample_used_when_content_has_no_index() {
    let (c, _) = load("sample");
    assert_eq!(c.content_dir, fixture("sample").join("content-sample"));
}

#[test]
fn relative_content_dir_resolves_against_site_root() {
    let (c, _) = load("custom_dir");
    assert_eq!(c.content_dir, fixture("custom_dir").join("pages"));
}

#[test]
fn base_url_gets_a_trailing_slash() {
    let (c, _) = load("urls");
    assert_eq!(c.base_url.as_deref(), Some("https://example.com/pico/"));
    assert_eq!(c.raw["base_url"], "https://example.com/pico/");
    assert_eq!(c.rewrite_url, Some(true));
}

#[test]
fn percent_value_after_aligned_spacing_or_tab() {
    let (c, _) = load("percent_aligned");
    assert_eq!(c.date_format, "%D %T");
    assert_eq!(c.raw["custom"], "%D");
    assert_eq!(c.raw["list"], json!(["%T"]));
}

#[test]
fn comment_after_tab_is_not_part_of_percent_value() {
    let (c, _) = load("percent_tab_comment");
    assert_eq!(c.date_format, "%D");
    assert_eq!(c.raw["custom"], "%T");
}

#[test]
fn percent_value_with_comment_and_crlf() {
    let (c, _) = load("percent_crlf");
    assert_eq!(c.date_format, "%D %T");
    assert_eq!(c.theme, "windows");
}

#[test]
fn timezone_and_date_format_are_checked() {
    let load = |yaml: &str| {
        let site = tempfile::tempdir().unwrap();
        std::fs::create_dir(site.path().join("config")).unwrap();
        std::fs::write(site.path().join("config/config.yml"), yaml).unwrap();
        Config::load(site.path()).map(|(c, _)| c.timezone)
    };
    assert_eq!(load("").unwrap(), "UTC");
    assert_eq!(load("timezone: Europe/London").unwrap(), "Europe/London");
    let e = load("timezone: Mars/Base").unwrap_err().to_string();
    assert!(e.contains("unknown timezone \"Mars/Base\""), "{e}");
    let e = load("date_format: '%E'").unwrap_err().to_string();
    assert!(e.contains("date_format"), "{e}");
}

#[test]
fn locale_warns_when_the_date_format_uses_names() {
    let warnings = |yaml: &str| {
        let site = tempfile::tempdir().unwrap();
        std::fs::create_dir(site.path().join("config")).unwrap();
        std::fs::write(site.path().join("config/config.yml"), yaml).unwrap();
        Config::load(site.path()).unwrap().1
    };
    for code in ["a", "A", "b", "B", "h", "c", "x", "X", "p", "P", "r", "-B"] {
        let w = warnings(&format!("locale: de_DE\ndate_format: '%d %{code}'"));
        assert!(w.len() == 1 && w[0].contains("locale"), "{code}: {w:?}");
    }
    assert!(warnings("locale: de_DE").is_empty());
    assert!(warnings("locale: de_DE\ndate_format: '%%A %d'").is_empty());
    assert!(warnings("locale: ~\ndate_format: '%A'").is_empty());
}

#[test]
fn yaml_errors_name_one_line() {
    let e = Config::load(&fixture("broken")).unwrap_err().to_string();
    assert!(!e.contains(" at line ") && !e.contains(" column "), "{e}");
}

fn load_text(yaml: &str) -> anyhow::Result<(Config, Vec<String>)> {
    let site = tempfile::tempdir().unwrap();
    std::fs::create_dir(site.path().join("config")).unwrap();
    std::fs::write(site.path().join("config/config.yml"), yaml).unwrap();
    Config::load(site.path())
}

#[test]
fn unquoted_dates_are_numbers() {
    let (c, w) = load_text("theme_config:\n  since: 2020-01-02\n  until: 2020-13-01\n").unwrap();
    assert_eq!(
        c.raw["theme_config"],
        json!({"since": 1_577_923_200, "until": false})
    );
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(
        w[0].ends_with("config.yml:3: cannot read the date \"2020-13-01\""),
        "{w:?}"
    );
}

#[test]
fn large_config_files_are_bounded() {
    let digits = "0".repeat(125_000);
    let aliases = vec!["*a"; 40_000].join(",");
    let start = std::time::Instant::now();
    let (c, _) = load_text(&format!("a: &a 0x{digits}1\nb: [{aliases}]\n")).unwrap();
    assert_eq!(c.raw["b"][39_999], 1);
    let took = start.elapsed();
    assert!(took < support::at_most(3.0), "{took:?}");

    let e = load_text(&"# x\n".repeat(70_000)).unwrap_err().to_string();
    assert!(
        e.contains("config.yml:1:") && e.contains("too large"),
        "{e}"
    );
}

#[test]
fn themes_do_not_see_what_is_only_for_alola() {
    let root = support::folder(&[
        (
            "config/a.yml",
            "alola_security:\n    strict: true\n    fonts: [a.example]\n",
        ),
        (
            "config/b.yml",
            "alola_plugins: [PicoRobots]\nalola_security: {strict: false}\n",
        ),
    ]);
    let (config, warnings) = Config::load(root.path()).unwrap();
    assert!(config.security.strict);
    assert_eq!(config.security.allowed[2], ["a.example"]);
    assert_eq!(config.raw.get("alola_security"), None);
    assert!(warnings.is_empty(), "{warnings:?}");
    for (setting, part) in [
        ("alola_security: strict", "it holds other settings"),
        ("alola_security: {strict: 'no'}", "strict is true or false"),
        (
            "alola_security: {video: a.example}",
            "there is no \"video\" in it",
        ),
        (
            "alola_security: {frames: '*'}",
            "is not the name of a website",
        ),
        ("alola_security.strict: true", "alola_security.strict"),
    ] {
        let root = support::folder(&[("config/config.yml", setting)]);
        let e = Config::load(root.path()).unwrap_err().to_string();
        assert!(e.contains(part), "{setting}: {e}");
    }
}
