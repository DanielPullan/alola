//! Markdown that Alola shows otherwise than Pico gives a warning.

mod support;

use std::fmt::Write as _;

use alola::site::Site;
use support::{folder, get, site};

/// What each form is called in the warnings.
const ATTRIBUTE: &str = "`markdown=\"1\"`";
const BLANK: &str = "blank line inside an HTML element";
const AFTER: &str = "straight after an HTML element";
const ESCAPED: &str = "HTML shown as text";
const ABBREVIATION: &str = "abbreviation";
const NO_SPACE: &str = "without a space";
const HASH: &str = "ends with `#`";
const LINK: &str = "after a link or image";
const TILDE: &str = "`~one~`";
const BACKSLASH: &str = "`\\` at the end of a line";
const TABLE: &str = "table straight after";
const ADDRESS: &str = "bare address";

const ALL: [&str; 12] = [
    ATTRIBUTE,
    BLANK,
    AFTER,
    ESCAPED,
    ABBREVIATION,
    NO_SPACE,
    HASH,
    LINK,
    TILDE,
    BACKSLASH,
    TABLE,
    ADDRESS,
];

/// The lines and forms found in a page `a` whose text starts on line 1.
fn found_with(text: &str, config: &str) -> Vec<(usize, &'static str)> {
    let site = site(&[("content/a.md", text), ("config/config.yml", config)]);
    let mut found: Vec<(usize, &str)> = site
        .warnings
        .iter()
        .map(|warning| {
            let place = warning.split_once("content/a.md:");
            let (_, rest) = place.unwrap_or_else(|| panic!("no place in {warning}"));
            let (line, rest) = rest.split_once(": ").unwrap();
            let mut names = ALL.iter().filter(|name| rest.contains(**name));
            let name = names.next().unwrap_or_else(|| panic!("what is {rest}"));
            assert_eq!(names.next(), None, "{rest}");
            (line.parse().unwrap(), *name)
        })
        .collect();
    found.sort();
    found
}

