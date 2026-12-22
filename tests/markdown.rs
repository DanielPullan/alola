use std::time::{Duration, Instant};

use alola::config::Config;
use alola::content::{self, MarkdownOptions, render_markdown_with};

fn render_markdown(md: &str) -> String {
    content::render_markdown(md).unwrap()
}

fn with(md: &str, change: impl Fn(&mut MarkdownOptions)) -> String {
    let mut options = MarkdownOptions::default();
    change(&mut options);
    render_markdown_with(md, &options).unwrap()
}

fn line(md: &str) -> String {
    with(md, |o| o.single_line = true)
}

#[test]
fn md_tables_footnotes_deflists() {
    let h = render_markdown("|a|b|\n|-|-|\n|1|2|\n\nx[^1]\n\n[^1]: n\n\nTerm\n: Def\n");
    assert!(
        h.contains("<table>") && h.contains("footnote") && h.contains("<dl>"),
        "{h}"
    );
}

#[test]
fn md_header_attributes() {
    for (md, html) in [
        ("## Hi {#top .big}", r#"<h2 id="top" class="big">Hi</h2>"#),
        ("## Hi {.a .b}", r#"<h2 class="a b">Hi</h2>"#),
        // Only a space separates them, as in Parsedown Extra.
        ("## Hi {.a.b #x#y}", r#"<h2 id="x#y" class="a.b">Hi</h2>"#),
        ("## Hi {.a. b}", "<h2>Hi {.a. b}</h2>"),
        ("## Hi {.a #}", "<h2>Hi {.a #}</h2>"),
        ("## Hi {#my_top_id}  ", r#"<h2 id="my_top_id">Hi</h2>"#),
        ("## Hi {#top} ##", r#"<h2 id="top">Hi</h2>"#),
        ("## Hi ## {#top}", r#"<h2 id="top">Hi</h2>"#),
        ("# C# {#top}", r#"<h1 id="top">C#</h1>"#),
        ("## *Hi* {#top}", r#"<h2 id="top"><em>Hi</em></h2>"#),
        ("## {#top}", r#"<h2 id="top"></h2>"#),
        ("Hi {#top}\n---", r#"<h2 id="top">Hi</h2>"#),
        ("> ## Hi {#top}", r#"<h2 id="top">Hi</h2>"#),
        // Anything else is text, so a page can't add other attributes.
        ("## Hi {onclick=x}", "<h2>Hi {onclick=x}</h2>"),
        ("## Hi {#a x=y}", "<h2>Hi {#a x=y}</h2>"),
        ("## Hi {name}", "<h2>Hi {name}</h2>"),
        ("## Hi {}", "<h2>Hi {}</h2>"),
        ("## Hi {#a} b", "<h2>Hi {#a} b</h2>"),
        ("## Hi `{#a}`", "<h2>Hi <code>{#a}</code></h2>"),
    ] {
        let h = render_markdown(md);
        assert!(h.contains(html), "{md:?} gave {h}");
    }
}

#[test]
fn headings_get_no_automatic_id() {
    assert_eq!(render_markdown("# Hello World"), "<h1>Hello World</h1>");
}

#[test]
fn a_byte_order_mark_does_not_hide_a_heading() {
    assert_eq!(render_markdown("\u{feff}# Hi"), "<h1>Hi</h1>");
}

#[test]
fn windows_line_endings_make_no_difference() {
    let md = "# Hi {#a}\n\nx  \ny\n\n```\nc\n```\n\n|a|\n|-|\n|b|\n";
    assert_eq!(
        render_markdown(&md.replace('\n', "\r\n")),
        render_markdown(md)
    );
}

#[test]
fn md_raw_html_passthrough() {
    let h = render_markdown("<div class=\"x\">hi</div>");
    assert!(h.contains(r#"<div class="x">hi</div>"#), "{h}");
    let h = render_markdown("a <b onclick=\"x\">b</b> <script>c</script>");
    assert_eq!(h, "<p>a <b onclick=\"x\">b</b> <script>c</script></p>");
}

#[test]
fn escape_shows_raw_html_as_text() {
    let h = with("<div>hi</div>\n\na <b>c</b>\n\n## Hi {#top}", |o| {
        o.escape = true
    });
    assert!(h.contains("&lt;div&gt;hi&lt;/div&gt;"), "{h}");
    assert!(h.contains("a &lt;b&gt;c&lt;/b&gt;"), "{h}");
    assert!(h.contains(r#"<h2 id="top">Hi</h2>"#), "{h}");
}

#[test]
fn extra_off_leaves_only_the_extras_out() {
    let md = "|a|\n|-|\n|1|\n\nx[^1] ~~y~~\n\n[^1]: n m\n\nTerm\n: Def\n\n## Hi {#top}";
    let h = with(md, |o| o.extra = false);
    assert!(h.contains("<table>") && h.contains("<del>y</del>"), "{h}");
    assert!(!h.contains("footnote") && !h.contains("<dl>"), "{h}");
    assert!(h.contains("<h2>Hi {#top}</h2>"), "{h}");
}

#[test]
fn breaks_turns_line_ends_into_breaks() {
    assert_eq!(render_markdown("a\nb"), "<p>a\nb</p>");
    assert_eq!(render_markdown("a  \nb"), "<p>a<br />\nb</p>");
    assert_eq!(with("a\nb", |o| o.breaks = true), "<p>a<br />\nb</p>");
}

#[test]
fn auto_urls_links_bare_addresses() {
    let link = r#"<a href="https://x.org/a">https://x.org/a</a>"#;
    assert_eq!(
        render_markdown("see https://x.org/a."),
        format!("<p>see {link}.</p>")
    );
    let off = |md| with(md, |o| o.auto_urls = false);
    assert_eq!(off("see https://x.org/a."), "<p>see https://x.org/a.</p>");
    assert_eq!(off("<https://x.org/a>"), format!("<p>{link}</p>"));
}

#[test]
fn single_line_only_reads_inline_markup() {
    for (md, html) in [
        (
            "**b** `c` [d](/e)",
            r#"<strong>b</strong> <code>c</code> <a href="/e">d</a>"#,
        ),
        ("# a", "# a"),
        ("C #", "C #"),
        ("## a ##", "## a ##"),
        ("1. a", "1. a"),
        ("- a", "- a"),
        ("> a", "&gt; a"),
        ("---", "---"),
        ("a {#b}", "a {#b}"),
        ("<div>a</div>", "<div>a</div>"),
        ("a\n# b", "a\n# b"),
        ("a\n---", "a\n---"),
        ("*a\nb*\r\n_c_", "<em>a\nb</em>\n<em>c</em>"),
        ("a  \nb\\\nc", "a<br />\nb<br />\nc"),
        ("a\n\nb", "a\n\nb"),
        ("\u{feff}a", "a"),
        ("a\\", "a\\"),
        ("", ""),
    ] {
        assert_eq!(line(md), html, "{md:?}");
    }
    let both = with("a\nb", |o| {
        o.single_line = true;
        o.breaks = true;
    });
    assert_eq!(both, "a<br />\nb");
}

#[test]
fn single_line_keeps_line_ends_out_of_links() {
    let link = |url: &str, text: &str| format!(r#"<a href="{url}">{text}</a>"#);
    let https = link("https://x.org/a", "https://x.org/a");
    let www = link("http://www.x.org", "www.x.org");
    let mail = link("mailto:a@x.org", "a@x.org");
    for (md, html) in [
        (
            "See https://x.org/a\nfor more",
            format!("See {https}\nfor more"),
        ),
        ("a\r\nhttps://x.org/a  \nb", format!("a\n{https}<br />\nb")),
        ("www.x.org\nb", format!("{www}\nb")),
        ("a\nwww.x.org", format!("a\n{www}")),
        ("a@x.org\na@x.org", format!("{mail}\n{mail}")),
        (
            "[a](b \"t\nu\")",
            "<a href=\"b\" title=\"t\nu\">a</a>".into(),
        ),
        ("[a](b\n\"t\")", "<a href=\"b\" title=\"t\">a</a>".into()),
        (
            "![a](b \"t\nu\")",
            "<img src=\"b\" alt=\"a\" title=\"t\nu\" />".into(),
        ),
        ("<b\nid=\"c\">d</b>", "<b\nid=\"c\">d</b>".into()),
        ("`a\nb`", "<code>a b</code>".into()),
        ("a\tb", "a\tb".into()),
    ] {
        assert_eq!(line(md), html, "{md:?}");
    }
}

#[test]
fn a_form_feed_is_not_a_line_end_in_a_single_line() {
    let breaks = |md| {
        with(md, |o| {
            o.single_line = true;
            o.breaks = true;
        })
    };
    assert_eq!(line("a\u{c}b"), "a b");
    assert_eq!(breaks("a\u{c}b"), "a b");
    assert_eq!(breaks("a\t\u{c}\tb"), "a\t \tb");
    assert_eq!(breaks("a\u{c}\nb"), "a<br />\nb");
    assert_eq!(
        line("[a](b \"t\u{c}u\")"),
        r#"<a href="b" title="t u">a</a>"#
    );
}

#[test]
fn options_come_from_the_site() {
    let root = tempfile::tempdir().unwrap();
    let load = |yaml: &str| {
        std::fs::create_dir_all(root.path().join("config")).unwrap();
        std::fs::write(root.path().join("config/config.yml"), yaml).unwrap();
        MarkdownOptions::from_config(&Config::load(root.path()).unwrap().0)
    };
    assert_eq!(load(""), MarkdownOptions::default());
    assert_eq!(
        load("content_config: {extra: 0, breaks: 1, escape: true, auto_urls: false}"),
        MarkdownOptions {
            extra: false,
            breaks: true,
            escape: true,
            auto_urls: false,
            single_line: false,
        }
    );
}

/// Renders on a thread with a server worker's stack, within `limit`.
fn renders_within(name: &str, md: String, limit: Duration) {
    let thread = std::thread::Builder::new().stack_size(2 * 1024 * 1024);
    let took = thread
        .spawn(move || {
            let start = Instant::now();
            render_markdown(&md);
            line(&md);
            start.elapsed()
        })
        .unwrap()
        .join()
        .unwrap();
    assert!(took < limit, "{name} took {took:?}");
}

#[test]
fn deep_nesting_is_safe_and_quick() {
    let n = 20_000;
    let staircase = (0..1000).map(|d| format!("{}- a\n", "  ".repeat(d)));
    for (name, md) in [
        ("quotes", ">".repeat(n)),
        ("lists", "+ ".repeat(n)),
        ("staircase", staircase.collect()),
        ("brackets", "[".repeat(n)),
        ("images", "![".repeat(n) + &"](a)".repeat(n)),
        ("emphasis", "*a **a ".repeat(n)),
        ("closed emphasis", "**".repeat(n) + "a" + &"**".repeat(n)),
        ("tags", "<div>".repeat(n)),
        ("backticks", (1..600).map(|n| "`".repeat(n) + " ").collect()),
        ("definitions", "a\n: ".repeat(n)),
        (
            "footnotes",
            (0..n).map(|i| format!("[^{i}]: [^{i}]\n")).collect(),
        ),
    ] {
        renders_within(name, md, Duration::from_secs(5));
    }
}

#[test]
fn long_lines_are_safe_and_quick() {
    let size = 300_000;
    let fill = |text: &str| text.repeat(size / text.len());
    for (name, md) in [
        ("words", fill("word ")),
        ("one word", fill("a")),
        ("links", fill("[a](b) ")),
        ("addresses", fill("http://a.b ")),
        ("one address", format!("http://{}", fill("a."))),
        ("at signs", fill("a@")),
        ("table row", format!("|a|\n|-|\n{}", fill("|x"))),
        ("spaces", format!("a{}b", fill(" "))),
        ("heading braces", format!("# a {}", fill("{#a"))),
        ("heading attributes", format!("# a {{{}", fill("#a "))),
    ] {
        renders_within(name, md, Duration::from_secs(5));
    }
}

/// Short rows get all the cells of the table, which can be far more than the
/// text has.
#[test]
fn a_table_with_too_many_missing_cells_is_an_error() {
    let table = |columns: usize, rows: usize, end: &str| {
        format!(
            "{}|{end}{}|{end}{}",
            "|a".repeat(columns),
            "|-".repeat(columns),
            format!("|b|{end}").repeat(rows)
        )
    };
    let quoted = |text: &str, start: &str| {
        let lines = text.lines().map(|line| format!("{start}{line}\n"));
        lines.collect::<String>()
    };
    let wide = table(2000, 4000, "\n");
    for text in [
        wide.clone(),
        table(2000, 4000, "\r\n"),
        table(2000, 4000, "\r"),
        quoted(&wide, "> "),
        format!("- x\n\n{}", quoted(&wide, "  ")),
        wide.replace("|b|", "b"),
        wide.replace("|b|", "\\|\\|\\|\\|b"),
        // Many tables, each of which is small enough.
        (table(1000, 400, "\n") + "\n").repeat(4),
        wide.replace("|-", "|:-:"),
        wide.replace("|-", " | --- "),
    ] {
        let error = content::render_markdown(&text).unwrap_err();
        assert!(error.contains("missing cells"), "{error}");
    }
}

#[test]
fn ordinary_large_tables_work() {
    let row = |cell: &str| format!("|{cell}").repeat(20) + "|\n";
    let full = row("a") + &row("-") + &row("b *c*").repeat(5000);
    assert_eq!(render_markdown(&full).matches("<td>").count(), 100_000);
    let bare = full.replace("|\n", "\n").replace("\n|", "\n");
    assert_eq!(render_markdown(&bare).matches("<td>").count(), 100_000);
    let short = row("a") + &row("-") + &"|b|\n".repeat(5000);
    assert_eq!(render_markdown(&short).matches("<td>").count(), 100_000);
    // Lines after a table don't belong to it.
    let long = row("a") + &row("-") + "\n" + &"text\n".repeat(100_000);
    assert_eq!(render_markdown(&long).matches("text").count(), 100_000);
}
