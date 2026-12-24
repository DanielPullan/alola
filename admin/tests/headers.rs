//! Single values change, and all else stays byte for byte.

use alola_admin::headers::{Stuck, fields, set, set_setting};
use serde_json::{Value, json};

const PAGE: &str = "---\n\
    # Mine\n\
    Title:   Old   # a comment\n\
    Date: 2026-12-01\n\
    Tags: [a, b]\n\
    Odd  Name : 'it''s'\n\
    social:\n\
    - { name: X, url: \"https://x.example/#a\" }\n\
    # between\n\
    Text: |\n  one\n\n  # no comment\n\
    ---\n\
    Title: this is text\n\n\n";

#[track_caller]
fn changed(text: &str, name: &str, value: Value) -> String {
    let value = Some(&value).filter(|value| !value.is_null());
    set(text, name, &[], value).unwrap()
}

#[test]
fn only_the_one_value_changes() {
    let title = "Title:   Old   #";
    let link = "/#a\" }\n";
    for (name, value, from, to) in [
        ("Title", json!("New"), title, "Title:   New   #"),
        ("Title", json!("a: b"), title, "Title:   \"a: b\"   #"),
        (
            "Title",
            json!("yes, # no"),
            title,
            "Title:   \"yes, # no\"   #",
        ),
        ("Title", json!("7"), title, "Title:   \"7\"   #"),
        (
            "Title",
            json!("two\nlines"),
            title,
            "Title:   \"two\\nlines\"   #",
        ),
        ("Title", Value::Null, "Title:   Old   # a comment\n", ""),
        ("Date", json!("2027-01-02"), "2026-12-01", "2027-01-02"),
        (
            "Date",
            json!("2027-01-02 09:00"),
            "2026-12-01",
            "\"2027-01-02 09:00\"",
        ),
        ("Tags", json!("a, c"), "[a, b]", "a, c"),
        ("Tags", json!(["a", "x, y"]), "[a, b]", "[a, \"x, y\"]"),
        (
            "social",
            json!([{"name": "X", "url": "https://x.example/#a"}, {"name": "Y", "url": "y"}]),
            link,
            "/#a\" }\n- { name: Y, url: y }\n",
        ),
        (
            "social",
            Value::Null,
            "social:\n- { name: X, url: \"https://x.example/#a\" }\n",
            "",
        ),
        (
            "Text",
            json!("short"),
            "Text: |\n  one\n\n  # no comment\n",
            "Text: short\n",
        ),
    ] {
        assert!(PAGE.contains(from));
        let wanted = PAGE.replacen(from, to, 1);
        assert_eq!(changed(PAGE, name, value.clone()), wanted, "{name}");
        // The same with the line ends of Windows and a mark at the start.
        let other = |text: &str| format!("\u{feff}{}", text.replace('\n', "\r\n"));
        assert_eq!(changed(&other(PAGE), name, value), other(&wanted), "{name}");
    }
}

#[test]
fn a_new_line_never_changes_the_text_before_it() {
    // Another line after the long text would give that a line end.
    let new = changed(PAGE, "Tide", json!(true));
    let there = fields(&new).others;
    assert_eq!(there["Text"], fields(PAGE).others["Text"]);
    assert_eq!(there["Tide"], true);
    assert_eq!(new.replacen("Tide: true\n", "", 1), PAGE);
}

#[test]
fn a_value_that_is_there_already_changes_nothing() {
    for (name, value) in [
        ("Title", json!("Old")),
        ("Date", json!("2026-12-01")),
        ("Tags", json!(["a", "b"])),
        ("Missing", Value::Null),
    ] {
        assert_eq!(changed(PAGE, name, value), PAGE, "{name}");
    }
}

#[test]
fn quotes_and_small_letters_stay() {
    let page = "---\ntitle: 'Old'\ndate: \"2026-12-01\"\n---\nx";
    let new = changed(page, "Title", json!("a: b"));
    assert_eq!(new, page.replace("Old", "a: b"));
    let new = changed(page, "Date", json!("2027-01-02"));
    assert_eq!(new, page.replace("2026-12-01", "2027-01-02"));
    assert_eq!(changed(page, "Date", json!("2026-12-01")), page);
    // Both count to Pico, so both go.
    let both = "---\nTitle: A\ntitle: B\nx: 1\n---\n";
    assert_eq!(changed(both, "Title", Value::Null), "---\nx: 1\n---\n");
}

#[test]
fn another_name_of_the_same_header_stays_the_only_one() {
    let also = ["ImageAlt".to_owned()];
    let alt = |page: &str| set(page, "image_alt", &also, Some(&json!("new"))).unwrap();
    for name in ["ImageAlt", "image_alt"] {
        let page = format!("---\n{name}: old\nx: 1\n---\n");
        assert_eq!(alt(&page), page.replace("old", "new"));
    }
    assert_eq!(alt("---\nx: 1\n---\n"), "---\nx: 1\nImageAlt: new\n---\n");
}

