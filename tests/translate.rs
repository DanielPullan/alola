use std::collections::BTreeSet;

use alola::theme::translate::{NameKind, TranslateError, required_names, translate};

fn ok(src: &str) -> String {
    translate(src, "t.twig").unwrap_or_else(|e| panic!("{src}\n{e}"))
}

fn fails(src: &str) -> TranslateError {
    match translate(src, "t.twig") {
        Ok(out) => panic!("{src}\ngave {out}"),
        Err(e) => e,
    }
}

/// Twig, and what it becomes.
const CASES: &[(&str, &str)] = &[
    // From the plan.
    ("{{ a ? b : c }}", "{{ (b if a else c) }}"),
    ("{{ a ?: b }}", "{{ (a if a else b) }}"),
    (
        "{{ a ?? b }}",
        "{{ (a if a is defined and a is not none else b) }}",
    ),
    ("{% for i in 1..5 %}", "{% for i in range(1, 5 + 1) %}"),
    ("{{ {key: v, 'q': 2} }}", "{{ {'key': v, 'q': 2} }}"),
    ("{{ x|raw }}", "{{ x|safe }}"),
    ("{{ a starts with 'x' }}", "{{ a.startswith('x') }}"),
    ("{{ a ends with 'x' }}", "{{ a.endswith('x') }}"),
    ("{{ a b-and b }}", "{{ a|bitwise_and(b) }}"),
    // Not `~`, which prints `None` and `True`, and keeps text safe.
    ("{{ a ~ b }}", "{{ twig_concat(a, b) }}"),
    (
        "{% for p in pages if not p.hidden %}",
        "{% for p in pages if not p.hidden %}",
    ),
    ("{% import _self as m %}{{ m.x() }}", "{{ x() }}"),
    // Names, attributes and constants.
    ("{{ page.title }}", "{{ page.title }}"),
    ("{{page.title}}", "{{ page.title }}"),
    ("{{ pages[\"_meta\"].meta }}", "{{ pages._meta.meta }}"),
    ("{{ a['x-y'] }}", "{{ a['x-y'] }}"),
    ("{{ a.in.is }}", "{{ a.in.is }}"),
    ("{{ a.größe }}", "{{ a['größe'] }}"),
    (
        "{{ a[0] }}{{ a.1 }}",
        "{{ twig_get(a, 0) }}{{ twig_get(a, 1) }}",
    ),
    ("{{ a['1'] }}", "{{ twig_get(a, 1) }}"),
    ("{{ a['01'] }}", "{{ a['01'] }}"),
    ("{{ a[b].c }}", "{{ twig_get(a, b).c }}"),
    ("{{ attribute(a, b) }}", "{{ twig_get(a, b) }}"),
    ("{{ TRUE }}{{ null }}", "{{ true }}{{ none }}"),
    (
        "{{ 1.50 }}{{ 08 }}{{ 1e+3 }}",
        "{{ 1.5 }}{{ 8 }}{{ 1000.0 }}",
    ),
    ("{{ [1, a,] }}", "{{ [1, a] }}"),
    (
        "{{ {'1': a, (b): c, d} }}",
        "{{ {1: a, twig_key(b): c, 'd': d} }}",
    ),
    // Strings.
    (r#"{{ "a\n\x41\q\\" }}"#, r"{{ 'a\nAq\\' }}"),
    (
        r#"{{ "a #{b ~ 1} c" }}"#,
        "{{ twig_concat('a ', twig_concat(b, 1), ' c') }}",
    ),
    (r#"{{ "a # b" }}"#, "{{ 'a # b' }}"),
    // Twig never escapes a constant, but escapes one joined to something.
    ("{{ '<b>' }}", "{{ '<b>'|safe }}"),
    ("{{ a ? '\"x\"' }}", "{{ ('\"x\"'|safe if a else '') }}"),
    ("{{ a ? '<b>' : b }}", "{{ ('<b>'|safe if a else b) }}"),
    (
        "{{ a ?? '<b>' }}",
        "{{ (a if a is defined and a is not none else '<b>'|safe) }}",
    ),
    (
        "{{ c ? (a ? '<b>' : b) : d }}",
        "{{ (('<b>' if a else b) if c else d) }}",
    ),
    // Precedence.
    (
        "{{ a or b and c }}",
        "{{ (true if a or b and c else false) }}",
    ),
    (
        "{% if (a or b) and c %}{% endif %}",
        "{% if (a or b) and c %}{% endif %}",
    ),
    (
        "{% if not (a and b) %}{% endif %}",
        "{% if not (a and b) %}{% endif %}",
    ),
    (
        "{% if not a and b %}{% endif %}",
        "{% if not a and b %}{% endif %}",
    ),
    (
        "{% if not a is empty %}{% endif %}",
        "{% if a is not empty %}{% endif %}",
    ),
    (
        "{{ 1 + 2 * a }}",
        "{{ twig_math(1, '+', twig_math(2, '*', a)) }}",
    ),
    ("{{ -a|abs }}", "{{ twig_math(a|abs, '*', -1) }}"),
    ("{{ (-1)|abs }}", "{{ (-1)|abs }}"),
    (
        "{{ a ** b ** c }}",
        "{{ twig_math(a, '**', twig_math(b, '**', c)) }}",
    ),
    (
        "{{ a ~ 1 + 2 }}",
        "{{ twig_math(twig_concat(a, 1), '+', 2) }}",
    ),
    (
        "{{ a ? b : c ? d : e }}",
        "{{ (b if a else (d if c else e)) }}",
    ),
    (
        "{{ a ?? b ?? 'c' }}",
        "{{ (a if a is defined and a is not none else (b if b is defined and b is not none else 'c')) }}",
    ),
    // Comparing.
    (
        "{% if a == b %}{% endif %}",
        "{% if twig_compare(a, '==', b) %}{% endif %}",
    ),
    (
        "{% if a not in b %}{% endif %}",
        "{% if not twig_in(a, b) %}{% endif %}",
    ),
    (
        "{% for i in a %}{% if loop.index % 2 == 0 %}{% endif %}{% endfor %}",
        "{% for i in twig_values(a) %}{% if loop.index % 2 == 0 %}{% endif %}{% endfor %}",
    ),
    // Tests.
    (
        "{{ a is defined ? 1 : 2 }}",
        "{{ (1 if a is defined else 2) }}",
    ),
    (
        "{{ a is null }}{{ a is not none }}",
        "{{ a is none }}{{ a is not none }}",
    ),
    ("{{ a is same as(1) }}", "{{ a is same_as(1) }}"),
    ("{{ a is divisible by(3) }}", "{{ a is divisible_by(3) }}"),
    (
        "{{ a is not divisible by 3 }}",
        "{{ a is not divisible_by(3) }}",
    ),
    (
        "{{ c ? a is empty : b }}",
        "{{ ((a is empty) if c else b) }}",
    ),
    // Ranges.
    (
        "{% for i in 5..1 %}{% endfor %}",
        "{% for i in twig_range(5, 1) %}{% endfor %}",
    ),
    (
        "{% for i in 'a'..'e' %}{% endfor %}",
        "{% for i in twig_range('a', 'e') %}{% endfor %}",
    ),
    (
        "{% for i in range(0, 10, 2) %}{% endfor %}",
        "{% for i in twig_range(0, 10, 2) %}{% endfor %}",
    ),
    // Filters and functions.
    (
        "{{ a|e }}{{ a|escape('html') }}",
        "{{ a|escape|safe }}{{ a|escape|safe }}",
    ),
    ("{{ a|markdown }}", "{{ a|markdown|safe }}"),
    ("{{ a|raw|upper }}", "{{ a|upper }}"),
    ("{% set a = b|raw %}", "{% set a = twig_value(b) %}"),
    ("{{ a|nl2br }}", "{{ a|twig_escape|nl2br|safe }}"),
    (
        "{{ a[1:2] }}{{ a[:2] }}{{ a[1:] }}",
        "{{ a|slice(1, 2) }}{{ a|slice(0, 2) }}{{ a|slice(1) }}",
    ),
    ("{{ a|trim(side='left') }}", "{{ a|trim(side='left') }}"),
    (
        "{{ pages(depth_offset=-1)|length }}",
        "{{ pages(depthOffset=-1)|length }}",
    ),
    (
        "{{ pages|sort_by(['meta', 'x'], 'top')|map('id')|join(', ') }}",
        "{{ pages|sort_by(['meta', 'x'], 'top')|map('id')|join(', ') }}",
    ),
    // Tags.
    (
        "{% if a %}1{% elseif b %}2{% else %}3{% endif %}",
        "{% if a %}1{% elif b %}2{% else %}3{% endif %}",
    ),
    (
        "{% for k, v in a %}{% endfor %}",
        "{% for k, v in twig_items(a) %}{% endfor %}",
    ),
    ("{% set a, b = 1, c %}", "{% set a, b = 1, twig_value(c) %}"),
    ("{% set a %}x{% endset %}", "{% set a %}x{% endset %}"),
    (
        "{% block a %}x{% endblock a %}",
        "{% block a %}x{% endblock %}",
    ),
    ("{% block a b.c %}", "{% block a %}{{ b.c }}{% endblock %}"),
    (
        "{% extends 'a.twig' %}{% block a %}{{ parent() }}{% endblock %}",
        "{% extends 'a.twig' %}{% block a %}{{ super() }}{% endblock %}",
    ),
    (
        "{% block a %}{% endblock %}{{ block('a') }}",
        "{% block a %}{% endblock %}{{ self.a() }}",
    ),
    (
        "{% include 'a' %}",
        "{% with %}{% include 'a' %}{% endwith %}",
    ),
    (
        "{{ include('a') }}",
        "{% with %}{% include 'a' %}{% endwith %}",
    ),
    (
        "{% include ['a', 'b'] ignore missing with {x: 1} %}",
        "{% with x = 1 %}{% include ['a', 'b'] ignore missing %}{% endwith %}",
    ),
    (
        "{% include 'a' with {x: y, z: x} %}",
        "{% with (x, z) = (twig_value(y), twig_value(x)) %}{% include 'a' %}{% endwith %}",
    ),
    (
        "{% include 'a' with {x: 1} only %}",
        "{{ twig_include('a', {'x': 1}, false) }}",
    ),
    (
        "{% include 'a' ignore missing only %}",
        "{{ twig_include('a', {}, true) }}",
    ),
    (
        "{% with {x: 1} %}{{ x }}{% endwith %}",
        "{% with x = 1 %}{{ x }}{% endwith %}",
    ),
    (
        "{% import 'f' as f %}{{ f.a(b, 1) }}",
        "{% import 'f' as f %}{{ f.a(twig_value(b), 1) }}",
    ),
    (
        "{% from 'f' import a as b %}{{ b() }}",
        "{% from 'f' import a as b %}{{ b() }}",
    ),
    (
        "{% macro a(b, c = 't') %}{{ b }}{% endmacro %}",
        "{% macro a(b=none, c='t') %}{{ b }}{% endmacro %}",
    ),
    (
        "{% spaceless %}<a> <b>{% endspaceless %}",
        "{% filter spaceless|safe %}<a> <b>{% endfilter %}",
    ),
    (
        "{% filter upper %}a{% endfilter %}",
        "{% filter upper %}a{% endfilter %}",
    ),
    (
        "{% autoescape false %}{{ a }}{{ a|raw }}{% endautoescape %}{{ a }}",
        "{{ a|safe }}{{ a|safe }}{{ a }}",
    ),
    (
        "{% autoescape %}{{ a }}{{ a|raw }}{% endautoescape %}",
        "{{ a|twig_escape }}{{ a|safe }}",
    ),
    ("{% do a|upper %}", "{% set twig_unused = a|upper %}"),
    ("{% flush %}", ""),
];

#[test]
fn cases() {
    let mut wrong = Vec::new();
    for (twig, jinja) in CASES {
        let out = translate(twig, "t.twig").unwrap_or_else(|e| e.to_string());
        if out != *jinja {
            wrong.push(format!("{twig}\n  want {jinja}\n  got  {out}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn text_untouched() {
    for s in [
        "<script>var o = {a:1}; if (x ? y : z) {}</script>",
        "a { b } % # {\n\n}} %} #}\n",
        "body{color:red}@media x{a{b:c}}",
        "\u{feff}é 🐍 {",
        "",
    ] {
        assert_eq!(ok(s), s);
    }
}

#[test]
fn raw_blocks_untouched() {
    for name in ["raw", "verbatim"] {
        for body in [
            "{{ a ? b : c }}",
            "{% if %}{# {{ '",
            " {% endrawx %} é\n\n",
            "{",
        ] {
            let src = format!("{{% {name} %}}{body}{{% end{name} %}}");
            assert_eq!(ok(&src), format!("{{% raw %}}{body}{{% endraw %}}"));
        }
    }
}

#[test]
fn unsupported_is_loud() {
    let e = translate("line1\n{{ a matches '/x/' }}", "theme/index.twig").unwrap_err();
    assert_eq!((e.file.as_str(), e.line), ("theme/index.twig", 2));
}

/// What fails, the line and column, and a word from the message or the hint.
const ERRORS: &[(&str, usize, usize, &str)] = &[
    // Not supported.
    ("a\n é{{ x matches '/a/' }}", 2, 8, "starts with"),
    ("{% embed 'a' %}{% endembed %}", 1, 4, "include"),
    ("{% use 'a' %}", 1, 4, "blocks"),
    ("{% sandbox %}{% endsandbox %}", 1, 4, "sandbox"),
    ("{% cache 1 %}", 1, 4, "cache"),
    (
        "{{ template_from_string('a') }}",
        1,
        4,
        "template_from_string",
    ),
    ("{{ source('a') }}", 1, 4, "source"),
    ("{{ constant('A') }}", 1, 4, "constant"),
    ("{{ x is constant('A') }}", 1, 9, "constant"),
    ("{{ dump(x) }}", 1, 4, "dump"),
    ("{{ random(x) }}", 1, 4, "random"),
    ("{{ attribute(a, b, [1]) }}", 1, 4, "attribute"),
    ("{{ a.b(1) }}", 1, 6, "method"),
    ("{{ date('now') }}", 1, 4, "date"),
    ("{{ d|date_modify('+1 day') }}", 1, 6, "date"),
    ("{{ '%s'|format(a) }}", 1, 9, "~"),
    ("{{ a|filter(v => v) }}", 1, 15, "for"),
    ("{{ a|nope }}", 1, 6, "striptags"),
    ("{{ a|e('js') }}", 1, 8, "html"),
    ("{% autoescape 'js' %}{% endautoescape %}", 1, 15, "html"),
    ("{{ _context }}", 1, 4, "_context"),
    (
        "{% for a in b %}{{ loop.parent.x }}{% endfor %}",
        1,
        25,
        "set",
    ),
    (
        "{% for a in b %}{{ loop.nope }}{% endfor %}",
        1,
        25,
        "revindex0",
    ),
    (
        "{% for a in b if c %}{{ loop.last }}{% endfor %}",
        1,
        30,
        "condition",
    ),
    (
        "{% for a in b if loop.index > 1 %}{% endfor %}",
        1,
        23,
        "condition",
    ),
    (
        "{% for a in b %}{% else %}{{ loop.index }}{% endfor %}",
        1,
        35,
        "else",
    ),
    (
        "{% for a in b if n < 2 %}{% set n = n + 1 %}{% endfor %}",
        1,
        45,
        "if",
    ),
    ("{% include 'a' with b %}", 1, 21, "map"),
    ("{% with {a: 1} only %}{% endwith %}", 1, 1, "only"),
    ("{% set pages = [1] %}", 1, 8, "Pico"),
    ("{% set range = 1 %}", 1, 8, "taken"),
    ("{% set größe = 1 %}", 1, 8, "a to z"),
    (
        "{% if x %}{% macro a() %}{% endmacro %}{% endif %}",
        1,
        11,
        "top",
    ),
    (
        "{% import _self as m %}{{ m.a() }}{% macro a() %}{% endmacro %}",
        1,
        29,
        "above",
    ),
    ("{% macro a() %}{% endmacro %}{{ a }}", 1, 33, "both"),
    ("{% macro meta() %}{% endmacro %}", 1, 10, "both"),
    (
        "{% macro a() %}{{ block('x') }}{% endmacro %}",
        1,
        19,
        "argument",
    ),
    (
        "{% import 'f' as f %}{% macro a() %}{{ f.b() }}{% endmacro %}",
        1,
        42,
        "import",
    ),
    ("{% set a = block('x') %}", 1, 12, "straight"),
    ("{% extends ['a', 'b'] %}", 1, 12, "one"),
    // Mistakes in Twig, too.
    ("{{ a", 1, 1, "}}"),
    ("{{ 'a }}", 1, 4, "never closed"),
    ("{{ (a }}", 1, 4, "("),
    ("{{ a b }}", 1, 6, "`b`"),
    ("{{ }}", 1, 3, "value"),
    ("{# a", 1, 1, "#}"),
    ("{% raw %}", 1, 1, "endraw"),
    ("\n{% if a %}", 2, 1, "endif"),
    ("{% if a %}{% endfor %}", 1, 14, "endif"),
    ("{% endif %}", 1, 4, "open"),
    ("{% else %}", 1, 1, "open"),
    ("{% elif a %}", 1, 4, "elseif"),
    ("{% block a %}{% endblock b %}", 1, 26, "`a`"),
    (
        "{% block a %}{% endblock %}{% block a %}{% endblock %}",
        1,
        37,
        "second",
    ),
    ("{% extends 'a' %}\ntext", 2, 1, "block"),
    ("{% extends 'a' %}{{ a }}", 1, 18, "block"),
    ("{{ a|join('x', nope=1) }}", 1, 21, "glue"),
    ("{{ a|upper(1) }}", 1, 12, "none"),
    ("{{ a|replace }}", 1, 6, "more"),
    ("{{ a|trim(side='left', 'x') }}", 1, 24, "last"),
    ("{{ a|join('a', glue='b') }}", 1, 21, "many"),
    ("{% set a, b = 1 %}", 1, 8, "match"),
    ("{{ (a|upper) ?? b }}", 1, 14, "variable"),
    ("{{ (a ~ b) is defined }}", 1, 7, "variable"),
];

#[test]
fn errors() {
    let mut wrong = Vec::new();
    for (source, line, col, word) in ERRORS {
        match translate(source, "t.twig") {
            Ok(out) => wrong.push(format!("{source}\n  gave {out}")),
            Err(e) => {
                let text = e.to_string();
                if (e.line, e.col) != (*line, *col) || !text.contains(word) || e.hint.is_empty() {
                    wrong.push(format!(
                        "{source}\n  want {line}:{col} {word}\n  got  {text}"
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn too_much_is_an_error() {
    let deep = 20_000;
    let nested = |open: &str, close: &str, count| {
        format!("{{{{ {}a{} }}}}", open.repeat(count), close.repeat(count))
    };
    for source in [
        nested("(", ")", deep),
        nested("[", "]", deep),
        nested("{'a':", "}", deep),
        nested("not ", "", deep),
        nested("-", "", deep),
        nested("a ? ", " : b", deep),
        nested("a ?: ", "", deep),
        nested("(", " ?: b)", 30),
        nested("a ~ ", "", deep),
        nested("a[", "]", deep),
        nested("\"#{", "}\"", deep),
        nested("", ".b", deep),
        nested("", "|upper", deep),
        nested("", " + 1", deep),
        "{% if a %}".repeat(deep),
        "{% for a in b %}".repeat(deep) + &"{% endfor %}".repeat(deep),
        "{% if a %}".to_string() + &"{% elseif b %}".repeat(deep) + "{% endif %}",
    ] {
        fails(&source);
    }
    // But long files are fine.
    ok(&"{% if a %}{{ b }}{% endif %}{ \n".repeat(20_000));
}

#[test]
fn lines_keep_their_numbers() {
    let source = "a\r\n{%- if\n x -%}\n\n{{- y\n}}\n{# c\n -#}\n{% extends_ %}";
    assert_eq!(fails(source).line, 9);
    let source = source.replace(
        "{% extends_ %}",
        "{{ z }}{% endif %}{% set q = 'a\nb' %}\n{{ w }}",
    );
    let out = ok(&source);
    let line_of = |text: &str, find: &str| text[..text.find(find).unwrap()].lines().count();
    for find in ["y\n", "z", "w }}"] {
        let wanted = source.replace("\r\n", "\n");
        let found = out.replace("y \n", "y\n");
        assert_eq!(
            line_of(&found, find),
            line_of(&wanted, find),
            "{find}\n{out}"
        );
    }
}

/// Pico's own theme. Only these lines need another form.
#[test]
fn default_theme() {
    let source = include_str!("fixtures/site_basic/themes/default/index.twig");
    let out = ok(source);
    assert_eq!(source.lines().count(), out.lines().count());
    let lines = source.lines().zip(out.lines());
    let changed: Vec<_> = lines
        .filter(|(from, to)| from != to)
        .map(|(_, to)| to.trim())
        .collect();
    assert_eq!(
        changed,
        [
            "{% if pages._meta.meta.logo %}",
            r#"<a href="{{ 'index'|link }}">"#,
            r#"<img src="{{ pages._meta.meta.logo|url }}" alt="" />"#,
            r#"<div id="title"{{ (' class="tagline"'|safe if pages._meta.meta.tagline else '') }}>"#,
            r#"<a href="{{ 'index'|link }}">"#,
            "{{ pages._meta.meta.tagline|markdown|safe }}",
            r#"<li{% if twig_compare(page.id, '==', current_page.id) %} class="active"{% endif %}>"#,
            "{% for social in twig_values(pages._meta.meta.social) %}",
        ]
    );
}

/// All that the output in this file uses is either in the list for the
/// environment, or surely the same in minijinja.
#[test]
fn required_names_are_complete() {
    let required = required_names();
    let has = |kind, name: &str| required.contains(&(kind, name));
    let mut used = BTreeSet::new();
    let theme = include_str!("fixtures/site_basic/themes/default/index.twig");
    for source in CASES.iter().map(|c| c.0).chain([theme]) {
        let out = ok(source);
        // Only what is in tags, and not in quotes.
        let tags = out.split("{{ ").flat_map(|part| part.split("{% "));
        for tag in tags.skip(1) {
            let tag = tag.split(" }}").next().unwrap_or(tag);
            let tag = tag.split(" %}").next().unwrap_or(tag);
            let code: String = tag.split('\'').step_by(2).collect::<Vec<_>>().join("''");
            let word = |text: &str| -> String {
                let is_word = |c: &char| c.is_ascii_alphanumeric() || *c == '_';
                text.chars().take_while(is_word).collect()
            };
            for (i, _) in code.match_indices('|') {
                used.insert((NameKind::Filter, word(&code[i + 1..])));
            }
            for (i, _) in code.match_indices(" is ") {
                let after = code[i + 4..].trim_start_matches("not ");
                used.insert((NameKind::Test, word(after)));
            }
            for (i, _) in code.match_indices('(') {
                let before = &code[..i];
                let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
                let name = &before[before.trim_end_matches(is_word).len()..];
                let owner = &before[..before.len() - name.len()];
                if name.is_empty()
                    || owner.ends_with(['|', '.'])
                    || owner.ends_with(" is ")
                    || owner.ends_with(" is not ")
                {
                    let is_method = owner.ends_with('.') && name.ends_with("with");
                    if is_method {
                        used.insert((NameKind::Method, name.into()));
                    }
                    continue;
                }
                used.insert((NameKind::Function, name.into()));
            }
        }
    }
    // `defined` and `range` are minijinja's; the rest are macros in the cases.
    let known = [
        "defined", "range", "x", "a", "b", "super", "not", "in", "if", "with",
    ];
    let missing: Vec<_> = used
        .iter()
        .filter(|(kind, name)| !has(*kind, name) && !known.contains(&name.as_str()))
        .collect();
    assert!(missing.is_empty(), "{missing:?}");
    assert!(used.len() > 40, "{used:?}");
}
