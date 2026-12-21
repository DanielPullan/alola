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
    let e = error("/*\nTitle: Hi\nDesc: a: b\n*/\n");
    assert!(e.starts_with("a.md:3:"), "{e}");
}

#[test]
fn percent_values_are_accepted() {
    let p = parse("---\nTitle: %site_title% docs\n---\n");
    assert_eq!(p.meta["title"], "%site_title% docs");
    let e = error("---\nTitle: %a%\nb: c: d\n---\n");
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
    assert!(start.elapsed() < Duration::from_secs(20), "{e}");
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