#[test]
fn a_dot_goes_into_a_map() {
    let page = "---\nheader:\n  # me\n  avatar: a.png # x\n  form:\n    on: true\nz: 1\n---\n";
    let new = changed(page, "header.avatar", json!("b.png"));
    assert_eq!(new, page.replace("a.png", "b.png"));
    let new = changed(page, "header.form.to", json!("me"));
    assert_eq!(new, page.replace("true\n", "true\n    to: me\n"));
    let new = changed(page, "header.form.on", Value::Null);
    assert_eq!(new, page.replace("    on: true\n", ""));
    let new = changed("---\nz: 1\n---\n", "a.b.c", json!([["x", 1], ["y", 2]]));
    let table = "a:\n    b:\n        c:\n            - [x, 1]\n            - [y, 2]\n";
    assert_eq!(new, format!("---\nz: 1\n{table}---\n"));
    // Unless this is the name of a line.
    let page = "---\na.b: 1\n---\n";
    assert_eq!(changed(page, "a.b", json!(2)), "---\na.b: 2\n---\n");
}

#[test]
fn a_map_keeps_the_lines_that_stay() {
    let page = "---\nsocial:\n    # first\n    git: 'a' # x\n    web: b\n---\n";
    let new = changed(page, "social", json!({"git": "a", "web": "c", "mail": "d"}));
    assert_eq!(new, page.replace("web: b\n", "web: c\n    mail: d\n"));
    let new = changed(page, "social", json!({"git": "a"}));
    assert_eq!(new, page.replace("    web: b\n", ""));
    // Another order is another menu.
    let new = changed(page, "social", json!({"web": "b", "git": "a"}));
    assert_eq!(new, "---\nsocial: { web: b, git: a }\n---\n");
}

#[test]
fn a_page_without_front_matter_gets_some() {
    for (text, wanted) in [
        ("Hello\n", "---\nHidden: true\n---\n\nHello\n"),
        ("", "---\nHidden: true\n---\n\n"),
        ("---\n---\nx", "---\nHidden: true\n---\nx"),
        (
            "Hello\r\nyou",
            "---\r\nHidden: true\r\n---\r\n\r\nHello\r\nyou",
        ),
        ("\u{feff}x", "\u{feff}---\nHidden: true\n---\n\nx"),
    ] {
        assert_eq!(changed(text, "Hidden", json!(true)), wanted, "{text:?}");
    }
    assert_eq!(changed("x", "Title", Value::Null), "x");
    let one = "---\nTitle: A\n---\nx";
    assert_eq!(changed(one, "Title", Value::Null), "---\n---\nx");
}

#[test]
fn what_cannot_be_changed_safely_is_refused() {
    let to = json!("b");
    let line = |text: &str, name: &str| set(text, name, &[], Some(&to)).unwrap_err().line;
    line("---\nTitle: [a\n---\nx", "Title");
    line("---\n- a\n- b\n---\nx", "Title");
    // Another line needs the anchor.
    let anchor = "---\nx: 1\nTitle: &t Old\nOther: *t\n---\nx";
    assert_eq!(line(anchor, "Title"), 3);
    assert_eq!(line("---\nx: 1\na: text\n---\n", "a.b"), 3);
    for name in ["a\nb", "", "- a", "a: b", "#a", "a.", "a..b"] {
        assert!(set(PAGE, name, &[], Some(&to)).is_err(), "{name}");
    }
    let refused = set_setting("a: 1\nb: *x\n", &["b"], Some(&to));
    assert_eq!(refused, Err(Stuck { line: 1 }));
}

#[test]
fn the_fields_of_a_page() {
    let found = fields(PAGE);
    assert_eq!((&*found.title, &*found.date), ("Old", "2026-12-01"));
    assert_eq!(found.tags, ["a", "b"]);
    let others: Vec<&String> = found.others.keys().collect();
    assert_eq!(others, ["Odd  Name", "social", "Text"]);
    let found = fields("---\ntags: a, b c,\ndate: '7 July' # x\n---\n");
    assert_eq!(found.tags, ["a", "b c"]);
    assert_eq!(found.date, "7 July");
    assert_eq!(fields("no front matter").title, "");
}

const SETTINGS: &str = include_str!("../../starter/config/config.yml");

#[track_caller]
fn setting(text: &str, path: &[&str], value: Value) -> String {
    let value = Some(&value).filter(|value| !value.is_null());
    set_setting(text, path, value).unwrap()
}

