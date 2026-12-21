use std::path::Path;
use std::time::{Duration, Instant};

use alola::content::{ContentError, MetaOptions, ParsedPage, parse_page};
use serde_json::{Value, json};

fn parse_with(raw: &str, opts: &MetaOptions) -> Result<ParsedPage, ContentError> {
    parse_page(raw, Path::new("a.md"), opts)
}

fn parse(raw: &str) -> ParsedPage {
    parse_with(raw, &MetaOptions::default()).unwrap()
}

fn in_zone(zone: &str) -> MetaOptions {
    MetaOptions {
        timezone: zone.into(),
        ..MetaOptions::default()
    }
}

fn error(raw: &str) -> String {
    parse_with(raw, &MetaOptions::default())
        .unwrap_err()
        .to_string()
}

/// `date`, `time` and `date_formatted` for one front matter block.
fn dates(yaml: &str, opts: &MetaOptions) -> [Value; 3] {
    let meta = parse_with(&format!("---\n{yaml}\n---\n"), opts)
        .unwrap()
        .meta;
    ["date", "time", "date_formatted"].map(|key| meta[key].clone())
}

const JAN_2: i64 = 1_577_923_200;

#[test]
fn yaml_front_matter() {
    let p = parse("---\nTitle: Hi\nCustom: 3\n---\nBody");
    assert_eq!(p.meta["title"], "Hi");
    assert_eq!(p.meta["Custom"], 3);
    assert!(!p.meta.contains_key("Title"));
    assert_eq!(p.body, "Body");
}

#[test]
fn legacy_comment_block() {
    let p = parse("/*\nTitle: Hi\n*/\nBody");
    assert_eq!(p.meta["title"], "Hi");
    assert_eq!(p.body, "Body");
}

#[test]
fn no_front_matter() {
    for raw in ["Just text", "", "---\nTitle: Hi\nno end", "/*\nx\n---\n"] {
        let p = parse(raw);
        assert_eq!(p.meta.len(), 9, "{raw:?}");
        assert!(p.meta.values().all(|v| v == ""), "{raw:?}");
        assert_eq!(p.body, raw);
    }
}

#[test]
fn delimiters_match_pico() {
    // Each body is what Pico's regex leaves.
    for (raw, body) in [
        ("---\n---\nbody", "body"),
        ("---\n\n---\nb", "b"),
        ("---\n---", ""),
        ("---\n---\nfoo: 1\n---\nx", "x"),
        ("---  \t\na: 1\n--- \nb", "b"),
        ("---\na: 1\n---", ""),
        ("---\r\na: 1\r\n---\r\nb\r\nc\r\n", "b\r\nc\r\n"),
        ("---\na: 1\n---\r", "---\na: 1\n---\r"),
        ("\n---\na: 1\n---\n", "\n---\na: 1\n---\n"),
    ] {
        assert_eq!(parse(raw).body, body, "{raw:?}");
    }
}

#[test]
fn crlf_and_bom() {
    let p = parse("\u{feff}---\r\nTitle: Hi\r\nDate: 2020-01-02\r\n---\r\nBody");
    assert_eq!(p, parse("---\nTitle: Hi\nDate: 2020-01-02\n---\nBody"));
    assert_eq!(p.body, "Body");
}

#[test]
fn bad_yaml_reports_line() {
    let e = error("---\nTitle: Hi\n  bad: [\n---\nx");
    assert!(e.starts_with("a.md:3:"), "{e}");
    let e = error("/*\nTitle: Hi\nDesc: \"a\" b\n*/\n");
    assert!(e.starts_with("a.md:3:"), "{e}");
}

#[test]
fn percent_values_are_accepted() {
    let p = parse("---\nTitle: %site_title% docs\n---\n");
    assert_eq!(p.meta["title"], "%site_title% docs");
    let e = error("---\nTitle: %a%\nb: \"c\" d\n---\n");
    assert!(e.starts_with("a.md:3:"), "{e}");
}

