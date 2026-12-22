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

/// The values are PHP's.
#[test]
fn odd_dates_as_pico() {
    let rows = [
        ("UTC", "Date: +5", json!([5, "", ""])),
        ("UTC", "Date: 1467849600.0", json!([1467849600, "", ""])),
        (
            "UTC",
            "Time: 1e3",
            json!([
                "1970-01-01 00:16:40",
                1000,
                "01/01/70|1970|70|19|1970|70|1970-01-01|Jan  1 00:16:40 1970"
            ]),
        ),
        (
            "UTC",
            "Date: 0000-00-00",
            json!([
                "-0001-11-30",
                -62169984000_i64,
                "11/30/99|-1|99|-1|-1|99|-1-11-30|Nov 30 00:00:00 -1"
            ]),
        ),
        (
            "UTC",
            "Date: 0000-01-01",
            json!([
                "0000-01-01",
                -62167219200_i64,
                "01/01/00|0|00|0|-1|99|0-01-01|Jan  1 00:00:00 0"
            ]),
        ),
        (
            "UTC",
            r#"Date: "0000-00-00""#,
            json!([
                "0000-00-00",
                -62169984000_i64,
                "11/30/99|-1|99|-1|-1|99|-1-11-30|Nov 30 00:00:00 -1"
            ]),
        ),
        (
            "UTC",
            "Date: '@1467849600.123456'",
            json!([
                "@1467849600.123456",
                1467849600,
                "07/07/16|2016|16|20|2016|16|2016-07-07|Jul  7 00:00:00 2016"
            ]),
        ),
        (
            "UTC",
            "Date: Jul 7 10.30.15 2016",
            json!(["Jul 7 10.30.15 2016", "", ""]),
        ),
        (
            "UTC",
            r#"Date: "0099-01-01""#,
            json!([
                "0099-01-01",
                -59042995200_i64,
                "01/01/99|99|99|0|99|99|99-01-01|Jan  1 00:00:00 99"
            ]),
        ),
        (
            "UTC",
            r#"Date: "-0099-03-04""#,
            json!([
                "-0099-03-04",
                -65286000000_i64,
                "03/04/01|-99|01|-1|-99|01|-99-03-04|Mar  4 00:00:00 -99"
            ]),
        ),
        (
            "UTC",
            "Date: 0999-12-31",
            json!([
                "0999-12-31",
                -30610310400_i64,
                "12/31/99|999|99|9|1000|00|999-12-31|Dec 31 00:00:00 999"
            ]),
        ),
        ("Europe/London", "Date: +5", json!([5, "", ""])),
        (
            "Europe/London",
            "Date: 1467849600.0",
            json!([1467849600, "", ""]),
        ),
        (
            "Europe/London",
            "Time: 1e3",
            json!([
                "1970-01-01 01:16:40",
                1000,
                "01/01/70|1970|70|19|1970|70|1970-01-01|Jan  1 01:16:40 1970"
            ]),
        ),
        (
            "Europe/London",
            "Date: 0000-00-00",
            json!([
                "-0001-11-29 23:58:45",
                -62169984000_i64,
                "11/29/99|-1|99|-1|-1|99|-1-11-29|Nov 29 23:58:45 -1"
            ]),
        ),
        (
            "Europe/London",
            "Date: 0000-01-01",
            json!([
                "-0001-12-31 23:58:45",
                -62167219200_i64,
                "12/31/99|-1|99|-1|-1|99|-1-12-31|Dec 31 23:58:45 -1"
            ]),
        ),
        (
            "Europe/London",
            r#"Date: "0000-00-00""#,
            json!([
                "0000-00-00",
                -62169983925_i64,
                "11/30/99|-1|99|-1|-1|99|-1-11-30|Nov 30 00:00:00 -1"
            ]),
        ),
        (
            "Europe/London",
            "Date: '@1467849600.123456'",
            json!([
                "@1467849600.123456",
                1467849600,
                "07/07/16|2016|16|20|2016|16|2016-07-07|Jul  7 01:00:00 2016"
            ]),
        ),
        (
            "Europe/London",
            "Date: Jul 7 10.30.15 2016",
            json!(["Jul 7 10.30.15 2016", "", ""]),
        ),
        (
            "Europe/London",
            r#"Date: "0099-01-01""#,
            json!([
                "0099-01-01",
                -59042995125_i64,
                "01/01/99|99|99|0|99|99|99-01-01|Jan  1 00:00:00 99"
            ]),
        ),
        (
            "Europe/London",
            r#"Date: "-0099-03-04""#,
            json!([
                "-0099-03-04",
                -65285999925_i64,
                "03/04/01|-99|01|-1|-99|01|-99-03-04|Mar  4 00:00:00 -99"
            ]),
        ),
        (
            "Europe/London",
            "Date: 0999-12-31",
            json!([
                "0999-12-30 23:58:45",
                -30610310400_i64,
                "12/30/99|999|99|9|1000|00|999-12-30|Dec 30 23:58:45 999"
            ]),
        ),
        ("America/New_York", "Date: +5", json!([5, "", ""])),
        (
            "America/New_York",
            "Date: 1467849600.0",
            json!([1467849600, "", ""]),
        ),
        (
            "America/New_York",
            "Time: 1e3",
            json!([
                "1969-12-31 19:16:40",
                1000,
                "12/31/69|1969|69|19|1970|70|1969-12-31|Dec 31 19:16:40 1969"
            ]),
        ),
        (
            "America/New_York",
            "Date: 0000-00-00",
            json!([
                "-0001-11-29 19:03:58",
                -62169984000_i64,
                "11/29/99|-1|99|-1|-1|99|-1-11-29|Nov 29 19:03:58 -1"
            ]),
        ),
        (
            "America/New_York",
            "Date: 0000-01-01",
            json!([
                "-0001-12-31 19:03:58",
                -62167219200_i64,
                "12/31/99|-1|99|-1|-1|99|-1-12-31|Dec 31 19:03:58 -1"
            ]),
        ),
        (
            "America/New_York",
            r#"Date: "0000-00-00""#,
            json!([
                "0000-00-00",
                -62169966238_i64,
                "11/30/99|-1|99|-1|-1|99|-1-11-30|Nov 30 00:00:00 -1"
            ]),
        ),
        (
            "America/New_York",
            "Date: '@1467849600.123456'",
            json!([
                "@1467849600.123456",
                1467849600,
                "07/06/16|2016|16|20|2016|16|2016-07-06|Jul  6 20:00:00 2016"
            ]),
        ),
        (
            "America/New_York",
            "Date: Jul 7 10.30.15 2016",
            json!(["Jul 7 10.30.15 2016", "", ""]),
        ),
        (
            "America/New_York",
            r#"Date: "0099-01-01""#,
            json!([
                "0099-01-01",
                -59042977438_i64,
                "01/01/99|99|99|0|99|99|99-01-01|Jan  1 00:00:00 99"
            ]),
        ),
        (
            "America/New_York",
            r#"Date: "-0099-03-04""#,
            json!([
                "-0099-03-04",
                -65285982238_i64,
                "03/04/01|-99|01|-1|-99|01|-99-03-04|Mar  4 00:00:00 -99"
            ]),
        ),
        (
            "America/New_York",
            "Date: 0999-12-31",
            json!([
                "0999-12-30 19:03:58",
                -30610310400_i64,
                "12/30/99|999|99|9|1000|00|999-12-30|Dec 30 19:03:58 999"
            ]),
        ),
    ];
    for (zone, yaml, wanted) in rows {
        let opts = MetaOptions {
            date_format: "%D|%Y|%y|%C|%G|%g|%F|%b %e %H:%M:%S %Y".into(),
            ..in_zone(zone)
        };
        assert_eq!(json!(dates(yaml, &opts)), wanted, "{zone} {yaml}");
    }
}

