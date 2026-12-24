//! Settings change one by one, and Alola itself says what is on.

mod support;

use alola::config::Config;
use alola::plugins;
use alola_admin::plugins::wants;
use alola_admin::settings::{get, put};
use alola_admin::trouble::Trouble;
use serde_json::{Value, json};
use support::{Fixture, fixture, text_of};

const CONFIG: &str = include_str!("../../starter/config/config.yml");
const FILE: &str = "config/config.yml";

fn change(site: &Fixture, set: Value) -> Result<Value, Trouble> {
    let seen = get(&site.site).unwrap()["seen"].clone();
    put(&site.site, &json!({ "set": set, "seen": seen }))
}

/// The starter's settings with the theme of the tests.
fn starter() -> String {
    CONFIG.replace("theme: slipway", "theme: default")
}

fn plugin(all: &Value, name: &str) -> Value {
    let list = all["plugins"].as_array().unwrap();
    let found = list.iter().find(|plugin| plugin["name"] == name);
    found.unwrap_or_else(|| panic!("no {name}")).clone()
}

/// All names that Alola knows, so that a new one is tried too.
fn names(site: &Fixture) -> Vec<&'static str> {
    let (config, _) = Config::load(&site.site.root).unwrap();
    let all = plugins(&site.site.root, &config).into_iter();
    all.map(|(name, _)| name).collect()
}

fn on(site: &Fixture) -> Vec<&'static str> {
    let (config, _) = Config::load(&site.site.root).unwrap();
    let all = plugins(&site.site.root, &config).into_iter();
    all.filter(|(_, because)| because.is_some())
        .map(|(name, _)| name)
        .collect()
}