#[test]
fn unquoted_date_as_pico() {
    let got = dates("Date: 2020-01-02", &MetaOptions::default());
    assert_eq!(
        got,
        [
            json!("2020-01-02"),
            json!(JAN_2),
            json!("01/02/20 00:00:00")
        ]
    );
    let got = dates("Date: 2020-01-02 10:30:00 # note", &MetaOptions::default());
    assert_eq!(
        got,
        [
            json!("2020-01-02 10:30:00"),
            json!(JAN_2 + 37_800),
            json!("01/02/20 10:30:00")
        ]
    );
    // Without seconds, YAML leaves it as text.
    let got = dates("Date: 2020-01-02 10:30", &MetaOptions::default());
    assert_eq!(
        got,
        [
            json!("2020-01-02 10:30"),
            json!(JAN_2 + 37_800),
            json!("01/02/20 10:30:00")
        ]
    );
}

#[test]
fn quoted_date_stays_as_written() {
    for date in ["\"2020-01-02\"", "'2020-01-02'"] {
        let got = dates(&format!("date: {date}"), &MetaOptions::default());
        assert_eq!(
            got,
            [
                json!("2020-01-02"),
                json!(JAN_2),
                json!("01/02/20 00:00:00")
            ]
        );
    }
}

#[test]
fn dates_and_time_zones() {
    let tokyo = in_zone("Asia/Tokyo");
    // Quoted dates are in the site's zone.
    let got = dates("Date: '2020-01-02'", &tokyo);
    assert_eq!(
        got,
        [
            json!("2020-01-02"),
            json!(JAN_2 - 32_400),
            json!("01/02/20 00:00:00")
        ]
    );
    // YAML reads unquoted dates as UTC, and Pico shows them in the site's zone.
    let got = dates("Date: 2020-01-02", &tokyo);
    assert_eq!(
        got,
        [
            json!("2020-01-02 09:00:00"),
            json!(JAN_2),
            json!("01/02/20 09:00:00")
        ]
    );
    let got = dates("Date: '2020-01-02T01:00:00+01:00'", &tokyo);
    assert_eq!(got[1], json!(JAN_2));
}

#[test]
fn accepted_date_formats() {
    for date in [
        "2020/01/02",
        "2020/1/2 00:00",
        "20200102",
        "01/02/2020",
        "02-01-2020",
        "02.01.2020",
        "2 January 2020",
        "2nd Jan 2020",
        "January 2, 2020",
        "Jan 2 2020",
        "Thursday, 2 January 2020",
        "2020-01-02T00:00:00Z",
        "2020-01-02 12:00 am",
        "@1577923200",
    ] {
        let got = dates(&format!("Date: '{date}'"), &MetaOptions::default());
        assert_eq!(got[0], json!(date), "{date}");
        assert_eq!(got[1], json!(JAN_2), "{date}");
    }
}

#[test]
fn unreadable_dates_give_empty_time() {
    for date in [
        "soon",
        "13/02/2020",
        "2020-13-01",
        "'2020-01-02 25:00'",
        "'2020'",
        "true",
        "[a]",
        "'@99999999999999999'",
        "99999999999999999",
        "'é2 January 2020'",
    ] {
        let got = dates(&format!("Date: {date}"), &MetaOptions::default());
        assert_eq!(got[2], "", "{date}");
    }
    // A bare number is an integer to YAML, so Pico takes it as a time.
    let got = dates("Date: 2020", &MetaOptions::default());
    assert_eq!(got[1], 2020);
    assert_eq!(got[0], "1970-01-01 00:33:40");
    let got = dates("Date: soon", &MetaOptions::default());
    assert_eq!(got, [json!("soon"), json!(""), json!("")]);
}

#[test]
fn time_fills_date_and_formatted_date_is_kept() {
    let got = dates("Time: 1577923200", &MetaOptions::default());
    assert_eq!(
        got,
        [
            json!("2020-01-02"),
            json!(JAN_2),
            json!("01/02/20 00:00:00")
        ]
    );
    let got = dates("Time: 1577923201", &MetaOptions::default());
    assert_eq!(got[0], "2020-01-02 00:00:01");
    let got = dates(
        "Date: 2020-01-02\nFormatted Date: today",
        &MetaOptions::default(),
    );
    assert_eq!(got[2], "today");
    assert_eq!(
        dates("Title: x", &MetaOptions::default()),
        [json!(""), json!(""), json!("")]
    );
}