#[test]
fn settings_keep_their_comments() {
    let footer = "Written by me, and made with Alola.";
    for (path, value, from, to) in [
        (&["site_title"][..], json!("Mine"), "The Slipway", "Mine"),
        (&["date_format"], json!("%Y"), "\"%d.%m.%Y\"", "\"%Y\""),
        (&["theme_config", "footer"], json!("Me"), footer, "Me"),
        (
            &["theme_config", "tide"],
            json!(4),
            "with Alola.\n",
            "with Alola.\n    tide: 4\n",
        ),
        (
            &["theme_config", "language"],
            Value::Null,
            "    language: en\n",
            "",
        ),
        (
            &["new"],
            json!({"a": 1}),
            "with Alola.\n",
            "with Alola.\nnew: { a: 1 }\n",
        ),
        (
            &["theme_config", "menu"],
            json!([{"page": "tags", "name": "Tags"}, {"page": "blog", "name": "All"}]),
            "        - { page: blog, name: Posts }\n        - { page: tags, name: Tags }\n        \
             - { page: about, name: About }\n        - { page: search, name: Search }\n",
            "        - { page: tags, name: Tags }\n        - { page: blog, name: All }\n",
        ),
    ] {
        let wanted = SETTINGS.replacen(from, to, 1);
        assert_eq!(setting(SETTINGS, path, value), wanted, "{path:?}");
    }
    let line = |name: &str| {
        let mut lines = SETTINGS.split_inclusive('\n');
        lines.find(|line| line.contains(name)).unwrap()
    };
    let last = line("- PicoSearch");
    let wanted = SETTINGS
        .replace(line("- RssMaker"), "")
        .replace(last, &format!("{last}    - ReadingTime\n"));
    let names = json!(["PicoRobots", "PicoTags", "PicoSearch", "ReadingTime"]);
    assert_eq!(setting(SETTINGS, &["alola_plugins"], names), wanted);
}

#[test]
fn settings_in_other_forms() {
    let below = &["theme_config", "a"][..];
    for (text, path, value, wanted) in [
        ("", below, json!("b"), "theme_config:\n    a: b\n"),
        (
            "theme_config:\n",
            below,
            json!("b"),
            "theme_config:\n    a: b\n",
        ),
        (
            "theme_config: ~\n",
            below,
            json!("b"),
            "theme_config: { a: b }\n",
        ),
        (
            "theme_config: { c: d } # x",
            below,
            json!("b"),
            "theme_config: { c: d, a: b } # x",
        ),
        ("a: 1", &["b"], json!(2), "a: 1\nb: 2"),
        ("a: 1\nb: 2", &["b"], Value::Null, "a: 1"),
        ("p: [A, B] # x\n", &["p"], json!(["B"]), "p: [B] # x\n"),
        ("p:\n- A\n- B\n", &["p"], json!([]), "p: []\n"),
        (
            "PicoRobots:\n  # why\n  enabled: true # x\n  robots: []\n",
            &["PicoRobots", "enabled"],
            json!(false),
            "PicoRobots:\n  # why\n  enabled: false # x\n  robots: []\n",
        ),
        (
            "a:\n    b:\n        - 1",
            &["a", "c"],
            json!([{"x": 1}]),
            "a:\n    b:\n        - 1\n    c:\n        - { x: 1 }",
        ),
        (
            "a:\n- name: X\n  url: u\n- name: Z\n",
            &["a"],
            json!([{"name": "Z"}, {"name": "X", "url": "u"}]),
            "a:\n- name: Z\n- name: X\n  url: u\n",
        ),
    ] {
        assert_eq!(setting(text, path, value), wanted, "{text}");
    }
}

#[test]
fn the_other_lines_are_a_text_of_their_own() {
    use alola_admin::headers::{others, set_others};
    let page = "---\nLayout: wide # so\nTitle: A\n# mine\nPets:\n    - cat\nTags:\n  - a\n  - b\nMood: ~\n---\n\nBody\n---\n";
    let lines = "Layout: wide # so\n# mine\nPets:\n    - cat\nMood: ~";
    assert_eq!(others(page), lines);
    assert_eq!(set_others(page, lines).unwrap(), page);
    let new = set_others(page, "Layout: slim\nPets: { cat: 2 }").unwrap();
    assert_eq!(
        new,
        "---\nTitle: A\nTags:\n  - a\n  - b\nLayout: slim\nPets: { cat: 2 }\n---\n\nBody\n---\n"
    );
    assert_eq!(others(&set_others(page, "").unwrap()), "");
    // Line ends stay those of the file.
    let dos = page.replace('\n', "\r\n");
    let new = set_others(&dos, "Layout: slim\nX: 1").unwrap();
    assert!(!new.replace("\r\n", "").contains('\n'), "{new:?}");
    // Pages with nothing above the text, or with two lines only.
    for text in ["Body", "---\n---\nBody", "---\nTitle: A\n---"] {
        let new = set_others(text, "X: 1").unwrap();
        assert_eq!(others(&new), "X: 1", "{new:?}");
        assert_eq!(fields(&new).title, fields(text).title);
        assert_eq!(set_others(&new, "X: 1").unwrap(), new);
    }
    // What can't be read, ends the lines, or is a field.
    for wrong in [
        "X: [1",
        "just words",
        "X: 1\n---\nY: 2",
        "Title: B",
        "\tX: 1",
    ] {
        assert_eq!(set_others(page, wrong), None, "{wrong}");
    }
}

#[test]
fn a_top_that_cannot_be_read_can_be_put_right() {
    use alola_admin::headers::{others, set_others};
    let page = "---\nTitle: A\nX: [1\n---\nBody";
    assert_eq!(others(page), "X: [1");
    assert_eq!(
        set_others(page, "X: [1]").unwrap(),
        "---\nTitle: A\nX: [1]\n---\nBody"
    );
}
