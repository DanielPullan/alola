//! The port of Parsedown against what the real one gave.

use std::fs;
use std::time::Duration;

use alola::content::{Converter, MarkdownOptions, render_markdown_with};
use serde_json::{Map, Value};

fn plain() -> MarkdownOptions {
    MarkdownOptions {
        extra: false,
        ..MarkdownOptions::default()
    }
}

fn render(md: &str) -> String {
    render_markdown_with(md, &plain()).unwrap()
}

/// Runs with a server worker's stack, as nested markup calls itself.
fn on_small_stack(run: impl FnOnce() + Send + 'static) {
    let thread = std::thread::Builder::new().stack_size(2 * 1024 * 1024);
    thread.spawn(run).unwrap().join().unwrap();
}

fn read_json(name: &str) -> Map<String, Value> {
    let path = format!("{}/corpus/markdown/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

fn set(options: &mut MarkdownOptions, name: &str, value: bool) {
    match name {
        "extra" => options.extra = value,
        "breaks" => options.breaks = value,
        "escape" => options.escape = value,
        "auto_urls" => options.auto_urls = value,
        "single_line" => options.single_line = value,
        _ => panic!("unknown setting {name}"),
    }
}

/// Pico's answers for its usual settings and others.
#[test]
fn every_answer_of_pico_is_the_same() {
    let answers = read_json("pico.json");
    let mut wrong = Vec::new();
    for (name, case) in &read_json("cases.json") {
        let mut options = MarkdownOptions::default();
        for (option, value) in case["opts"].as_object().unwrap() {
            set(&mut options, option, value.as_bool().unwrap());
        }
        let got = render_markdown_with(case["md"].as_str().unwrap(), &options);
        if got.as_deref() != Ok(answers[name].as_str().unwrap()) {
            wrong.push(format!("{name}\npico:  {}\nalola: {got:?}", answers[name]));
        }
    }
    assert_eq!(answers.len(), 104);
    assert!(
        wrong.is_empty(),
        "{} differ:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// Some cases have more than one text, for one converter: that of a page, which is
/// never a single line, and then those of filters.
fn render_texts(md: &str, options: &MarkdownOptions) -> Result<String, String> {
    const NEXT_TEXT: char = '\u{1e}';
    let mut converter = Converter::new(options);
    let mut html = Vec::new();
    for (at, text) in md.split(NEXT_TEXT).enumerate() {
        let single_line = options.single_line && (at > 0 || !md.contains(NEXT_TEXT));
        let answer = converter.html(text, single_line);
        html.push(answer.map_err(|e| e.to_string())?.html);
    }
    Ok(html.join(&NEXT_TEXT.to_string()))
}

/// `corpus/markdown/run.php` made the answers with the real Parsedown.
fn assert_all_answers(file: &str, extra: bool, least: usize) {
    let mut wrong = Vec::new();
    let mut count = 0;
    for (name, case) in &read_json(file) {
        let md = case["md"].as_str().unwrap();
        for (setting, html) in case["html"].as_object().unwrap() {
            let mut options = MarkdownOptions {
                extra,
                ..MarkdownOptions::default()
            };
            match setting.as_str() {
                "usual" => {}
                "auto_urls off" => options.auto_urls = false,
                name => set(&mut options, name, true),
            }
            let got = render_texts(md, &options);
            count += 1;
            if got.as_deref() != Ok(html.as_str().unwrap()) {
                wrong.push(format!(
                    "{name}, {setting}\ntext:  {md:?}\npico:  {html}\nalola: {got:?}\n"
                ));
            }
        }
    }
    assert!(count > least, "{count}");
    assert!(
        wrong.is_empty(),
        "{} of {count} differ:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn every_plain_answer_is_the_same() {
    assert_all_answers("plain.json", false, 1000);
}

#[test]
fn every_answer_with_the_extras_is_the_same() {
    assert_all_answers("extra.json", true, 500);
}

/// Pico has no limit for these but the one of its patterns, so there is none here.
#[test]
fn rows_of_marks_are_no_error() {
    on_small_stack(|| {
        for mark in ["*", "_", "~", "`"] {
            for count in [100, 404, 405, 450, 999, 4000, 8190] {
                for md in [
                    format!("a {} b", mark.repeat(count)),
                    format!("a {0}b{0} c", mark.repeat(count)),
                    format!("a\n{} b\nc", mark.repeat(count)),
                ] {
                    let html = render_markdown_with(&md, &MarkdownOptions::default());
                    assert!(html.is_ok(), "{count} of {mark}: {html:?}");
                }
            }
        }
        // As deep as it gets, on many lines of a page.
        let start = worked();
        let deepest = format!("a {} b\n\n", "*".repeat(8000));
        let html = render(&deepest.repeat(3));
        assert!(html.contains(&"<strong>".repeat(1900)), "{}", html.len());
        let ordinary = format!("a {} b\n\n", "*".repeat(450));
        render(&ordinary.repeat(1000));
        let most = if cfg!(debug_assertions) { 40 } else { 4 };
        assert!(worked() - start < Duration::from_secs(most));
        // There is an end to it.
        let error = render_markdown_with(&deepest.repeat(100), &plain()).unwrap_err();
        assert!(error.contains("too much work"), "{error}");
    });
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

/// The time that this thread has worked. Other programs don't count, however busy
/// they are.
#[cfg(unix)]
fn worked() -> Duration {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: it only writes to `time`, which lives until after the call.
    let result = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut time) };
    assert_eq!(result, 0);
    Duration::new(time.tv_sec as u64, time.tv_nsec as u32)
}

#[cfg(not(unix))]
fn worked() -> Duration {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed()
}

/// The shortest time of a few.
fn time(md: &str, options: &MarkdownOptions) -> Duration {
    let run = || {
        let start = worked();
        // Deep nesting is an error, but has to be found as quickly.
        let _ = render_markdown_with(md, options);
        worked() - start
    };
    let first = run();
    // A long one says enough by itself.
    if first > Duration::from_millis(100) {
        return first;
    }
    first.min(run()).min(run())
}

/// The text of a number of bytes is made by `make`. Four times the text may take
/// at most six times as long, and that at most four seconds.
fn assert_linear(name: &str, make: impl Fn(usize) -> String) {
    for (extra, single_line) in [(false, false), (false, true), (true, false), (true, true)] {
        let options = MarkdownOptions {
            extra,
            single_line,
            ..plain()
        };
        let (short_text, long_text) = (make(50_000), make(200_000));
        // Below this, it is the machine that is measured.
        let least = Duration::from_millis(5);
        let most = if cfg!(debug_assertions) { 20 } else { 4 };
        // A busy machine still makes the memory slower and can spoil one try, but a
        // search that is not linear fails each of them.
        // On Windows, the time of others counts too.
        let tries = if cfg!(unix) { 4 } else { 12 };
        let tries = (0..tries).map(|_| (time(&short_text, &options), time(&long_text, &options)));
        let mut seen = Vec::new();
        let is_linear = tries.into_iter().any(|(short, long)| {
            seen.push((short, long));
            long <= short.max(least) * 6 && long < Duration::from_secs(most)
        });
        assert!(
            is_linear,
            "{name:?}, extra {extra}, single_line {single_line}, 50 KB and 200 KB: {seen:?}"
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
        ] {
            let error = render_markdown_with(&md, &plain()).unwrap_err();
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
    let error = render_markdown_with(&md(1000), &plain()).unwrap_err();
    assert!(error.starts_with("line 3: "), "{error}");
}

/// More texts for Parsedown Extra whose time could grow faster than they do.
#[test]
fn extras_take_linear_time() {
    on_small_stack(|| {
        for part in [
            "[^",
            "[^a",
            "[^a]",
            "[^a]:",
            "[^a]: b\n",
            "[^a]: b\n\n",
            "*[",
            "*[a",
            "*[a]: b\n",
            "a\n: b\n",
            ": a\n",
            "a\n\n: b\n",
            "a\n: b\n\n    c\n\n",
            "{.a",
            "{.a ",
            "[a](b){.c",
            "# {.a\n",
            "# {.a}\n",
            "# a {{{{\n",
            "a {.b}\n-\n",
            "<div>",
            "<div>\n",
            "<div>\n\n",
            "<div></div>",
            "<div></div>\n",
            "\n<div a=b>c</div>\n\n",
            "\n<div>\n<p>a<b>c</b></p>\n</div>\n",
            "\n<div>\n<li></li>a",
            "<div markdown=1>\n",
            "\n<div markdown=1>a</div>\n",
            "<ul><li>a",
            "</div>",
            "</dl>\n",
            "</dl>\n<dl> ",
            "</dl>    ",
            "<b\n<",
            "<!-- a",
            "&a;",
            "&#1",
        ] {
            assert_linear(part, |size| part.repeat(size / part.len()));
            assert_linear(part, |size| {
                format!("<div>\n{}</div>", part.repeat(size / part.len()))
            });
        }
        type Make = fn(usize) -> String;
        let texts: [(&str, Make); 16] = [
            ("a long name of an attribute", |n| {
                format!("<div {}>x</div>", "a".repeat(n))
            }),
            ("a long name of an element", |n| {
                format!("<div>\n<{}>x</div>", "a".repeat(n))
            }),
            ("definitions with many ends", |n| {
                "[a]: b \"c]: d \"".repeat(100) + &"\"]:a \"".repeat(n / 6)
            }),
            ("many abbreviations and their use", |n| {
                let names = (0..n / 24).map(|name| format!("*[a{name}]: b\n"));
                let uses = (0..n / 24).map(|name| format!("a{name} "));
                names.chain(uses).collect()
            }),
            ("abbreviations that aren't used", |n| {
                let names = (0..n / 24).map(|name| format!("*[a{name}]: b\n"));
                names.collect::<String>() + &"c d ".repeat(n / 8)
            }),
            ("one abbreviation, used often", |n| {
                format!("*[a]: b\n\n{}", "a ".repeat(n / 2))
            }),
            ("abbreviations of blanks", |n| {
                format!("*[ ]: b\n*[-]: c\n\n{}", "a - b".repeat(n / 5))
            }),
            ("many footnotes", |n| {
                let marks = (0..n / 32).map(|name| format!("[^{name}] "));
                let notes = (0..n / 32).map(|name| format!("[^{name}]: b\n"));
                marks.chain(["\n\n".to_owned()]).chain(notes).collect()
            }),
            ("one footnote, used often", |n| {
                format!("{}\n\n[^a]: b", "[^a]".repeat(n / 4))
            }),
            ("a long footnote", |n| {
                format!("[^a]\n\n[^a]: b\n\n{}", "    c\n\n".repeat(n / 7))
            }),
            ("a long definition", |n| {
                format!("a\n: b\n\n{}", "    c\n\n".repeat(n / 7))
            }),
            ("many terms", |n| format!("{}: b", "a\n".repeat(n / 2))),
            ("many attributes of a tag", |n| {
                format!("<div{}>\na\n</div>", " a=b".repeat(n / 4))
            }),
            ("other attributes of a tag", |n| {
                let names = (0..n / 8).map(|name| format!(" a{name}"));
                format!("<div{}>\na\n</div>", names.collect::<String>())
            }),
            ("a long name", |n| format!("<{}\n</a>", "a".repeat(n))),
            ("open elements, then ends", |n| {
                "<div>".repeat(200) + &"</b>".repeat(n / 4)
            }),
        ];
        for (name, make) in texts {
            assert_linear(name, make);
        }
    });
}

/// The budget has to end the work, and not only be checked after it.
#[test]
fn texts_that_are_read_again_are_stopped_in_time() {
    on_small_stack(|| {
        let around = |text: &str| {
            let (start, end) = ("<div markdown=\"1\">\n", "\n</div>");
            format!("{}{text}{}", start.repeat(95), end.repeat(95))
        };
        let nested_names = (1..=200).map(|count| format!("*[{}]: x\n", vec!["a"; count].join(" ")));
        let same_start = (0..10_000).map(|name| format!("*[a {name}]: x\n"));
        let uses = "a ".repeat(400_000);
        let mut slow = Vec::new();
        for (name, md) in [
            (
                "names in each other",
                format!("{}\n{uses}", nested_names.collect::<String>()),
            ),
            (
                "names with the same start",
                format!("{}\n{uses}", same_start.collect::<String>()),
            ),
            ("Markdown in HTML", around(&"<p>a</p>\n".repeat(400_000))),
        ] {
            let start = worked();
            let result = render_markdown_with(&md, &MarkdownOptions::default());
            let took = worked() - start;
            println!("{name}: {took:?}");
            let most = if cfg!(debug_assertions) { 40 } else { 4 };
            let is_refused = result.is_err_and(|e| e.contains("too much work"));
            if took > Duration::from_secs(most) || !is_refused {
                slow.push(format!("{name}: {took:?}, refused: {is_refused}"));
            }
        }
        assert!(slow.is_empty(), "{slow:?}");
        // What is ordinary fits.
        let md = around(&"<p>a</p>\n".repeat(1000));
        assert!(render_markdown_with(&md, &MarkdownOptions::default()).is_ok());
    });
}

/// PHP's pattern for it takes a million steps, about four for each byte of the
/// address, and Pico shows the definition as text beyond that. The lengths are
/// those at which it gave up in the container.
#[test]
fn very_long_definitions_stay_text() {
    let long = |count| "A".repeat(count);
    type Make<'a> = &'a dyn Fn(usize) -> String;
    let texts: [(&str, usize, Make); 9] = [
        ("address", 250_000, &|n| format!("[y]: {}", long(n))),
        ("in brackets", 249_978, &|n| {
            format!("[y]: <data:image/png;base64,{}>", long(n))
        }),
        ("a long name", 249_750, &|n| {
            format!("[{}]: {}", long(1000), long(n))
        }),
        ("a title", 249_999, &|n| {
            format!("[y]: <{}> \"title here\"", long(n))
        }),
        ("two bytes each", 125_000, &|n| {
            format!("[y]: {}", "é".repeat(n))
        }),
        ("blanks after a title", 199_995, &|n| {
            format!("[y]: {} \"t\"{}", long(200_000), " ".repeat(n))
        }),
        ("another `]:`", 124_998, &|n| {
            format!("[a]: {} c]: {}", long(100_000), long(n))
        }),
        ("a title that isn't right", 62_495, &|n| {
            format!("[y]: a \"{} c]: {}", "\"".repeat(n), long(150_000))
        }),
        ("many `]:`", 182, &|n| {
            format!("[{}b]: {}", "a]:".repeat(n), long(200_000))
        }),
    ];
    let is_text = |md: String| {
        let mut converter = Converter::new(&MarkdownOptions::default());
        let html = converter.html(&md, false).unwrap();
        (!html.html.is_empty(), html.doubt.is_some())
    };
    for (name, limit, make) in texts {
        // Next to the limit there is a warning, as the count may be a little off.
        let (here, before) = (is_text(make(limit)), is_text(make(limit - 1)));
        assert!(here.1 || here.0, "{name}");
        assert!(before.1 || !before.0, "{name}");
        let far = limit / 50 + 1;
        assert_eq!(is_text(make(limit + far)), (true, false), "{name}");
        assert_eq!(is_text(make(limit - far)), (false, false), "{name}");
    }
}