#[test]
fn date_format_is_strftime() {
    let opts = MetaOptions {
        date_format: "%c|%x|%r|%e %B %Y".into(),
        ..MetaOptions::default()
    };
    let got = dates("Date: 2020-01-02", &opts);
    assert_eq!(
        got[2],
        "Thu Jan  2 00:00:00 2020|01/02/20|12:00:00 AM| 2 January 2020"
    );
}

#[test]
fn bad_options_are_errors() {
    for format in ["%", "%E", "%999999999d"] {
        let opts = MetaOptions {
            date_format: format.into(),
            ..MetaOptions::default()
        };
        let e = parse_with("---\nDate: 2020-01-02\n---\n", &opts).unwrap_err();
        assert!(e.to_string().starts_with("a.md: date_format"), "{e}");
    }
    for raw in ["no front matter", "---\nTitle: x\n---\n"] {
        let e = parse_with(raw, &in_zone("Mars/Base")).unwrap_err();
        assert_eq!(e.to_string(), "a.md: unknown timezone \"Mars/Base\"");
    }
}

#[test]
fn headers_rename_and_default_as_pico() {
    let mut opts = MetaOptions::default();
    opts.headers.push(("Hero Image".into(), "hero".into()));
    let meta = parse_with(
        "---\nHero Image: a.png\nZed: 1\nAuthor: ~\nTemplate:\n---\n",
        &opts,
    )
    .unwrap()
    .meta;
    assert_eq!(meta["hero"], "a.png");
    assert!(!meta.contains_key("Hero Image"));
    assert_eq!(meta["author"], "");
    assert_eq!(meta["template"], "");
    // A null value under the registered name is left there, as in Pico.
    assert_eq!(meta["Author"], Value::Null);
    assert_eq!(meta.keys().next().unwrap(), "Zed");
}

