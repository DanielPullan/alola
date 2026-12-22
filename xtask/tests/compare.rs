use xtask::compare::{Difference, Kind, compare};

fn differences(pico: &str, alola: &str) -> Vec<Difference> {
    compare(pico, alola, None)
}

fn kinds(pico: &str, alola: &str) -> Vec<Kind> {
    differences(pico, alola).iter().map(|d| d.kind).collect()
}

#[test]
fn the_same_pages_have_no_differences() {
    assert_eq!(kinds("<p>a\nb</p>", "<p>a b</p>"), []);
}

#[test]
fn says_where_the_difference_is() {
    let page = |text: &str| {
        format!(
            "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>t</title></head><body><hr>\
             <div id=\"main\" class=\"wide\"><ul class=\"a b\"><li>{text}</li></ul></div></body></html>"
        )
    };
    let found = differences(&page("one"), &page("two"));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].place, "html > body > div#main > ul.a.b > li");
    assert_eq!(found[0].pico, ["\"one\""]);
    assert_eq!(found[0].alola, ["\"two\""]);
    assert_eq!(
        found[0].to_string(),
        "in html > body > div#main > ul.a.b > li: Pico \"one\", Alola \"two\""
    );
}

#[test]
fn a_long_difference_is_cut_short_for_reading_only() {
    let long = "é".repeat(1000);
    let found = differences("<p>a</p>", &format!("<p>{long}</p>"));
    assert!(found[0].to_string().chars().count() < 300, "{}", found[0]);
    assert!(found[0].alola[0].contains(&long));
}

#[test]
fn every_difference_is_found() {
    let found = differences(
        "<p>a</p><h1>same</h1><p>b</p>",
        "<p>x</p><h1>same</h1><p>y</p>",
    );
    assert_eq!(found.len(), 2);
}

#[test]
fn sorts_differences_into_kinds() {
    for (pico, alola, kind) in [
        (
            "<p>&lt;b&gt;a</p>",
            "<p>&amp;lt;b&amp;gt;a</p>",
            Kind::Escaping,
        ),
        (
            "<p><b>a</b></p>",
            "<p>&lt;b&gt;a&lt;/b&gt;</p>",
            Kind::Escaping,
        ),
        (
            r#"<a title="a &amp; b">x</a>"#,
            r#"<a title="a &amp;amp; b">x</a>"#,
            Kind::Escaping,
        ),
        (r#"<a href="/a">x</a>"#, r#"<a href="/b">x</a>"#, Kind::Urls),
        (
            r#"<img src="/a" srcset="/b 2x">"#,
            r#"<img src="/c" srcset="/d 2x">"#,
            Kind::Urls,
        ),
        (
            r#"<meta property="og:url" content="http://x/a">"#,
            r#"<meta property="og:url" content="http://x/b">"#,
            Kind::Urls,
        ),
        ("<h1>a</h1><nav>b</nav>", "<h1>a</h1>", Kind::MissingPart),
        ("<h1>a</h1>", "<h1>a</h1><nav>b</nav>", Kind::MissingPart),
        (
            "<li>a</li> <li>b</li>",
            "<li>a</li><li>b</li>",
            Kind::Spacing,
        ),
        ("<p>a</p>", "<p>b</p>", Kind::Other),
        // A changed class is no address, also if an address changed with it.
        (
            r#"<a href="/a" class="x">x</a>"#,
            r#"<a href="/b" class="y">x</a>"#,
            Kind::Other,
        ),
        // Two words which became one are more than a matter of spacing.
        ("<p>a b</p>", "<p>ab</p>", Kind::Other),
    ] {
        assert_eq!(kinds(pico, alola), [kind], "{pico} and {alola}");
    }
}

#[test]
fn differences_inside_the_page_text_are_markdown() {
    let page = |nav: &str, text: &str| format!("<nav>{nav}</nav>\n<main>\n{text}\n</main>");
    let content = "<h1>#a</h1>\n<p>b</p>";
    let found = compare(
        &page("x", "<h1>a</h1>\n<p>b</p>"),
        &page("y", content),
        Some(content),
    );
    let kinds: Vec<Kind> = found.iter().map(|d| d.kind).collect();
    assert_eq!(kinds, [Kind::Other, Kind::Markdown]);
}