#[test]
fn every_plugin_can_be_switched_on_and_off() {
    let config = starter();
    let site = fixture(&[(FILE, &config)]);
    let before = on(&site);
    assert_eq!(before.len(), 4, "{before:?}");
    let all = names(&site);
    assert!(all.len() >= 19, "{all:?}");
    for name in all {
        assert!(
            wants(name).is_some(),
            "admin/src/plugins.rs doesn't know {name}"
        );
        let was_on = before.contains(&name);
        let after = change(&site, json!({"plugins": {name: !was_on}})).unwrap();
        assert_eq!(plugin(&after, name)["on"], !was_on, "{name}");
        let mut wanted = before.clone();
        match was_on {
            true => wanted.retain(|other| *other != name),
            false => wanted.push(name),
        }
        let mut now = on(&site);
        wanted.sort();
        now.sort();
        assert_eq!(now, wanted, "{name}");
        // Only one line is another one.
        let text = site.text(FILE);
        let is_same = |line: &&str| !line.contains(name);
        let others = |text: &str| {
            text.lines()
                .filter(is_same)
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        assert_eq!(others(&text), others(&config), "{name}");
        assert_eq!(
            text.lines().count().abs_diff(config.lines().count()),
            1,
            "{name}"
        );
        if !was_on {
            change(&site, json!({"plugins": {name: false}})).unwrap();
            assert_eq!(site.text(FILE), config, "{name}");
        }
        site.write(FILE, &config);
    }
}

#[test]
fn plugins_that_are_on_because_of_a_folder() {
    let all = names(&fixture(&[]));
    let own: Vec<&str> = {
        let site = fixture(&[]);
        for name in &all {
            site.write(&format!("plugins/{name}/{name}.php"), "<?php");
        }
        on(&site)
    };
    assert!(
        own.contains(&"PicoRobots") && !own.contains(&"RssMaker"),
        "{own:?}"
    );
    for name in own {
        let config = format!("site_title: x # mine\n{name}:\n    odd: [1,  2]\n");
        let file = format!("plugins/{name}/{name}.php");
        let site = fixture(&[
            (FILE, &config),
            (&file, "<?php"),
            ("plugins/Other.php", "<?php"),
        ]);
        let now = get(&site.site).unwrap();
        assert_eq!(
            plugin(&now, name)["because"],
            format!("the folder plugins/{name}")
        );
        assert_eq!(plugin(&now, name)["folder"], true);
        assert_eq!(plugin(&now, "Other")["known"], false);
        let now = change(&site, json!({"plugins": {name: false}})).unwrap();
        assert_eq!(plugin(&now, name)["on"], false, "{name}");
        assert_eq!(site.text(FILE), format!("{config}{name}.enabled: false\n"));
        let now = change(&site, json!({"plugins": {name: true}})).unwrap();
        assert_eq!(plugin(&now, name)["folder"], true, "{name}");
        assert_eq!(site.text(FILE), format!("{config}{name}.enabled: true\n"));
        // The other way to write it.
        let config = format!("{name}: # why\n    # so\n    enabled: yes # x\n    odd: 1\n");
        site.write(FILE, &config.replace("yes", "true"));
        change(&site, json!({"plugins": {name: false}})).unwrap();
        assert_eq!(site.text(FILE), config.replace("yes", "false"));
    }
}

#[test]
fn a_plugin_that_both_switch_on_goes_off() {
    let config = "alola_plugins: [PicoRobots, PicoTags] # x\n";
    let site = fixture(&[(FILE, config), ("plugins/PicoRobots.php", "<?php")]);
    let now = change(&site, json!({"plugins": {"PicoRobots": false}})).unwrap();
    assert_eq!(plugin(&now, "PicoRobots")["on"], false);
    let because = "alola_plugins in config/config.yml";
    assert_eq!(plugin(&now, "PicoTags")["because"], because);
    let now = change(&site, json!({"plugins": {"PicoRobots": true}})).unwrap();
    assert_eq!(plugin(&now, "PicoRobots")["on"], true);
}

#[test]
fn what_plugins_need_is_said() {
    let site = fixture(&[
        ("content/blog/a.md", "---\nDate: 2026-01-01\n---\n"),
        (
            "themes/default/post.twig",
            "{{ page.reading_time }}{{ images }}",
        ),
    ]);
    let now = get(&site.site).unwrap();
    let needs = |name: &str| text_of(&plugin(&now, name)["needs"]);
    for name in ["PicoRobots", "RssMaker", "ReadingTime", "ScheduledPosts"] {
        assert_eq!(plugin(&now, name)["needs"], Value::Null, "{name}");
    }
    assert!(needs("PicoSearch").contains("search.md"));
    assert!(needs("RelatedPosts").contains("theme default"));
    assert!(needs("PicoPagesImages").contains("folder images"));
    assert!(needs("Redirects").contains("Aliases"));
}

#[test]
fn plain_settings_and_those_of_the_theme() {
    let config = starter();
    let site = fixture(&[
        (FILE, &config),
        ("config/z.yml", "site_title: never\nother: 1\n"),
    ]);
    let menu = json!([{"page": "about", "name": "About"}]);
    let now = change(
        &site,
        json!({"title": "Mine: all", "date_format": "%Y-%m-%d", "timezone": "Europe/London",
               "menu": menu, "theme_config": {"footer": null, "header.links": {"a": "b"}}}),
    );
    let now = now.unwrap();
    assert_eq!(now["base_url"], Value::Null);
    let now = change(&site, json!({"base_url": "https://example.com/"})).unwrap();
    assert_eq!(now["base_url"], "https://example.com/");
    let now = change(&site, json!({"base_url": null})).unwrap();
    assert_eq!((&now["title"], &now["menu"]), (&json!("Mine: all"), &menu));
    assert_eq!(now["theme_config"]["header"]["links"]["a"], "b");
    assert_eq!(now["theme_config"].get("footer"), None);
    let text = site.text(FILE);
    let comments = |text: &str| text.lines().filter(|line| line.contains("# ")).count();
    assert_eq!(comments(&text), comments(&config));
    assert_eq!(site.text("config/z.yml"), "site_title: never\nother: 1\n");
}

#[test]
fn a_date_is_shown_as_the_site_writes_it() {
    let site = fixture(&[(FILE, "theme: default\n")]);
    let all = get(&site.site).unwrap();
    assert_eq!(
        (&all["date_format"], &all["date_example"]),
        (&Value::Null, &json!("12/24/26 09:00:00"))
    );
    let all = change(&site, json!({"date_format": "%A, %-d.%-m."})).unwrap();
    assert_eq!(all["date_format"], "%A, %-d.%-m.");
    assert_eq!(all["date_example"], "Thursday, 24.12.");
    let all = change(&site, json!({ "date_format": null })).unwrap();
    assert_eq!(all["date_format"], Value::Null);
}

#[test]
fn settings_that_would_break_the_site_are_refused() {
    let site = fixture(&[(
        FILE,
        "site_title: x\ntheme_config: &a { b: c }\nother: *a\n",
    )]);
    let before = site.all();
    for set in [
        json!({"timezone": "Mars/Olympus"}),
        json!({"base_url": "javascript:alert(1)"}),
        json!({"base_url": "example.com"}),
        json!({"title": ["a"]}),
        json!({"plugins": {"Nope": true}}),
        json!({"plugins": {"PicoRobots": "yes"}}),
        json!({"content_dir": "/"}),
        json!({"config": {"content_dir": "/"}}),
        json!("x"),
    ] {
        change(&site, set.clone()).expect_err(&set.to_string());
        assert_eq!(site.all(), before, "{set}");
    }
    // The file and the line are named.
    let trouble = change(&site, json!({"theme_config": {"b": "d"}})).unwrap_err();
    assert!(
        trouble.error.starts_with("config/config.yml, line 2:"),
        "{trouble:?}"
    );
    assert_eq!(site.all(), before);
}

#[test]
fn settings_that_have_changed_are_never_overwritten() {
    let site = fixture(&[(FILE, "site_title: x\n")]);
    let seen = get(&site.site).unwrap()["seen"].clone();
    site.write(FILE, "site_title: y\n");
    for seen in [seen, Value::Null] {
        let wanted = json!({"set": {"title": "z"}, "seen": seen});
        assert_eq!(put(&site.site, &wanted).unwrap_err().status, 409);
    }
    assert_eq!(site.text(FILE), "site_title: y\n");
}

#[test]
fn a_site_without_settings_gets_a_file() {
    let site = fixture(&[]);
    assert!(!site.has("config"));
    change(&site, json!({"title": "New"})).unwrap();
    assert_eq!(site.text(FILE), "site_title: New\n");
}

/// One theme for each place that options can be in.
fn themed(name: &str, files: &[(&str, &str)]) -> Fixture {
    let config = format!("theme: {name}\n");
    let index = format!("themes/{name}/index.twig");
    let version = format!("themes/{name}/pico-theme.yml");
    // It reads all of its options, as the real one does.
    let offers = alola_admin::offers::listed(name).unwrap().options;
    let parts = offers.iter().flat_map(|offer| offer.field.name.split('.'));
    let reads: String = parts.map(|part| format!("{{{{ x['{part}'] }}}}")).collect();
    let template = format!("{{{{ content }}}}{{% if false %}}{reads}{{% endif %}}");
    let own = [
        (FILE, &*config),
        (&*index, &*template),
        (&*version, "api_version: 3"),
    ];
    fixture(&[&own, files].concat())
}

#[test]
fn options_in_a_file_that_counts_for_the_whole_site() {
    let site = themed("3colors", &[]);
    let now = get(&site.site).unwrap();
    assert_eq!(now["header"]["_meta.md"], json!({}));
    let put_part = |set: Value, seen: &Value| {
        let set = json!({"header": {"_meta.md": set}});
        put(&site.site, &json!({"set": set, "seen": seen}))
    };
    let none = put_part(json!({"color1": "red"}), &Value::Null);
    assert_eq!(none.unwrap_err().status, 409);
    // It is made if it is missing.
    let now = put_part(json!({"color1": "#aabbcc"}), &now["seen"]).unwrap();
    assert_eq!(
        site.text("content/_meta.md"),
        "---\ncolor1: \"#aabbcc\"\n---\n\n"
    );
    assert_eq!(now["header"]["_meta.md"]["color1"], "#aabbcc");
    let seen = now["seen"].clone();
    site.write(
        "content/_meta.md",
        "---\n# mine\ncolor1: red # x\n---\ntext",
    );
    assert_eq!(
        put_part(json!({"color1": "blue"}), &seen)
            .unwrap_err()
            .status,
        409
    );
    let seen = get(&site.site).unwrap()["seen"].clone();
    put_part(json!({"color1": "blue"}), &seen).unwrap();
    let wanted = "---\n# mine\ncolor1: blue # x\n---\ntext";
    assert_eq!(site.text("content/_meta.md"), wanted);
    // No other file can be reached like this.
    for file in ["index.md", "../config/config.yml", "_other.md"] {
        let trouble = change(&site, json!({"header": {file: {"a": 1}}}));
        assert_eq!(trouble.unwrap_err().status, 422, "{file}");
    }
}

/// The name of a listed theme with an option for which this is true.
fn theme_with(is_it: impl Fn(&alola_admin::offers::Offer) -> bool) -> (String, String) {
    let all = alola::themes::all();
    let found = all.iter().find_map(|theme| {
        let offers = alola_admin::offers::listed(theme.name)?;
        let offer = offers.options.into_iter().find(|offer| is_it(offer))?;
        Some((theme.name.to_owned(), offer.field.name))
    });
    found.expect("a listed theme with this")
}

#[test]
fn options_at_the_top_of_the_settings_and_in_theme_config() {
    use alola_admin::offers::Store;
    let is_nested = |name: &str| name.contains('.');
    let (theme, name) = theme_with(|o| o.store == Store::Config && is_nested(&o.field.name));
    let site = themed(&theme, &[]);
    let now = change(&site, json!({"config": {&name: "one"}})).unwrap();
    let at = |all: &Value| {
        let mut path = name.split('.');
        path.try_fold(all.clone(), |all, name| all.get(name).cloned())
    };
    assert_eq!(at(&now["config"]), Some(json!("one")));
    let (first, last) = name.split_once('.').unwrap();
    if !last.contains('.') {
        let wanted = format!("theme: {theme}\n{first}:\n    {last}: one\n");
        assert_eq!(site.text(FILE), wanted);
    }
    change(&site, json!({"config": {&name: null}})).unwrap();
    assert!(!site.text(FILE).contains("one"));

    let (theme, name) = theme_with(|o| o.store == Store::ThemeConfig && !is_nested(&o.field.name));
    let site = themed(&theme, &[]);
    change(&site, json!({"theme_config": {&name: true}})).unwrap();
    let wanted = format!("theme: {theme}\ntheme_config:\n    {name}: true\n");
    assert_eq!(site.text(FILE), wanted);
}

#[test]
fn options_of_a_page_under_the_name_that_is_there() {
    use alola_admin::{offers::Store, pages::change_fields};
    let (theme, _) = theme_with(|o| o.store == Store::Header && o.also == ["ImageAlt"]);
    let site = themed(&theme, &[]);
    for name in ["ImageAlt", "image_alt"] {
        let text = format!("---\n{name}: old # x\n---\n");
        for asked in ["ImageAlt", "image_alt"] {
            let set = json!({asked: "new"});
            let new = change_fields(&site.site, &text, set.as_object().unwrap(), None).unwrap();
            assert_eq!(new["text"], text.replace("old", "new"));
        }
    }
}

#[test]
fn options_in_the_front_page() {
    use alola_admin::offers::Store;
    let (theme, name) = theme_with(|o| o.store == Store::HeaderOf("index".into()));
    let site = themed(&theme, &[]);
    let now = change(&site, json!({"header": {"index.md": {&name: "one"}}})).unwrap();
    assert!(now["header"]["index.md"].to_string().contains("one"));
    let text = site.text("content/index.md");
    assert!(
        text.starts_with("---\nTitle: Home\n") && text.ends_with("---\nWelcome"),
        "{text}"
    );
    // It is a page all the same.
    assert_eq!(site.state("index.md"), "not_online");
}

#[test]
fn lists_change_and_all_else_stays() {
    let start = "# top\ntheme_config:\n    a: 1 # mine\n    links:\n";
    let end = "    z: [1,  2]\n# end\nother: x\n";
    let lists = [
        (
            "        - {name: A, url: b}\n",
            json!([{"name": "B", "url": "c"}, {"name": "D", "url": "e"}]),
        ),
        ("        A: b\n        C: d\n", json!({"A": "x", "E": "f"})),
        ("        - a\n        - b\n", json!(["b", "c: d"])),
        ("        - [a, b]\n", json!([["a", "b"], ["c", "d"]])),
    ];
    for (old, new) in lists {
        let site = fixture(&[(FILE, &format!("{start}{old}{end}"))]);
        let now = change(&site, json!({"theme_config": {"links": new}})).unwrap();
        assert_eq!(now["theme_config"]["links"], new);
        let text = site.text(FILE);
        assert!(
            text.starts_with(start.strip_suffix("    links:\n").unwrap()),
            "{text}"
        );
        assert!(text.ends_with(end), "{text}");
    }
}

#[test]
fn all_settings_go_back_if_one_file_cannot_be_written() {
    let site = themed(
        "3colors",
        &[("content/_meta.md", "---\ncolor1: red\n---\n")],
    );
    let part = site.site.root.join("content/_meta.md");
    let mut rights = part.metadata().unwrap().permissions();
    rights.set_readonly(true);
    std::fs::set_permissions(&part, rights).unwrap();
    let before = site.all();
    let set = json!({"title": "New", "header": {"_meta.md": {"color1": "blue"}}});
    change(&site, set).unwrap_err();
    assert_eq!(site.all(), before);
}

#[test]
fn the_strict_setting_goes_into_the_file_and_out_again() {
    let config = "# Mine\nsite_title: Now\n";
    let site = fixture(&[(FILE, config)]);
    let off = json!({"strict": false, "scripts": [], "styles": [], "fonts": [], "frames": []});
    assert_eq!(get(&site.site).unwrap()["security"], off);
    let set = json!({"strict": true, "frames": ["www.video.example"]});
    let now = change(&site, json!({ "security": set })).unwrap();
    assert_eq!(now["security"]["strict"], true);
    assert_eq!(now["security"]["frames"], json!(["www.video.example"]));
    assert!(site.text(FILE).starts_with(config), "{}", site.text(FILE));
    let now = change(&site, json!({"security": {"strict": false}})).unwrap();
    assert_eq!(now["security"]["strict"], false);
    assert_eq!(now["security"]["frames"], json!(["www.video.example"]));
    // Nothing that ends a rule gets in.
    let before = site.text(FILE);
    for set in [
        json!({"frames": ["a.example; script-src *"]}),
        json!({"frames": ["*"]}),
        json!({"strict": "yes"}),
        json!({"other": true}),
    ] {
        assert!(change(&site, json!({ "security": set })).is_err());
        assert_eq!(site.text(FILE), before);
    }
}