/// Pico only takes whole numbers for a time. Another number is a text to it.
#[test]
fn a_float_is_read_as_a_date() {
    let opts = MetaOptions {
        now: Some(1_797_951_845),
        ..in_zone("Europe/London")
    };
    for (yaml, date, time) in [
        ("1e3", 1000, 1_797_933_600),
        ("1,000", 1000, 1_797_933_600),
        ("2016.0", 2016, 1_797_970_560),
    ] {
        let page = parse_with(&format!("---\nDate: {yaml}\n---\n"), &opts).unwrap();
        assert_eq!(page.meta["date"], date, "{yaml}");
        assert_eq!(page.meta["time"], time, "{yaml}");
        let warning = format!("the date \"{date}\" is another day");
        assert!(page.warnings[0].contains(&warning), "{:?}", page.warnings);
    }
    // Everywhere else a theme sees a whole number.
    let page = parse("---\nExtra: [1e3, {a: 2.0}]\n---\n");
    assert_eq!(page.meta["Extra"], json!([1000, {"a": 2}]));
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

/// Runs `raw`, which must not take long.
fn quickly(raw: &str) -> Result<ParsedPage, ContentError> {
    let start = Instant::now();
    let result = parse_with(raw, &MetaOptions::default());
    let took = start.elapsed();
    assert!(took < Duration::from_secs(3), "{took:?}");
    result
}

/// Runs `raw`, which must fail quickly.
fn rejected(raw: &str) -> String {
    let e = quickly(raw).unwrap_err().to_string();
    assert!(e.starts_with("a.md:"), "{e}");
    e
}

#[test]
fn deeply_nested_yaml_is_an_error() {
    for open in ["[", "{a: "] {
        rejected(&format!("---\na:\n {}\n---\n", open.repeat(10_000)));
    }
    // One item, whose text is all the others.
    let items = format!("---\na:\n {}x\n---\n", "- ".repeat(10_000));
    assert!(quickly(&items).unwrap().meta["a"][0].is_string());
    let keys = (0..300).map(|n| format!("{}a:\n", " ".repeat(n)));
    let e = rejected(&format!("---\n{}---\n", keys.collect::<String>()));
    assert!(e.contains("too deep"), "{e}");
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
    let meta = quickly(&format!("---\n{raw}---\n")).unwrap().meta;
    assert_eq!(meta["k3999"], "%x");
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
    assert_eq!(meta["f"], "!!str 2020-01-02");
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
        ("Title: x\nDate: 'seven July'", 3, "seven July"),
        ("Title: x\n\"date\": 2020", 0, ""),
        ("a:\n  date: 1\ndate: 2020.5", 4, "2020.5"),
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

/// Symfony's answers are in `corpus/yaml`. These are the messages.
#[test]
fn yaml_that_symfony_refuses_or_reads_in_an_odd_way() {
    for (yaml, wanted) in [
        (
            "  a: 1",
            "2: invalid YAML: the first line can't be indented",
        ),
        ("a: x\n  more", "3: invalid YAML: this line is indented"),
        (
            "a: 1\nb:\n  - 1\n - 2",
            "5: invalid YAML: this line is indented less",
        ),
        (
            "a: 1\nb: [1,\n  2]",
            "3: invalid YAML: a bracket is not closed",
        ),
        ("a: 1\nb: \"x", "3: invalid YAML: a quote is not closed"),
        (
            "a: \"\\ud83d\"",
            "2: invalid YAML: \"\\ud83d\" is no character",
        ),
        ("a: 1\nb", "3: invalid YAML: this is no `key: value`"),
        (
            "# c\na:\n  # c\n  b: *x",
            "5: invalid YAML: nothing before this has",
        ),
        ("\ta: 1", "2: invalid YAML: a tab"),
    ] {
        let e = error(&format!("---\n{yaml}\n---\n"));
        assert!(e.starts_with(&format!("a.md:{wanted}")), "{yaml}: {e}");
    }
    for (yaml, wanted, warning) in [
        (
            "Extra: !foo some words",
            json!({"Extra": "!foo some words"}),
            None,
        ),
        (
            "a: 1\nb: {My Logo: x}",
            json!({"a": 1, "b": {"My": "Logo: x"}}),
            Some("a.md:3: in braces a name ends at the first space"),
        ),
        ("a: |\nb: 1", json!({"a": "\n", "b": 1}), None),
        (
            "--- x\na: 1",
            json!({"a": 1}),
            Some("a.md:2: what follows `---`"),
        ),
    ] {
        let p = parse(&format!("---\n{yaml}\n---\n"));
        for (key, value) in wanted.as_object().unwrap() {
            assert_eq!(p.meta[key], *value, "{yaml}");
        }
        assert_eq!(p.warnings.len(), usize::from(warning.is_some()), "{yaml}");
        assert!(warning.is_none_or(|start| p.warnings[0].starts_with(start)));
    }
}

/// As PHP 7.4.33 reads them in UTC on 2026-12-22 at 15:04:05.
#[test]
fn a_date_that_moves_warns() {
    let opts = MetaOptions {
        now: Some(1_797_951_845),
        ..MetaOptions::default()
    };
    let example = "2020-01-31 or 2020-01-31 10:30";
    let clock = ", which Alola works out once a minute";
    for (date, time, often, meant) in [
        ("7 July, 2016", 1_783_455_360, "", "2016-07-07"),
        ("7 July", 1_783_382_400, "", example),
        ("next week", 1_798_470_245, clock, example),
        ("tomorrow", 1_797_984_000, "", example),
        ("'2016'", 1_797_970_560, "", example),
        ("12.5", 1_797_941_100, "", example),
    ] {
        let p = parse_with(&format!("---\nTitle: x\nDate: {date}\n---\n"), &opts).unwrap();
        assert_eq!(p.meta["time"], time, "{date}");
        let date = date.trim_matches('\'');
        let warning = format!(
            "a.md:3: to Pico the date \"{date}\" is another day: PHP counts it from the present, so \
             it moves with the clock{often} (hint: write it like {meant})"
        );
        assert_eq!(p.warnings, [warning]);
    }
}

#[test]
fn quoting_many_values_in_a_big_block_is_bounded() {
    let fixes: String = (0..101).map(|n| format!("k{n}: %x\n")).collect();
    for depth in [1, 126] {
        let (open, close) = ("[".repeat(depth), "]".repeat(depth));
        let padding = "x, ".repeat(20_500);
        let raw = format!("---\na: {open}{padding}{close}\n{fixes}---\n");
        assert_eq!(quickly(&raw).unwrap().meta["k100"], "%x");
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
fn a_reserved_item_ending_in_a_colon_is_a_key() {
    let meta = parse("---\nl:\n  - @k:\n---\n").meta;
    assert_eq!(meta["l"], json!([{"@k": null}]));
}

#[test]
fn only_one_am_or_pm() {
    for date in ["2020-01-02 10am pm", "2020-01-02 10:00 pm am"] {
        let p = parse(&format!("---\nDate: {date}\n---\n"));
        assert_eq!(p.meta["time"], "", "{date}");
        assert_eq!(p.warnings.len(), 1, "{date}");
    }
}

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

/// A number is read once, however often it is copied.
#[test]
fn long_numbers_are_read_once() {
    let zeros = "0".repeat(40_000);
    let aliases = vec!["*a"; 3_000].join(",");
    let raw = format!("---\na: &a 0x{zeros}1\nb: [{aliases}]\n---\n");
    assert_eq!(quickly(&raw).unwrap().meta["b"][2_999], 1);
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

/// Text with a digit in it must not count against numbers elsewhere.
#[test]
fn ordinary_lists_load_beside_long_words() {
    let entries: String = (0..700)
        .map(|n| format!("  - {{src: photo{n}.jpg, w: 640, h: 480, n: {n}}}\n"))
        .collect();
    let notes: String = (0..10)
        .map(|n| format!("note{n}: Opening hours: 9 to 5\n"))
        .collect();
    let hash = "3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855e";
    for word in [
        hash.to_string(),
        "123e4567-e89b-12d3-a456-426614174000".into(),
        format!("https://example.com/files/{hash}/photo.jpg"),
    ] {
        let raw = format!(
            "---\nlist:\n{entries}s: &s [320, 640, 1280]\nt: *s\nu: *s\nword: {word}\n{notes}---\n"
        );
        assert!(raw.len() > 30_000, "{}", raw.len());
        let meta = parse(&raw).meta;
        assert_eq!(meta["list"][699]["n"], 699);
        assert_eq!(meta["u"], json!([320, 640, 1280]));
        assert_eq!(meta["word"], word);
        assert_eq!(meta["note9"], "Opening hours: 9 to 5");
    }
    // About 5 KB with one long token.
    let entries = &entries[..entries[..4_000].rfind('\n').unwrap() + 1];
    let token = "a1b2c3d4".repeat(100);
    let raw = format!("---\nlist:\n{entries}token: {token}\n{notes}---\n");
    let meta = parse(&raw).meta;
    assert_eq!(meta["token"], token);
    assert_eq!(meta["note0"], "Opening hours: 9 to 5");
}

#[test]
fn numbers_as_symfony_reads_them() {
    for (text, value) in [
        ("0", json!(0)),
        ("12", json!(12)),
        ("-12", json!(-12)),
        ("010", json!(8)),
        ("-010", json!(8)),
        ("0123456789", json!(342391)),
        ("0x1F", json!(31)),
        ("1.10", json!(1.1)),
        ("+12", json!(12)),
        ("1e3", json!(1000)),
        ("1,000", json!(1000)),
        ("2.0", json!(2)),
        ("-1,234.5", json!(-1234.5)),
        ("9223372036854775807", json!(i64::MAX)),
        // Too long for a whole number, so PHP keeps the text.
        ("9223372036854775808", json!("9223372036854775808")),
        ("1_000", json!("1_000")),
        ("0o17", json!("0o17")),
        ("0b11", json!("0b11")),
        ("+inf", json!("+inf")),
        ("1.2.3", json!("1.2.3")),
        ("5 apples", json!("5 apples")),
        ("yes", json!("yes")),
        ("TRUE", json!(true)),
        ("Null", Value::Null),
        ("'010'", json!("010")),
        ("!!str 010", json!("!!str 010")),
        ("!str 010", json!("010")),
        ("!!float 5", json!(5)),
    ] {
        let meta = parse(&format!("---\nx: {text}\n---\n")).meta;
        assert_eq!(meta["x"], value, "{text}");
    }
}

#[test]
fn an_exclamation_mark_starts_text() {
    let meta = parse("---\nTitle: !Hello World\nl: [!a, !b c]\n---\n").meta;
    assert_eq!(meta["title"], "!Hello World");
    assert_eq!(meta["l"], json!(["!a", "!b c"]));
}

#[test]
fn the_first_of_two_keys_wins_with_a_warning() {
    let p = parse("---\na: 1\nb: ~\na: 2\nb: 3\nm: {c: 1, c: 2}\n---\n");
    assert_eq!(p.meta["a"], 1);
    // One without a value does not count.
    assert_eq!(p.meta["b"], 3);
    assert_eq!(p.meta["m"], json!({"c": 1}));
    assert_eq!(
        p.warnings,
        [
            "a.md:4: \"a\" is given twice, so only the first is used",
            "a.md:6: \"c\" is given twice, so only the first is used",
        ]
    );
    let p = parse("---\na: 1\na: 2\na: 3\nm: {a: 1, a: 2, a: 3}\n---\n");
    let twice = "\"a\" is given twice, so only the first is used";
    assert_eq!(
        p.warnings,
        [format!("a.md:3: {twice} (also on lines 4 and 5)")]
    );
}

#[test]
fn merge_keys() {
    let meta = parse(
        "---\nbase: &b {x: 1, y: 2}\nmore: &m {y: 3, z: 4}\none:\n  x: 0\n  <<: *b\n  y: 5\n\
         two: {<<: [*b, *m], w: 6}\n---\n",
    )
    .meta;
    assert_eq!(meta["one"], json!({"x": 0, "y": 5}));
    assert_eq!(meta["two"], json!({"x": 1, "y": 2, "z": 4, "w": 6}));
    let e = error("---\na:\n  <<: text\n---\n");
    assert!(e.starts_with("a.md:3:"), "{e}");
}

#[test]
fn aliases_cannot_loop_or_nest_without_end() {
    let e = rejected("---\na: &a [1, *a]\n---\n");
    assert!(e.starts_with("a.md:2:"), "{e}");
    // Each list is shallow, but holds the one before.
    let (open, close) = ("[".repeat(50), "]".repeat(50));
    let mut yaml = String::from("k0: &k0 1\n");
    for n in 1..400 {
        yaml += &format!("k{n}: &k{n} {open}*k{}{close}\n", n - 1);
    }
    let e = rejected(&format!("---\n{yaml}---\n"));
    assert!(e.starts_with("a.md:5:") && e.contains("deep"), "{e}");
}

#[test]
fn quoting_leaves_other_text_alone() {
    // Lines which carry on a value are not keys and values of their own.
    let meta = parse(
        "---\na: @x\nb: |\n  c: d: e\n  - @f\ng: &g\n  h: i: j\nk: # note: @l\n  m: @n\n\
         o: &p q: r\n---\n",
    )
    .meta;
    assert_eq!(meta["a"], "@x");
    assert_eq!(meta["b"], "c: d: e\n- @f\n");
    assert_eq!(meta["g"], json!({"h": "i: j"}));
    assert_eq!(meta["k"], json!({"m": "@n"}));
    assert_eq!(meta["o"], "q: r");
}

#[test]
fn many_brackets_in_text_or_short_lists_load() {
    let raw: String = (0..1_500).map(|n| format!("k{n}: [{{a: 1}}]\n")).collect();
    let meta = parse(&format!("---\n{raw}---\n")).meta;
    assert_eq!(meta["k1499"], json!([{"a": 1}]));
}

#[test]
fn only_one_document() {
    let e = error("/*\na: 1\n---\nb: 2\n*/\n");
    assert!(e.starts_with("a.md:3:"), "{e}");
}

#[test]
fn broken_brackets_are_not_read_as_values() {
    for yaml in [
        "{\n  \"a\": \"b\",\n  \"title\": @x,\n}",
        "{\n  width: %50,\n}",
        "l:\n  [\n  a: @x,\n  ]",
        "l: [\n  a: @x,\n]",
    ] {
        error(&format!("---\n{yaml}\n---\n"));
    }
}

#[test]
fn nested_anchors_are_counted_once_each() {
    let open: String = (0..100)
        .map(|n| format!("{}a: &a{n}\n", " ".repeat(n)))
        .collect();
    let raw = format!("---\n{open}{}x: 1\nb: *a99\n---\n", " ".repeat(100));
    assert_eq!(parse(&raw).meta["b"], json!({"x": 1}));
}
