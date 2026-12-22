//! Markdown on a whole site: what goes from one text to the next within a request,
//! and the warnings for what Pico may show in another way.

mod support;

use alola::site::Site;
use support::{folder, get, site};

const ORDER: &str = "isn't in order";

/// Pico has one parser for a request, and reads the page's text before the theme.
/// `corpus/markdown/extra.json` has the same with Pico's own answers.
#[test]
fn definitions_and_footnotes_go_on_within_a_request() {
    let site = site(&[
        (
            "content/a.md",
            "x[^1]\n\n[^1]: note\n[link]: /b\n*[HTML]: Hyper",
        ),
        ("content/b.md", "y[^1]\n\n[^1]: other"),
        (
            "themes/default/index.twig",
            "{{ '[link] HTML'|markdown(singleLine=true) }}|{{ content }}|\
             {{ '[link] z[^z]\n\n[^z]: last'|markdown }}|{{ 'b'|content }}|\
             {{ '[link]'|markdown(singleLine=true) }}",
        ),
    ]);
    let page = get(&site, "/a").body;
    let parts: Vec<&str> = page.split('|').collect();
    assert_eq!(
        parts[0], r#"<a href="/b">link</a> <abbr title="Hyper">HTML</abbr>"#,
        "{page}"
    );
    assert!(parts[1].contains(r#"class="footnote-ref">1</a>"#), "{page}");
    assert!(parts[2].contains("[link] z"), "{page}");
    assert!(parts[2].contains(r#"class="footnote-ref">2</a>"#), "{page}");
    assert!(parts[3].contains(r#"class="footnote-ref">3</a>"#), "{page}");
    assert_eq!(parts[4], "[link]");
    // The next request starts anew.
    assert_eq!(get(&site, "/a").body, page);
    get(&site, "/b");
    assert_eq!(get(&site, "/a").body, page);
}

#[test]
fn html_out_of_order_is_named_when_the_site_is_read() {
    let marks = format!(
        "---\nTitle: C\n---\n\nx **C:\\dir\\** {}",
        "\\* ".repeat(26)
    );
    let site = site(&[
        ("content/a.md", "---\nTitle: A\n---\n\n# A\n\n<div>\n<p>b\n"),
        ("content/b.md", "<div>\n<p>b</p>\n</div>"),
        ("content/c.md", &marks),
        ("content/404.md", "<div><b>a</div>"),
    ]);
    let has = |start: &str, reason: &str| {
        let mut warnings = site.warnings.iter();
        warnings.any(|w| w.contains(start) && w.contains(reason))
    };
    assert_eq!(site.warnings.len(), 3, "{:#?}", site.warnings);
    assert!(has("content/a.md:8: ", ORDER), "{:#?}", site.warnings);
    assert!(has("content/404.md:1: ", ORDER), "{:#?}", site.warnings);
    assert!(
        has("content/c.md:5: ", "may not find its end"),
        "{:#?}",
        site.warnings
    );
    // They aren't said again for each request.
    for url in ["/a", "/b", "/c", "/none"] {
        assert!(get(&site, url).warnings.is_empty(), "{url}");
    }
}

/// What only a request brings is named then.
#[test]
fn html_out_of_order_is_named_when_a_page_is_made() {
    let site = site(&[
        (
            "content/a.md",
            "---\nTitle: \"<div>\"\n---\nx\n\n%meta.title%",
        ),
        ("content/b.md", "b"),
        (
            "themes/default/index.twig",
            "{{ content }}{% if current_page.id == 'b' %}{% for i in 1..3 %}{{ 'x\n\n<div>'|markdown }}{% endfor %}{% endif %}",
        ),
    ]);
    assert!(site.warnings.is_empty(), "{:#?}", site.warnings);
    let warnings = get(&site, "/a").warnings;
    assert!(
        warnings.len() == 1 && warnings[0].starts_with("content/a.md:6: "),
        "{warnings:?}"
    );
    let warnings = get(&site, "/b").warnings;
    assert!(
        warnings.len() == 1 && warnings[0].starts_with("the `markdown` filter: line 3: "),
        "{warnings:?}"
    );
}

#[test]
fn an_error_in_a_page_names_its_line() {
    let page = format!("---\nTitle: A\n---\n\na\n\n{}", ">".repeat(500));
    let site = site(&[("content/a.md", &page)]);
    let page = get(&site, "/a");
    let error = page.error.unwrap_or_default();
    assert_eq!(page.status, 500);
    assert!(error.contains("content/a.md:7: "), "{error}");
}

#[test]
fn many_pages_do_not_flood_the_log() {
    let names: Vec<String> = (0..1000).map(|n| format!("content/p{n:03}.md")).collect();
    let mut files: Vec<(&str, &str)> = names.iter().map(|n| (&**n, "<div>")).collect();
    let marks = format!("**C:\\** {}", "\\* ".repeat(26));
    files.push(("content/z.md", &marks));
    let root = folder(&files);
    let site = Site::load(root.path()).unwrap();
    // One of another kind isn't lost among them.
    assert_eq!(site.warnings.len(), 7, "{:#?}", site.warnings);
    let has = |part| site.warnings.iter().any(|w| w.contains(part));
    assert!(
        has("995 more pages") && has("z.md:1: "),
        "{:#?}",
        site.warnings
    );
}

/// Pico can show such a page, so it is worth knowing before anyone asks for it.
#[test]
fn a_page_that_is_too_much_is_named_when_the_site_is_read() {
    let deep = format!("---\nTitle: A\n---\n\na\n\n{}", ">".repeat(101));
    let stairs: String = (0..110)
        .map(|depth| format!("{}- a\n", "  ".repeat(depth)))
        .collect();
    let work = format!("a {} b\n\n", "*".repeat(8000)).repeat(6);
    let taken = format!("[a]: /{}\n\n{}", "b".repeat(3000), "[a]. ".repeat(3000));
    let site = site(&[
        ("content/deep.md", &deep),
        ("content/stairs.md", &stairs),
        ("content/work.md", &work),
        ("content/taken.md", &taken),
        ("content/fine.md", "> a"),
    ]);
    assert_eq!(site.warnings.len(), 4, "{:#?}", site.warnings);
    for (place, reason) in [
        ("content/deep.md:7: ", "100 levels"),
        ("content/stairs.md:101: ", "100 levels"),
        ("content/work.md:", "too much work"),
        ("content/taken.md:3: ", "definitions"),
    ] {
        let mut warnings = site.warnings.iter();
        assert!(
            warnings.any(|w| w.contains(place) && w.contains(reason)),
            "{place} {:#?}",
            site.warnings
        );
    }
}