fn check(config: &str, rows: &[(&str, &[(usize, &'static str)])]) {
    let mut wrong = String::new();
    for (text, wanted) in rows {
        let found = found_with(text, config);
        if found != *wanted {
            let _ = writeln!(wrong, "{text:?}\n  want {wanted:?}\n  got  {found:?}");
        }
    }
    assert!(wrong.is_empty(), "{wrong}");
}

#[test]
fn each_form_is_found_on_its_line() {
    check(
        "",
        &[
            (
                "a\n\n<div markdown=\"1\">\n**b**\n</div>",
                &[(3, ATTRIBUTE)],
            ),
            ("<div>\n<p markdown='1'>b</p>\n</div>", &[(2, ATTRIBUTE)]),
            (
                "- a\n\n  <section markdown=1>\n  b\n  </section>",
                &[(3, ATTRIBUTE)],
            ),
            (
                "<div>\n<div class=\"a\"\n  markdown=\"1\">\nb\n</div>\n</div>",
                &[(2, ATTRIBUTE)],
            ),
            ("The HTML\n\n*[HTML]: Hyper Text", &[(3, ABBREVIATION)]),
            ("text\n*[HTML]: Hyper *Text*", &[(2, ABBREVIATION)]),
            ("#NoSpace", &[(1, NO_SPACE)]),
            ("text\n##No *space*\nmore", &[(2, NO_SPACE)]),
            ("> a\n> #b", &[(2, NO_SPACE)]),
            ("- a\n- #b", &[(2, NO_SPACE)]),
            ("x[^1]\n\n[^1]: #b", &[(3, NO_SPACE)]),
            ("[r]: /x\n#b [r]", &[(2, NO_SPACE)]),
            ("# C#", &[(1, HASH)]),
            ("a\n\n# C \\#", &[(3, HASH)]),
            ("[a](b){.c}", &[(1, LINK)]),
            ("*x\n[a](b) {#c .d}*", &[(2, LINK)]),
            ("[a][1]{.c}\n\n[1]: /b", &[(1, LINK)]),
            ("![\u{e9}](i.png){.c #d}", &[(1, LINK)]),
            ("# [a](b){.c} d", &[(1, LINK)]),
            ("\u{e9} ~one~", &[(1, TILDE)]),
            ("|a|\n|-|\n|~one~|", &[(3, TILDE)]),
            ("a\\\nb", &[(1, BACKSLASH)]),
            ("a\n\ntext\n|a|\n|-|\n|b|", &[(4, TABLE)]),
            ("see www.x.org", &[(1, ADDRESS)]),
            ("a\nme@x.org", &[(2, ADDRESS)]),
            ("a ftp://x.org/a", &[(1, ADDRESS)]),
            ("<div>\n\n**b**\n\n</div>", &[(3, BLANK)]),
            (
                "<div>\n<div>\n\n    <p>a</p>\n\n</div>\n</div>",
                &[(4, BLANK)],
            ),
            ("<div>\n**b**\n</div>\nafter **c**", &[(4, AFTER)]),
            ("<p>a</p>\n<p>b</p>\ntext **b**", &[(3, AFTER)]),
        ],
    );
}

#[test]
fn a_form_is_named_once_for_a_page() {
    check(
        "",
        &[
            ("#a\n\n#b\n\n~c~ ~d~", &[(1, NO_SPACE), (5, TILDE)]),
            // comrak puts footnotes at the end.
            ("x[^1]\n\n[^1]: ~b~\n\n~c~", &[(3, TILDE)]),
        ],
    );
}

#[test]
fn what_is_the_same_in_pico_gives_no_warning() {
    let same = [
        "# A\n\n## B ##\n\n#\n\n#######c\n\n\\#d\n\\#d\n\na #b\n\n#\tc",
        "## Hi {#top .big}\n\n## [a](b){.c}\n\n## [a](b) {.c} ##\n\n[a](b)\n{.c}\n\n[a](b){c}",
        "[a](b) \\{.c}\n\n{.c}\n\n<http://x.org>{.c}",
        "~~a~~ \\~b\\~ a~b",
        "a  \nb\n\nc \\\\ d\\",
        "http://x.org https://x.org <me@x.org> [www.x.org](http://www.x.org) [m](mailto:me@x.org)",
        "text\n\n|a|\n|-|\n|b|\n\n# A\n|a|\n|-|\n|b|",
        "*[a](b): c\n\n*[a]:\n\na *[HTML]: b",
        "<div>\n<p>a</p>\n\n<p>b</p>\n</div>\n\nc",
        "<div>\n**b**\n</div>\n\nafter",
        "<p>a</p>\n<p>b</p>\n\n<hr>\n\n<br>\n\n<!-- a\n\n#b -->\n\n<img src=\"a>b\">\n\n</div>\nb",
        "<div markdown=\"0\">\nb\n</div>\n\na <span markdown=\"1\">*b*</span>",
        "<div title=\"markdown='1'\">\nb\n</div>\n\n<!--\n<div markdown=\"1\">\n-->",
        "<script>\nvar a = '<div markdown=\"1\">';\n\nvar b = '#x';\n</script>",
        // What isn't closed can't be told for sure.
        "<div>\n\n**b**",
        "<div>\n\n**b**\n\n</div> c",
    ];
    let rows: Vec<_> = same.iter().map(|text| (*text, &[][..])).collect();
    check("", &rows);
}

#[test]
fn code_gives_no_warning() {
    let forms =
        "#NoSpace\n[a](b){.c}\n~one~\n*[HTML]: b\na\\\nwww.x.org\n<div markdown=\"1\">\n# C#";
    let indented = format!("    {}", forms.replace('\n', "\n    "));
    let rows = [
        format!("```\n{forms}\n```"),
        format!("~~~ html\n{forms}\n~~~"),
        format!("- a\n\n  ```\n  {}\n  ```", forms.replace('\n', "\n  ")),
        indented,
        "`[a](b){.c}` `~one~` ``<div markdown=\"1\">`` `*[a]: b` `www.x.org` [a](b)`{.c}`".into(),
        format!("<pre>\n{forms}\n</pre>"),
    ];
    let rows: Vec<_> = rows.iter().map(|text| (&**text, &[][..])).collect();
    check("", &rows);
}

/// Where Pico leaves everything as it is, nothing else is wrong.
#[test]
fn inside_html_only_the_html_is_named() {
    check(
        "",
        &[
            (
                "<div>\n\n#b ~c~\n\n</div>\n\n~d~",
                &[(3, BLANK), (7, TILDE)],
            ),
            (
                "<div markdown=\"1\">\n\n#b\n\n</div>",
                &[(1, ATTRIBUTE), (3, NO_SPACE)],
            ),
        ],
    );
}

#[test]
fn the_settings_for_markdown_count() {
    check(
        "content_config: {extra: false}",
        &[
            ("<div markdown=\"1\">\nb\n</div>", &[]),
            ("[a](b){.c}\n\n*[HTML]: b", &[]),
            ("#b", &[(1, NO_SPACE)]),
        ],
    );
    check(
        "content_config: {auto_urls: false}",
        &[("www.x.org me@x.org", &[])],
    );
    check(
        "content_config: {escape: true}",
        &[
            ("a\n\n<div markdown=\"1\">\nb\n</div>", &[(3, ESCAPED)]),
            ("a <b>c</b>", &[]),
        ],
    );
}

#[test]
fn the_line_is_the_one_in_the_file() {
    check(
        "",
        &[
            ("---\nTitle: A\n---\n\n#b", &[(5, NO_SPACE)]),
            (
                "---\r\nTitle: A\r\n---\r\n\r\n~b~\r\n\r\n#c\r\n",
                &[(5, TILDE), (7, NO_SPACE)],
            ),
            ("\u{feff}#b", &[(1, NO_SPACE)]),
            ("\u{feff}/*\nTitle: A\n*/\n#b", &[(4, NO_SPACE)]),
        ],
    );
}

#[test]
fn error_pages_count_and_requests_say_nothing() {
    let site = site(&[("content/404.md", "#b"), ("content/a.md", "~b~")]);
    assert_eq!(site.warnings.len(), 2, "{:?}", site.warnings);
    assert!(get(&site, "/a").warnings.is_empty());
    assert!(get(&site, "/none").warnings.is_empty());
}

#[test]
fn many_pages_do_not_flood_the_log() {
    let names: Vec<String> = (0..1000).map(|n| format!("content/p{n:03}.md")).collect();
    let mut files: Vec<(&str, &str)> = names.iter().map(|n| (&**n, "#b\n\n~c~")).collect();
    files.push(("content/z.md", "[a](b){.c}"));
    let root = folder(&files);
    let site = Site::load(root.path()).unwrap();
    let count = |part| site.warnings.iter().filter(|w| w.contains(part)).count();
    assert_eq!(site.warnings.len(), 13, "{:#?}", site.warnings);
    assert_eq!(count("995 more pages"), 2, "{:#?}", site.warnings);
    // A rare form isn't lost among the others.
    assert_eq!(count("z.md:1: "), 1);
}