#[test]
fn types_and_key_order_are_kept() {
    let meta = parse("---\nz: [1, true, 2.5]\ny: {b: 1, a: ~, 3: x}\nx: '1'\n---\n").meta;
    assert_eq!(meta["z"], json!([1, true, 2.5]));
    assert_eq!(meta["y"].to_string(), r#"{"b":1,"a":null,"3":"x"}"#);
    assert_eq!(meta["x"], "1");
    let keys: Vec<&String> = meta.keys().take(3).collect();
    assert_eq!(keys, ["z", "y", "x"]);
}

#[test]
fn a_block_that_is_not_a_map() {
    assert_eq!(parse("---\nHello\n---\n").meta["title"], "Hello");
    assert_eq!(parse("---\n- a\n---\n").meta["0"], "a");
    assert_eq!(parse("---\nfalse\n---\n").meta["title"], "");
}

/// Runs `raw`, which must fail quickly.
fn rejected(raw: &str) -> String {
    let start = Instant::now();
    let e = error(raw);
    let took = start.elapsed();
    assert!(took < Duration::from_secs(3), "{took:?}: {e}");
    assert!(e.starts_with("a.md:"), "{e}");
    e
}

#[test]
fn deeply_nested_yaml_is_an_error() {
    for open in ["[", "{a: ", "- "] {
        rejected(&format!("---\na:\n {}\n---\n", open.repeat(10_000)));
    }
    let e = rejected(&format!("---\na: {}\n---\n", "[".repeat(2_000_000)));
    assert!(e.contains("too large"), "{e}");
    for open in ["[", "{a: "] {
        let e = rejected(&format!(
            "---\na: {}\n---\n",
            open.repeat(60_000 / open.len())
        ));
        assert!(e.contains("brackets"), "{e}");
    }
    // The worst that is let through to the parser.
    let padding = "x, ".repeat(20_000);
    rejected(&format!("---\na: {}{padding}\n---\n", "[".repeat(1_000)));
}

#[test]
fn alias_heavy_yaml_is_an_error() {
    let mut bomb = String::from("a: &a [x,x,x,x,x,x,x,x,x]\n");
    for (from, to) in "abcdefgh".chars().zip("bcdefghi".chars()) {
        let aliases = vec![format!("*{from}"); 9].join(",");
        bomb += &format!("{to}: &{to} [{aliases}]\n");
    }
    rejected(&format!("---\n{bomb}---\n"));
    let big = format!(
        "a: &a '{}'\nb: [{}]\n",
        "x".repeat(30_000),
        vec!["*a"; 5_000].join(",")
    );
    let e = rejected(&format!("---\n{big}---\n"));
    assert!(e.contains("too large"), "{e}");
}

#[test]
fn many_percent_values_do_not_hang() {
    let raw: String = (0..4_000).map(|n| format!("k{n}: %x\n")).collect();
    rejected(&format!("---\n{raw}---\n"));
}

#[test]
fn plain_values_pico_accepts() {
    for (line, value) in [
        ("Title: Foo: Bar", "Foo: Bar"),
        ("Title: Our motto: be kind", "Our motto: be kind"),
        ("Title: Foo:", "Foo:"),
        ("Title: @handle", "@handle"),
        ("Title: `tick", "`tick"),
        ("Title: - dash", "- dash"),
        ("Title: Foo: Bar # c", "Foo: Bar"),
        ("Title: > quote", "> quote"),
        ("Title: | pipe", "| pipe"),
        ("Title: , x", ", x"),
        ("Title: ] x", "] x"),
        ("Title: } x", "} x"),
        ("Title: ? x", "? x"),
        ("Title: Bob's: best", "Bob's: best"),
    ] {
        for end in ["\n", "\r\n"] {
            let raw = format!("---{end}{line}{end}Author: a{end}---{end}");
            assert_eq!(parse(&raw).meta["title"], value, "{raw:?}");
        }
    }
    let meta = parse(
        "---\na:\n  b: c: d\n  e: 1\nl:\n  - k: v: w\n    j: 1\n  - @h\n\"q: k\": v: w\n---\n",
    )
    .meta;
    assert_eq!(meta["a"], json!({"b": "c: d", "e": 1}));
    assert_eq!(meta["l"], json!([{"k": "v: w", "j": 1}, "@h"]));
    assert_eq!(meta["q: k"], "v: w");
}

#[test]
fn broken_structure_stays_an_error() {
    // Symfony rejects each of these too.
    for yaml in [
        "a: b: c\n  d: e",
        "a: b: c\n  more",
        "a: @x\n  more",
        "a: {\n  b: c: d\n}",
        "a: \"x\" y: z",
        "a: *nope: x",
        "Title: Hi\n  bad: a: b",
        "a: 'x: y",
        "a: b\n c: d",
        "- a\nb: c: d",
    ] {
        let e = error(&format!("---\n{yaml}\n---\n"));
        assert!(e.starts_with("a.md:"), "{yaml:?}: {e}");
    }
}

#[test]
fn errors_name_one_line() {
    for raw in [
        "---\nTitle: Hi\n  bad: [\n---\n",
        "---\na: 'x\n---\n",
        "---\na: 1\nb: \"c\" d\n---\n",
    ] {
        let e = error(raw);
        assert!(!e.contains(" at line ") && !e.contains(" column "), "{e}");
    }
}

#[test]
fn unquoted_dates_at_any_depth() {
    let meta = parse(
        "---\nEvents:\n  - date: 2020-01-02\n    name: 2020-01-02 # c\n\
         z: [1, {a: 2020-01-02}]\n\"Date\": 2020-01-02\nnext:\n  2020-01-02\n\
         one: &d 2020-01-02\ntwo: *d\né: [é, 2020-01-02]\n2020-01-02: key\n---\n",
    )
    .meta;
    assert_eq!(meta["Events"], json!([{"date": JAN_2, "name": JAN_2}]));
    assert_eq!(meta["z"], json!([1, {"a": JAN_2}]));
    assert_eq!(meta["date"], "2020-01-02");
    assert_eq!(meta["time"], JAN_2);
    for key in ["next", "one", "two"] {
        assert_eq!(meta[key], JAN_2, "{key}");
    }
    assert_eq!(meta["é"], json!(["é", JAN_2]));
    assert_eq!(meta["1577923200"], "key");
}

#[test]
fn quoted_and_block_dates_stay_text() {
    let meta = parse(
        "---\na: '2020-01-02'\nb: [\"2020-01-02\"]\nc: |\n  d: 2020-01-02\n  2020-01-02\n\
         e: >-\n  2020-01-02\nf: !!str 2020-01-02\n---\n",
    )
    .meta;
    assert_eq!(meta["a"], "2020-01-02");
    assert_eq!(meta["b"], json!(["2020-01-02"]));
    assert_eq!(meta["c"], "d: 2020-01-02\n2020-01-02\n");
    assert_eq!(meta["e"], "2020-01-02");
    assert_eq!(meta["f"], "2020-01-02");
}

#[test]
fn more_date_formats() {
    // The times real `strtotime` gives.
    let at = |hours: i64, minutes: i64| JAN_2 + hours * 3600 + minutes * 60;
    for (date, time) in [
        ("01/02/20", JAN_2),
        ("01/02/70", 86_400),
        ("2-Jan-2020", JAN_2),
        ("2-Jan-20", JAN_2),
        ("Jan. 2, 2020", JAN_2),
        ("2 Jan. 2020", JAN_2),
        ("2 Sept 2020", 1_599_004_800),
        ("Sept 2, 2020", 1_599_004_800),
        ("2020-01-02 10am", at(10, 0)),
        ("2020-01-02 10 pm", at(22, 0)),
        ("2020-01-02 10:30 EST", at(15, 30)),
        ("2020-01-02 10:30 EDT", at(14, 30)),
        ("2020-01-02 10:30 CST", at(16, 30)),
        ("2020-01-02 10:30 PDT", at(17, 30)),
        ("2020-01-02 10:30 BST", at(9, 30)),
        ("2020-01-02 10:30 CEST", at(8, 30)),
        ("2020-01-02 10:30 IST", at(8, 30)),
        ("2020-01-02 10:30 Europe/London", at(10, 30)),
        ("2020-01-02 10:30 Asia/Tokyo", at(1, 30)),
    ] {
        let p = parse(&format!("---\nDate: {date}\n---\n"));
        assert_eq!(p.meta["time"], json!(time), "{date}");
        assert_eq!(p.meta["date"], date);
        assert!(p.warnings.is_empty(), "{date}: {:?}", p.warnings);
    }
}

#[test]
fn an_unreadable_date_warns() {
    for (yaml, line, date) in [
        ("Date: soon", 2, "soon"),
        ("Title: x\nDate: 'next week'", 3, "next week"),
        ("Title: x\n\"date\": 2020", 0, ""),
        ("a:\n  date: 1\ndate: 12.5", 4, "12.5"),
        ("Title: x\nDate: 2020-13-01", 3, "2020-13-01"),
        ("x:\n  - 2020-01-40", 3, "2020-01-40"),
        ("Date: 1970-01-01 00:00", 0, ""),
        ("Date: soon\nTime: 5", 0, ""),
    ] {
        let p = parse(&format!("---\n{yaml}\n---\nbody"));
        assert_eq!(p.body, "body");
        if line == 0 {
            assert!(p.warnings.is_empty(), "{yaml}: {:?}", p.warnings);
        } else {
            let warning = format!("a.md:{line}: cannot read the date \"{date}\"");
            assert_eq!(p.warnings, [warning], "{yaml}");
            assert_eq!(p.meta["time"], "");
        }
    }
    let mut opts = MetaOptions::default();
    opts.headers.retain(|(_, key)| key != "date");
    opts.headers.push(("Published".into(), "date".into()));
    let p = parse_with("---\nTitle: x\nPublished: soon\n---\n", &opts).unwrap();
    assert_eq!(p.warnings, ["a.md:3: cannot read the date \"soon\""]);
}

/// Each quoted value costs more parses, which must not add up to seconds.
#[test]
fn quoting_many_values_in_a_big_block_is_bounded() {
    let fixes: String = (0..101).map(|n| format!("k{n}: %x\n")).collect();
    for depth in [1, 126] {
        let (open, close) = ("[".repeat(depth), "]".repeat(depth));
        let padding = "x, ".repeat(20_500);
        rejected(&format!("---\na: {open}{padding}{close}\n{fixes}---\n"));
    }
}

#[test]
fn a_hundred_values_needing_quotes_load() {
    let yaml: String = (0..100)
        .map(|n| format!("key{n}: Our motto number {n}: be kind to all\n"))
        .collect();
    assert!(yaml.len() > 4_000, "{}", yaml.len());
    let meta = parse(&format!("---\n{yaml}---\n")).meta;
    assert_eq!(meta["key99"], "Our motto number 99: be kind to all");
}

#[test]
fn aliased_lists_and_maps_are_not_copied_out() {
    let list = format!("a: &a [{}]", vec!["1"; 16_000].join(","));
    let entries: Vec<String> = (0..4_000).map(|n| format!("{n}: 1")).collect();
    let map = format!("a: &a {{{}}}", entries.join(", "));
    for anchor in [list, map] {
        let aliases = vec!["*a"; 5_000].join(",");
        let e = rejected(&format!("---\n{anchor}\nb: [{aliases}]\n---\n"));
        assert!(e.contains("too large"), "{e}");
    }
}

#[test]
fn a_reserved_item_ending_in_a_colon_is_an_error() {
    let e = error("---\nl:\n  - @k:\n---\n");
    assert!(e.starts_with("a.md:3:"), "{e}");
}

#[test]
fn only_one_am_or_pm() {
    for date in ["2020-01-02 10am pm", "2020-01-02 10:00 pm am"] {
        let p = parse(&format!("---\nDate: {date}\n---\n"));
        assert_eq!(p.meta["time"], "", "{date}");
        assert_eq!(p.warnings.len(), 1, "{date}");
    }
}

/// Every pass over a text copies its aliases out again.
#[test]
fn quoting_beside_aliases_is_bounded() {
    let fixes: String = (0..101).map(|n| format!("k{n}: %x\n")).collect();
    for (items, copies) in [(1_000, 1_000), (4_000, 250)] {
        let list = vec!["1"; items].join(",");
        let aliases = vec!["*a"; copies].join(",");
        let e = rejected(&format!(
            "---\na: &a [{list}]\nb: [{aliases}]\n{fixes}---\n"
        ));
        assert!(e.contains("too large"), "{e}");
        assert!(!e.starts_with("a.md:1:"), "{e}");
    }
}

/// A number is read again from its digits each time it is copied.
#[test]
fn long_numbers_are_charged_by_length() {
    let digits = format!("{}1", "0".repeat(40_000));
    let aliases = vec!["*a"; 3_000].join(",");
    for number in [
        format!("0x{digits}"),
        format!("!!int \"0x{}\\\n  {digits}\"", "0".repeat(10)),
    ] {
        let e = rejected(&format!("---\na: &a {number}\nb: [{aliases}]\n---\n"));
        assert!(e.contains("too large"), "{e}");
    }
}

#[test]
fn an_ordinary_page_with_aliases_and_quoted_values_loads() {
    let tags: Vec<String> = (0..50).map(|n| format!("tag{n}")).collect();
    let data = "Ab3+".repeat(2_000);
    let raw = format!(
        "---\nTitle: Hello: world\ntags: &t [{}]\nalso: *t\nagain: *t\nsizes: &s [1, 2.5, 300]\n\
         more: *s\nimage: data:image/png;base64,{data}\nDescription: %site_title%: docs\n---\n",
        tags.join(", ")
    );
    let meta = parse(&raw).meta;
    assert_eq!(meta["title"], "Hello: world");
    assert_eq!(meta["again"][49], "tag49");
    assert_eq!(meta["more"], json!([1, 2.5, 300]));
}

/// A tag directive's prefix is copied onto every tag as the text is loaded.
#[test]
fn tag_prefixes_are_charged_for_each_tag() {
    let prefix = "y".repeat(30_000);
    let tags = "!e!x 1,".repeat(4_000);
    let fixes: String = (0..101).map(|n| format!("k{n}: %x\n")).collect();
    for end in ["\n", "\r"] {
        let raw = format!("/*\n%TAG !e! x{prefix}{end}---\na: [{tags}1]\n{fixes}*/\n");
        let e = rejected(&raw);
        assert!(e.contains("too large"), "{e}");
    }
    let meta = parse("/*\n%TAG !e! tag:example.com,2020:\n---\nTitle: !e!x Hi\n*/\n").meta;
    assert_eq!(meta["title"], "Hi");
}
