use xtask::normalise::normalise_html;

#[test]
fn whitespace_insensitive() {
    assert_eq!(
        normalise_html("<p>a\n  b</p>"),
        normalise_html("<p>a b</p>")
    );
}

#[test]
fn attr_order_insensitive() {
    assert_eq!(
        normalise_html(r#"<a href="x" class="y">"#),
        normalise_html(r#"<a class="y" href="x">"#)
    );
}

#[test]
fn real_difference_kept() {
    assert_ne!(normalise_html("<p>a</p>"), normalise_html("<p>b</p>"));
}

#[test]
fn version_strings_ignored() {
    assert_eq!(
        normalise_html(r#"<meta name="generator" content="Pico 2.1.4">"#),
        normalise_html(r#"<meta name="generator" content="alola 0.1.0">"#)
    );
}

/// Pairs which look the same to every visitor.
#[test]
fn the_same() {
    for (a, b) in [
        // Entities and characters.
        ("<p>&eacute;&#233;&#xe9;</p>", "<p>ééé</p>"),
        ("<p>&quot;a&quot; &#039;b&#39;</p>", "<p>\"a\" 'b'</p>"),
        ("<p>a & b</p>", "<p>a &amp; b</p>"),
        ("<p>a&nbsp;b</p>", "<p>a\u{a0}b</p>"),
        (r#"<a href="?a&amp;b">x</a>"#, r#"<a href="?a&b">x</a>"#),
        // Tags which never close, and those which may be left out.
        ("a<br>b<hr>", "a<br />b<hr/>"),
        ("<img src=a>", r#"<img src="a" />"#),
        ("<ul><li>a<li>b</ul>", "<ul><li>a</li><li>b</li></ul>"),
        ("<p>a", "<p>a</p>"),
        ("<P CLASS=x>a</P>", r#"<p class="x">a</p>"#),
        // Attributes with no value.
        ("<input disabled>", r#"<input disabled="">"#),
        // Comments, which can split a text.
        ("<p>a<!-- x -->b</p>", "<p>ab</p>"),
        ("<p>a <!-- x --> b</p>", "<p>a b</p>"),
        ("<!-- x --><p>a</p>", "<p>a</p>"),
        // White space where nothing is shown.
        (
            "<html>\n<head>\n  <title>a</title>\n</head>\n<body>\n<p>a</p>\n</body>\n</html>\n",
            "<html><head><title>a</title></head><body><p>a</p></body></html>",
        ),
        (
            "<table>\n<tr>\n <td>a</td>\n <td>b</td>\n</tr>\n</table>",
            "<table><tr><td>a</td><td>b</td></tr></table>",
        ),
        // Line ends of any kind, also where white space counts.
        ("<pre>a\r\nb</pre>", "<pre>a\nb</pre>"),
        // Old themes: wrong nesting, closing tags without a start, and an
        // attribute that comes twice.
        ("<b><i>a</b></i>", "<b><i>a</i></b>"),
        ("<p>a</p></div></span>", "<p>a</p>"),
        (r#"<a id="a" id="b">x</a>"#, r#"<a id="a">x</a>"#),
        ("<p>a<div>b</div>", "<p>a</p><div>b</div>"),
    ] {
        assert_eq!(normalise_html(a), normalise_html(b), "{a:?} and {b:?}");
    }
}

/// Pairs which a visitor can tell apart, or could with some style sheet.
#[test]
fn not_the_same() {
    for (a, b) in [
        ("<p>&lt;b&gt;</p>", "<p><b></b></p>"),
        ("<p>&amp;lt;</p>", "<p>&lt;</p>"),
        ("<p>a&nbsp;b</p>", "<p>a b</p>"),
        ("<p>a&nbsp;&nbsp;b</p>", "<p>a&nbsp;b</p>"),
        ("<p>a\u{200b}b</p>", "<p>ab</p>"),
        ("<p>é</p>", "<p>e\u{301}</p>"),
        ("<p>“a”</p>", "<p>\"a\"</p>"),
        // A space is there or it isn't.
        ("<p>a <b>b</b></p>", "<p>a<b>b</b></p>"),
        ("<a>a</a> <a>b</a>", "<a>a</a><a>b</a>"),
        (
            "<ul><li>a</li> <li>b</li></ul>",
            "<ul><li>a</li><li>b</li></ul>",
        ),
        // White space that counts.
        ("<pre>a\n  b</pre>", "<pre>a b</pre>"),
        (
            "<pre><code>a  b</code></pre>",
            "<pre><code>a b</code></pre>",
        ),
        ("<textarea>a\nb</textarea>", "<textarea>a b</textarea>"),
        ("<script>a //\nb</script>", "<script>a // b</script>"),
        ("<style>a  b</style>", "<style>a b</style>"),
        (
            r#"<p style="white-space: pre">a  b</p>"#,
            r#"<p style="white-space: pre">a b</p>"#,
        ),
        (r#"<a title="a  b">x</a>"#, r#"<a title="a b">x</a>"#),
        // Script text isn't HTML.
        ("<script>a &lt; b</script>", "<script>a < b</script>"),
        // Attributes.
        (r#"<a class="a b">x</a>"#, r#"<a class="b a">x</a>"#),
        ("<input disabled>", "<input>"),
        (r#"<a href="/a">x</a>"#, r#"<a href="/a/">x</a>"#),
        (r#"<a href="/é">x</a>"#, r#"<a href="/%C3%A9">x</a>"#),
        // The rest.
        ("<!DOCTYPE html><p>a</p>", "<p>a</p>"),
        ("<p>a</p><p></p>", "<p>a</p>"),
        ("<strong><em>a</em></strong>", "<em><strong>a</strong></em>"),
        ("<!-- a", "<!-- a --> b"),
        (
            r#"<meta name="generator" content="Pico 2.1.4">"#,
            r#"<meta name="generator" content="Other 1">"#,
        ),
        (
            r#"<meta name="description" content="Pico 2.1.4">"#,
            r#"<meta name="description" content="alola 0.1.0">"#,
        ),
        (
            "<template><p>a</p></template>",
            "<template><p>b</p></template>",
        ),
        ("<noscript>a</noscript>", "<noscript>b</noscript>"),
        // The text can't imitate what the normaliser itself writes.
        ("<p>a</p>", "<p>a\"\n&lt;/p&gt;</p>"),
        ("<pre>a\nb</pre>", "<pre>a\\nb</pre>"),
    ] {
        assert_ne!(normalise_html(a), normalise_html(b), "{a:?} and {b:?}");
    }
}

/// A page nested far too deeply is no reason to stop.
#[test]
fn deep_nesting() {
    let deep = "<div>".repeat(20_000) + "x";
    assert!(normalise_html(&deep).contains("\"x\""));
}

/// Only a name and a version number. Anything more is the theme's own text.
#[test]
fn the_generator_is_no_place_to_hide_things() {
    let page = |maker: &str| {
        normalise_html(&format!(
            "<meta name=\"generator\" content=\"{maker}\"><p>a</p>"
        ))
    };
    for same in ["Pico 2.1.4", "pico/2.1", "Alola v0.1.4", "Alola"] {
        assert_eq!(page(same), page("Alola 0.1.0"), "{same}");
    }
    for other in [
        "Pico 2.1.4 with theme A by B",
        "Pico CMS",
        "Pico 2.1.4 ",
        "Pico 2.x",
        "Pico 2..1",
        "Pico ",
        "Picos 2.1.4",
    ] {
        assert_ne!(page(other), page("Alola"), "{other}");
    }
}
