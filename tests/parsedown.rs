//! The port of Parsedown against what the real one gave.

use std::fs;
use std::time::{Duration, Instant};

use alola::content::{MarkdownOptions, render_parsedown};
use serde_json::{Map, Value};

fn plain() -> MarkdownOptions {
    MarkdownOptions {
        extra: false,
        ..MarkdownOptions::default()
    }
}

fn render(md: &str) -> String {
    render_parsedown(md, &plain()).unwrap()
}

/// Runs with a server worker's stack, as nested markup calls itself.
fn on_small_stack(run: impl FnOnce() + Send + 'static) {
    let thread = std::thread::Builder::new().stack_size(2 * 1024 * 1024);
    thread.spawn(run).unwrap().join().unwrap();
}

/// `corpus/markdown/run.php` made the answers with the real Parsedown.
#[test]
fn every_plain_answer_is_the_same() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/corpus/markdown/plain.json");
    let cases: Map<String, Value> =
        serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let mut wrong = Vec::new();
    let mut count = 0;
    for (name, case) in &cases {
        let md = case["md"].as_str().unwrap();
        for (setting, html) in case["html"].as_object().unwrap() {
            let mut options = plain();
            match setting.as_str() {
                "usual" => {}
                "breaks" => options.breaks = true,
                "escape" => options.escape = true,
                "auto_urls off" => options.auto_urls = false,
                "single_line" => options.single_line = true,
                _ => panic!("unknown setting {setting}"),
            }
            let got = render_parsedown(md, &options);
            count += 1;
            if got.as_deref() != Ok(html.as_str().unwrap()) {
                wrong.push(format!(
                    "{name}, {setting}\ntext:  {md:?}\npico:  {html}\nalola: {got:?}\n"
                ));
            }
        }
    }
    assert!(count > 1000, "{count}");
    assert!(
        wrong.is_empty(),
        "{} of {count} differ:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// PHP's patterns run out of memory at these lengths, which were measured with
/// PHP 7.4.33, and Pico then shows the marks as text.
#[test]
fn very_long_emphasis_and_comments_stay_text() {
    let count = |md: String, wanted: &str| render(&md).matches(wanted).count();
    for (open, part, most) in [
        ("**", "a", 8190),
        ("**", "é", 4095),
        ("**", "\\*", 8190),
        ("**", "*b* ", 4095),
        ("*", "a", 8190),
        ("*", "**b** ", 4095),
        ("__", "é", 8190),
        ("_", "é", 8190),
        ("_", "\\_", 8190),
    ] {
        let name = if open.len() == 2 { "<strong>" } else { "<em>" };
        let md = |parts: usize| format!("x {open}{}{open}", part.repeat(parts));
        assert_eq!(count(md(most), name), 1, "{open}{part}");
        assert_eq!(count(md(most + 1), name), 0, "{open}{part}");
    }
    let comment = |part: &str, parts| format!("x <!--b{}-->", part.repeat(parts));
    for part in ["a", "-a"] {
        assert_eq!(count(comment(part, 24_574), "<!--"), 1, "{part}");
        assert_eq!(count(comment(part, 24_575), "<!--"), 0, "{part}");
    }
}

/// The shortest time of a few, as other programs may be busy.
fn time(md: &str, options: &MarkdownOptions) -> Duration {
    let runs = (0..3).map(|_| {
        let start = Instant::now();
        // Deep nesting is an error, but has to be found as quickly.
        let _ = render_parsedown(md, options);
        start.elapsed()
    });
    runs.min().unwrap()
}

/// The text of a number of bytes is made by `make`. Four times the text may take
/// at most six times as long, and that at most two seconds.
fn assert_linear(name: &str, make: impl Fn(usize) -> String) {
    for single_line in [false, true] {
        let options = MarkdownOptions {
            single_line,
            ..plain()
        };
        let (short_text, long_text) = (make(50_000), make(200_000));
        // Below this, it is the machine that is measured.
        let least = Duration::from_millis(5);
        let most = if cfg!(debug_assertions) { 20 } else { 2 };
        // A busy machine can spoil one try, but a search that is not linear
        // fails each of them.
        let tries = (0..4).map(|_| (time(&short_text, &options), time(&long_text, &options)));
        let mut seen = Vec::new();
        let is_linear = tries.into_iter().any(|(short, long)| {
            seen.push((short, long));
            long <= short.max(least) * 6 && long < Duration::from_secs(most)
        });
        assert!(
            is_linear,
            "{name:?}, single_line {single_line}, 50 KB and 200 KB: {seen:?}"
        );
    }
}

#[test]
fn awkward_texts_take_linear_time() {
    on_small_stack(|| {
        for part in [
            "`", "*", "_", "[", "![", "<", "&", "~~", ">", "- ", "|a", "http://", "\\",
        ] {
            assert_linear(part, |size| part.repeat(size / part.len()));
            // Not at the start of a line, where it may be another thing.
            assert_linear(part, |size| format!("x {}", part.repeat(size / part.len())));
        }
    });
}

#[test]
fn searches_that_fail_take_linear_time() {
    on_small_stack(|| {
        for part in [
            "`a",
            "`a ``b ",
            "*a ",
            "**a ",
            "_a ",
            "__a ",
            "*a **b ",
            "\\*a*",
            "*\\*",
            "**\\*a",
            "[a](",
            "[a](b",
            "[a](b \"",
            "[a](b '\"",
            "[a][",
            "[a] ",
            "[a]\n",
            "[]",
            "[(",
            "[a](b)",
            "](",
            "<a b=\"",
            "<a b='c=\"",
            "<a b=\"c='",
            "<a b",
            "<a://",
            "<a@",
            "<a@b.",
            "<!--",
            "<!--a",
            "~~a ",
            "~~a\n",
            "://",
            "://`http://`",
            "http://!",
            "http:/",
            "ahttp://",
            "&a",
            "&#",
            "\\",
            "!",
            "a\n",
            "a\n\n",
            "- a\n",
            "- a\n\n",
            "1. a\n",
            "> a\n",
            "|\n",
            "    a\n\n",
            "    a\n",
            "[a]: b\n",
            "[]:",
            "a\t",
            "<a>\n",
            "<!--\n",
            "```\n",
            "a\n-\n",
            "a|b\n-|-\n",
            " ",
            "\n",
            "a  \n",
            "=\n",
            "é",
            "http://a.b/ ",
        ] {
            assert_linear(part, |size| format!("x {}", part.repeat(size / part.len())));
        }
        type Make = fn(usize) -> String;
        let halves: [(&str, Make); 12] = [
            ("open brackets, then a pair", |n| {
                "[".repeat(n / 2) + &"[a]".repeat(n / 6)
            }),
            ("open brackets, then a long pair", |n| {
                format!("{}[{}]", "[".repeat(n / 2), "a".repeat(n / 2))
            }),
            ("open brackets, blanks, a pair", |n| {
                let third = n / 3;
                format!(
                    "{}{}[{}]",
                    "[".repeat(third),
                    " ".repeat(third),
                    "a".repeat(third)
                )
            }),
            ("open brackets and a long name", |n| {
                let name = "a".repeat(n / 3);
                format!("{}[{name}]\n\n[{}b]: c", "[".repeat(n / 3), &name[1..])
            }),
            ("brackets in each other", |n| {
                "[".repeat(n / 2) + &"]".repeat(n / 2)
            }),
            ("addresses with one end", |n| {
                "[a](".repeat(n / 8) + &"(x)".repeat(n / 6)
            }),
            ("addresses, then blanks", |n| {
                "[a](".repeat(n / 8) + "b)" + &" ".repeat(n / 2)
            }),
            ("backticks, then blanks", |n| {
                "`".repeat(n / 2) + &" ".repeat(n / 2)
            }),
            ("backticks of each length", |n| {
                let lengths = 1..(n * 2).isqrt();
                lengths.map(|length| "`".repeat(length) + " ").collect()
            }),
            ("a long line, then short ones", |n| {
                "a".repeat(n / 2) + &"\n-|".repeat(n / 6)
            }),
            ("escaped marks, then a mark", |n| {
                "*".repeat(n / 4) + &"\\*".repeat(n / 4) + "**"
            }),
            ("tags with one end", |n| {
                "<a b=\"<a b='\" c='\"' ".repeat(n / 20)
            }),
        ];
        for (name, make) in halves {
            assert_linear(name, make);
        }
    });
}

#[test]
fn deep_nesting_is_an_error() {
    on_small_stack(|| {
        let n = 5000;
        let stairs = |count| -> String {
            (0..count)
                .map(|depth| format!("{}- a\n", "  ".repeat(depth)))
                .collect()
        };
        for (name, md, line) in [
            ("quotes", format!("\n\na\n\n{}", ">".repeat(n)), 5),
            ("lists", format!("a\n\n{}", "+ ".repeat(n)), 3),
            ("both", "> - ".repeat(n), 1),
            // The item on line 102 is the 101st level: the first is on line 2.
            ("stairs", format!("\n{}", stairs(1000)), 102),
            (
                "emphasis",
                format!("# a\n\nb {}c{}", "*".repeat(n), "*".repeat(n)),
                3,
            ),
        ] {
            let error = render_parsedown(&md, &plain()).unwrap_err();
            assert!(
                error.starts_with(&format!("line {line}: ")) && error.contains("100 levels"),
                "{name}: {error}"
            );
        }
        assert_eq!(
            render(&">".repeat(100)).matches("<blockquote>").count(),
            100
        );
        assert_eq!(render(&stairs(100)).matches("<ul>").count(), 100);
    });
}

/// A long address that very many links use would fill the memory.
#[test]
fn a_definition_used_too_often_is_an_error() {
    let md = |links: usize| format!("[a]: /{}\n\n{}", "b".repeat(100_000), "[a]. ".repeat(links));
    assert_eq!(render(&md(50)).matches("<a ").count(), 50);
    let error = render_parsedown(&md(1000), &plain()).unwrap_err();
    assert!(error.starts_with("line 3: "), "{error}");
}
