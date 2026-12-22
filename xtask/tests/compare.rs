use xtask::compare::{Difference, Kind, compare};

fn differences(pico: &str, alola: &str) -> Vec<Difference> {
    compare(pico, &[], alola, None, None)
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
        &[],
        &page("y", content),
        Some(content),
        None,
    );
    let kinds: Vec<Kind> = found.iter().map(|d| d.kind).collect();
    assert_eq!(kinds, [Kind::Other, Kind::Markdown]);
}

/// Markdown decides about the white space in the page's text, and not the theme.
#[test]
fn white_space_inside_the_page_text_is_markdown() {
    let page = |text: &str| format!("<nav>x</nav><main><p>a</p>{text}<p>b</p></main>");
    let content = "<p>a</p><ul><li>c <b>d</b></li></ul><p>b</p>";
    let found = compare(
        &page("<ul><li>c<b>d</b></li></ul>"),
        &[],
        &page("<ul><li>c <b>d</b></li></ul>"),
        Some(content),
        None,
    );
    let kinds: Vec<Kind> = found.iter().map(|d| d.kind).collect();
    assert_eq!(kinds, [Kind::Markdown]);
}

/// A part which Alola lacks can be next to the page's text. That is no Markdown,
/// also if the search for differences could just as well put it inside.
#[test]
fn a_missing_part_next_to_the_page_text_is_no_markdown() {
    let content = "<p>a</p>\n<p>b</p>";
    for (before, after) in [
        ("<nav>N</nav>", ""),
        ("<nav>N</nav>\n", ""),
        ("<p>N</p>", ""),
        ("", "<footer>F</footer>"),
        ("", "\n<footer>F</footer>"),
        ("", "<p>F</p>"),
        ("<nav>N</nav>", "<footer>F</footer>"),
    ] {
        let page = |before: &str, after: &str| format!("<main>{before}{content}{after}</main>");
        let found = compare(
            &page(before, after),
            &[],
            &page("", ""),
            Some(content),
            None,
        );
        assert!(!found.is_empty());
        for difference in found {
            assert_ne!(difference.kind, Kind::Markdown, "{difference}");
        }
    }
    // With another first element it can't be known.
    let found = compare(
        "<main><nav>N</nav><h2>a</h2><p>b</p></main>",
        &[],
        "<main><h1>a</h1><p>b</p></main>",
        Some("<h1>a</h1><p>b</p>"),
        None,
    );
    assert_ne!(found[0].kind, Kind::Markdown, "{}", found[0]);
    // The same elements with other attributes are the text's own.
    let found = compare(
        "<main><h1 id=\"a\">a</h1><p>b</p></main>",
        &[],
        "<main><h1>a</h1><p>b</p></main>",
        Some("<h1>a</h1><p>b</p>"),
        None,
    );
    assert_eq!(found[0].kind, Kind::Markdown, "{}", found[0]);
}

/// What Pico always gives has to be there, and more only where it gives different
/// things.
#[test]
fn a_random_page_is_compared_where_it_is_always_the_same() {
    let page = |nav: &str, pick: &str| format!("<nav>{nav}</nav><ul>{pick}</ul><p>end</p>");
    let first = page("n", "<li>a</li><li>b</li>");
    let others = [
        page("n", "<li>c</li><li>b</li>"),
        page("n", "<li>a</li>"),
        page("n", "<li>b</li><li>d</li>"),
    ];
    let others: Vec<&str> = others.iter().map(String::as_str).collect();
    let found = |alola: &str| -> Vec<String> {
        let found = compare(&first, &others, alola, None, None);
        found.iter().map(ToString::to_string).collect()
    };
    for pick in ["<li>e</li><li>f</li><li>g</li>", "<li>b</li>", "<li>a</li>"] {
        assert_eq!(found(&page("n", pick)), [""; 0], "{pick}");
    }
    let wrong = [
        page("m", "<li>e</li>"),
        page("", "<li>e</li>"),
        page("n<b>x</b>", "<li>e</li>"),
        page("n", "<li>e</li>").replace("end", "END"),
        page("n", "<li>e</li>") + "<p>more</p>",
        // Pico always gives an item.
        page("n", ""),
    ];
    for alola in wrong {
        assert_eq!(found(&alola).len(), 1, "{alola}: {:?}", found(&alola));
    }
}

/// A theme whose random text got lost isn't the same.
#[test]
fn a_random_part_may_only_be_empty_if_pico_gives_nothing_at_times() {
    let page = |text: &str| format!("<h1>x</h1><p>{text}</p><ul><li>y</li></ul>{text}");
    let found = |answers: &[&str], alola: &str| -> Vec<String> {
        let all: Vec<String> = answers.iter().map(|text| page(text)).collect();
        let others: Vec<&str> = all[1..].iter().map(String::as_str).collect();
        let found = compare(&all[0], &others, alola, None, None);
        found.iter().map(ToString::to_string).collect()
    };
    for answers in [&["a", "b"][..], &["a", "b", "a", "c"], &["<b>a</b>", "c"]] {
        assert_eq!(found(answers, &page("d")), [""; 0], "{answers:?}");
        let lost = found(answers, &page(""));
        assert_eq!(lost.len(), 2, "{answers:?}: {lost:?}");
        assert!(
            lost[0].ends_with("Pico (something random), Alola has nothing"),
            "{lost:?}"
        );
        assert!(lost[0].starts_with("in html > body > p"), "{lost:?}");
        // Only one of the two.
        let one = page("").replace("<p></p>", "<p>d</p>");
        assert_eq!(found(answers, &one).len(), 1, "{answers:?}");
        // With another difference it is one more.
        let other = page("").replace("x", "z");
        assert_eq!(found(answers, &other).len(), 3, "{answers:?}");
    }
    for answers in [&["a", "b", ""][..], &["", "a"], &["a", "", "b"]] {
        for text in ["", "d"] {
            assert_eq!(found(answers, &page(text)), [""; 0], "{answers:?} {text}");
        }
    }
    // Nor may it be shorter than in every answer.
    let answers = ["<b>a</b>", "<i>b</i>"];
    for text in ["<b>d</b>", "<b>d</b>e", "d<br>e"] {
        assert_eq!(found(&answers, &page(text)), [""; 0], "{text}");
    }
    for text in ["d", "<br>"] {
        let lost = found(&answers, &page(text));
        assert_eq!(lost.len(), 2, "{text}: {lost:?}");
        assert!(lost[0].contains("Pico (something random, at least 3 parts), Alola "));
    }
}

/// An HTML parser takes parts of a feed for comments.
#[test]
fn a_feed_is_compared_as_it_is() {
    let feed = |text: &str| {
        format!(
            "<?xml version=\"1.0\"?>\n<rss><item><title><![CDATA[{text}]]></title></item></rss>"
        )
    };
    assert_eq!(kinds(&feed("a"), &feed("a")), []);
    for (pico, alola) in [
        ("a", "b"),
        ("a > b &amp; c", "a > b & c"),
        ("<!-- a -->", ""),
    ] {
        assert_eq!(kinds(&feed(pico), &feed(alola)).len(), 1, "{pico} {alola}");
        let without = |text: &str| feed(text).replace("<?xml version=\"1.0\"?>", "");
        assert_eq!(kinds(&without(pico), &without(alola)).len(), 1);
    }
    // Old pages have this in their scripts. They are HTML all the same.
    let page = |text: &str| {
        format!("<html><body>{text}<script>//<![CDATA[\nx\n//]]></script></body></html>")
    };
    assert_eq!(kinds(&page("<p>é</p>"), &page("<p>&eacute;</p>")), []);
}
