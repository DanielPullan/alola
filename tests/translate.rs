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
    ("{{ a ? b : c }}", "{{ (b if twig_true(a) else c) }}"),
    ("{{ a ?: b }}", "{{ (a if twig_true(a) else b) }}"),
    (
        "{{ a ?? b }}",
        "{{ (a if a is defined and a is not none else b) }}",
    ),
    ("{% for i in 1..5 %}", "{% for i in range(1, 5 + 1) %}"),
    (
        "{{ {key: v, 'q': 2} }}",
        "{{ {'key': twig_value(v), 'q': 2} }}",
    ),
    ("{{ x|raw }}", "{{ x|safe }}"),
    ("{{ a starts with 'x' }}", "{{ a.startswith('x') }}"),
    ("{{ a ends with 'x' }}", "{{ a.endswith('x') }}"),
    ("{{ a b-and b }}", "{{ a|bitwise_and(b) }}"),
    // Not `~`, which prints `None` and `True`, and keeps text safe.
    ("{{ a ~ b }}", "{{ twig_concat(a, b) }}"),
    (
        "{% for p in pages if not p.hidden %}",
        "{% for p in pages if not twig_true(p.hidden) %}",
    ),
    // A variable can have the macro's name.
    (
        "{% macro menu(menu) %}{{ menu }}{% endmacro %}{{ _self.Menu(menu) }}",
        "{% macro twig_macro_menu(menu=none) %}{{ menu }}{% endmacro %}{{ twig_macro_menu(twig_value(menu)) }}",
    ),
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
    ("{{ attribute(a, b) }}", "{{ twig_get(a, b, true) }}"),
    ("{{ TRUE }}{{ null }}", "{{ true }}{{ none }}"),
    (
        "{{ 1.50 }}{{ 08 }}{{ 1e+3 }}",
        "{{ 1.5 }}{{ 8 }}{{ 1000.0 }}",
    ),
    ("{{ [1, a,] }}", "{{ [1, twig_value(a)] }}"),
    (
        "{{ {'1': a, (b): c, d} }}",
        "{{ {1: twig_value(a), twig_key(b): twig_value(c), 'd': twig_value(d)} }}",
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
    (
        "{{ a ? '\"x\"' }}",
        "{{ ('\"x\"'|safe if twig_true(a) else '') }}",
    ),
    (
        "{{ a ? '<b>' : b }}",
        "{{ ('<b>'|safe if twig_true(a) else b) }}",
    ),
    (
        "{{ a ?? '<b>' }}",
        "{{ (a if a is defined and a is not none else '<b>'|safe) }}",
    ),
    (
        "{{ c ? (a ? '<b>' : b) : d }}",
        "{{ (('<b>' if twig_true(a) else b) if twig_true(c) else d) }}",
    ),
    // Precedence.
    (
        "{{ a or b and c }}",
        "{{ twig_true(a) or twig_true(b) and twig_true(c) }}",
    ),
    (
        "{% if (a or b) and c %}{% endif %}",
        "{% if (twig_true(a) or twig_true(b)) and twig_true(c) %}{% endif %}",
    ),
    (
        "{% if not (a and b) %}{% endif %}",
        "{% if not (twig_true(a) and twig_true(b)) %}{% endif %}",
    ),
    (
        "{% if not a and b %}{% endif %}",
        "{% if not twig_true(a) and twig_true(b) %}{% endif %}",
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
        "{{ (b if twig_true(a) else (d if twig_true(c) else e)) }}",
    ),
    (
        "{{ a ?? b ?? 'c' }}",
        "{{ (a if a is defined and a is not none else (b if b is defined and b is not none else 'c')) }}",
    ),
    // Only what is surely true or false goes without `twig_true`.
    (
        "{% if '0' %}{% elseif a == b or true %}{% endif %}",
        "{% if twig_true('0') %}{% elif twig_compare(a, '==', b) or true %}{% endif %}",
    ),
    (
        "{% for i in 1..2 %}{{ loop.first ? 1 }}{{ not loop.last }}{% endfor %}",
        "{% for i in range(1, 2 + 1) %}{{ (1 if loop.first else '') }}{{ not loop.last }}{% endfor %}",
    ),
    (
        "{{ loop.first ? 1 }}",
        "{{ (1 if twig_true(loop.first) else '') }}",
    ),
    (
        "{% if block('a') %}{% endif %}",
        "{% if twig_true(twig_concat(self.a())) %}{% endif %}",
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
        "{% for i in twig_values(a) %}{% if twig_compare(twig_math(loop.index, '%', 2), '==', 0) %}{% endif %}{% endfor %}",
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
        "{{ ((a is empty) if twig_true(c) else b) }}",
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
        "{{ a|escape|safe }}{{ a|escape('html')|safe }}",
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
        "{% if twig_true(a) %}1{% elif twig_true(b) %}2{% else %}3{% endif %}",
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
        "{% include a %}",
        "{% with %}{% include twig_names(a, false) %}{% endwith %}",
    ),
    (
        "{% include {b: 'c'} ignore missing %}",
        "{% with %}{% include twig_names({'b': 'c'}, true) ignore missing %}{% endwith %}",
    ),
    (
        "{% include [] %}",
        "{% with %}{% include twig_names([], false) %}{% endwith %}",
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
        "{% import 'f' as twig_file_f %}{% set f = twig_import('f') %}{{ twig_imported(f, twig_file_f).twig_macro_a(twig_value(b), 1) }}",
    ),
    (
        "{% from 'f' import a as b %}{{ b() }}",
        "{% import 'f' as twig_from_1 %}{{ twig_from_1.twig_macro_a() }}",
    ),
    (
        "{% macro a(b, c = 't') %}{{ b }}{% endmacro %}",
        "{% macro twig_macro_a(b=none, c='t') %}{{ b }}{% endmacro %}",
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
    // Arrow functions.
    (
        "{{ a|filter(v => v.x == b) }}",
        "{{ a|filter(twig_arrow('twig_result(twig_compare(v.x, \\'==\\', b))', ['v'], {'b': b})) }}",
    ),
    (
        "{{ a|reduce((c, v) => c, 1) }}",
        "{{ a|reduce(twig_arrow('twig_result(c)', ['c', 'v'], {}), 1) }}",
    ),
    (
        "{{ a|map(v => v.x) }}",
        "{{ a|map(twig_arrow('twig_result(v.x)', ['v'], {})) }}",
    ),
    // A loop whose condition reads what the loop sets.
    (
        "{% for a in b if not c %}{% set c = 1 %}{% endfor %}",
        "{% set twig_loop1 = namespace(c=c, twig_index=0, a=a) %}{% for a in twig_values(b) %}{% set c = twig_loop1.c %}{% set twig_loop1.a = a %}{% if not twig_true(c) %}{% set twig_loop1.twig_index = twig_loop1.twig_index + 1 %}{% set c = 1 %}{% set twig_loop1.c = c %}{% endif %}{% endfor %}{% set c = (twig_loop1.c if c is defined else c) %}",
    ),
    (
        "{{ _context.a }}{{ _context[a] }}{{ _context['x-y'] }}",
        "{{ a }}{{ twig_variable(a) }}{{ ('' if false) }}",
    ),
    // A macro which isn't there.
    ("{{ _self.x(a) }}", "{{ none }}"),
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
    ("{{ source() }}", 1, 4, "source"),
    ("{{ constant('A') }}", 1, 4, "constant"),
    ("{{ x is constant('A') }}", 1, 9, "constant"),
    ("{{ dump(x) }}", 1, 4, "dump"),
    ("{{ random(1, 2, 3) }}", 1, 17, "random"),
    ("{{ attribute(a, b, [1]) }}", 1, 4, "attribute"),
    ("{{ a.b(1) }}", 1, 6, "method"),
    ("{{ date(day=1) }}", 1, 13, "date"),
    ("{{ d|date_modify('+1 day') }}", 1, 6, "date"),
    ("{{ '%s'|format(a) }}", 1, 9, "~"),
    // An arrow function is only an argument of these filters.
    ("{{ a|join(v => v) }}", 1, 11, "filter"),
    ("a\n{{ a|filter(v) }}", 2, 13, "arrow"),
    ("{{ a|reduce(v => v, w => w) }}", 1, 21, "filter"),
    ("{{ a|sort(v => v) }}", 1, 11, "none"),
    ("{% set f = v => v %}", 1, 14, "end of the tag"),
    ("{{ [v => v] }}", 1, 7, "=>"),
    ("{{ max(v => v) }}", 1, 10, "filter"),
    ("{{ (v => v) }}", 1, 7, ")"),
    ("{{ a|filter(() => 1) }}", 1, 14, "value"),
    ("{{ a|filter(1 => 1) }}", 1, 13, "name"),
    ("{{ a|filter((v, v) => v) }}", 1, 17, "second"),
    ("{{ a|filter(pages => 1) }}", 1, 13, "Pico"),
    ("{{ a|filter('is_string') }}", 1, 13, "without"),
    ("{{ a|filter }}", 1, 6, "arrow"),
    (
        "{% macro m() %}{% endmacro %}{{ a|filter(v => _self.m()) }}",
        1,
        53,
        "for",
    ),
    (
        "{% block b %}{% endblock %}{{ a|filter(v => block('b')|upper) }}",
        1,
        45,
        "set",
    ),
    ("{{ a|filter(v => _context[v]) }}", 1, 27, "arrow"),
    ("{{ a|nope }}", 1, 6, "striptags"),
    ("{{ a|e('json') }}", 1, 8, "html_attr"),
    ("{% autoescape 'js' %}{% endautoescape %}", 1, 15, "html"),
    ("{{ _context._key }}", 1, 13, "own"),
    ("{% set _context = 1 %}", 1, 8, "own"),
    ("{{ _context }}", 1, 4, "title"),
    ("{{ _context|keys }}", 1, 4, "title"),
    ("{% for a in _context %}{% endfor %}", 1, 13, "title"),
    (
        "{% macro a() %}{{ _context[b] }}{% endmacro %}",
        1,
        28,
        "macro",
    ),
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
    // The file could read `loop`, which has other numbers there.
    (
        "{% for a in b if n < 2 %}{% set n = n + 1 %}{% include 'c' %}{% endfor %}",
        1,
        45,
        "only",
    ),
    (
        "{% for a in b if n < 2 %}{% set n = n + 1 %}{% block c %}{% endblock %}{% endfor %}",
        1,
        45,
        "block",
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
        "{% macro a() %}{% endmacro %}{% macro a() %}{% endmacro %}",
        1,
        39,
        "second",
    ),
    ("{% macro größe() %}{% endmacro %}", 1, 10, "a to z"),
    // PHP takes these as one name.
    (
        "{% macro a() %}{% endmacro %}{% macro A() %}{% endmacro %}",
        1,
        39,
        "second",
    ),
    ("{% macro Source() %}{% endmacro %}", 1, 10, "own"),
    ("{% import 'f' as f %}{{ f.templateName }}", 1, 27, "own"),
    ("{% from 'f' import blocks %}", 1, 20, "own"),
    // What `_self` has besides macros.
    ("{{ _self.templateName }}", 1, 10, "own"),
    ("{{ _self.getTemplateName() }}", 1, 10, "import"),
    (
        "{{ _self.getM() }}{% macro m() %}{% endmacro %}",
        1,
        10,
        "import",
    ),
    ("{{ _self.renderBlock('b') }}", 1, 10, "import"),
    (
        "{{ _self['m'] }}{% macro m() %}{% endmacro %}",
        1,
        10,
        "dot",
    ),
    ("{% import _self as h %}{{ h['m'] }}", 1, 29, "dot"),
    // Twig allows these only for `_self`.
    (
        "{% import _self as h %}{{ h.m is defined }}",
        1,
        29,
        "_self.m",
    ),
    ("{% import 'f' as f %}{{ f.m ?? 1 }}", 1, 27, "_self.m"),
    // In a block in a block, Twig doesn't know it.
    (
        "{% block a %}{% block b %}{% from 'f' import m as z %}{{ z() }}{% endblock %}{% endblock %}",
        1,
        58,
        "import",
    ),
    // Something else has the name of the import there.
    (
        "{% import 'f' as f %}{% for f in a %}{{ f.m() }}{% endfor %}",
        1,
        41,
        "f",
    ),
    (
        "{% import 'f' as f %}{% for f in a if b %}{% else %}{{ f.m() }}{% endfor %}",
        1,
        56,
        "f",
    ),
    // Their `loop` has other numbers here.
    (
        "{% for a in b if n < 2 %}{% set n = n + 1 %}{{ block('c') }}{% endfor %}",
        1,
        48,
        "if",
    ),
    (
        "{% extends 'b' %}{% block c %}{% for a in b if n < 2 %}{% set n = n + 1 %}{{ parent() }}{% endfor %}{% endblock %}",
        1,
        78,
        "if",
    ),
    (
        "{% for a in b if n < 2 %}{% set n = n + 1 %}{% for c in d %}{% else %}{{ block('c') }}{% endfor %}{% endfor %}",
        1,
        74,
        "if",
    ),
    (
        "{% for a in b if block('c') %}{% endfor %}",
        1,
        18,
        "condition",
    ),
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
    (
        "{% set nav = include('n') %}",
        1,
        14,
        "{% set nav %}{% include … %}{% endset %}",
    ),
    (
        "{% macro a() %}{% include 'b' %}{% endmacro %}",
        1,
        16,
        "only",
    ),
    (
        "{% macro a() %}{{ include('b') }}{% endmacro %}",
        1,
        16,
        "only",
    ),
    ("{% extends ['a', 'b'] %}", 1, 12, "one"),
    // To Twig this is still its own `block()`.
    ("{% from 'f' import a as block %}", 1, 25, "also a function"),
    (
        "{% from 'f' import a as include %}",
        1,
        25,
        "also a function",
    ),
    ("{% from _self import include %}", 1, 22, "also a function"),
    ("{% filter default('x') %}{% endfilter %}", 1, 11, "set"),
    ("{% filter raw|default %}{% endfilter %}", 1, 15, "set"),
    ("{% filter join(',', '&') %}{% endfilter %}", 1, 11, "set"),
    ("{% filter join %}{% endfilter %}", 1, 11, "set"),
    ("{% filter raw|link %}{% endfilter %}", 1, 15, "set"),
    ("{% filter number_format %}{% endfilter %}", 1, 11, "set"),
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
    let chain = |tag: &str, count| {
        let filters = vec!["upper"; count].join("|");
        format!("{{% {tag} {filters} %}}x{{% end{tag} %}}")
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
        nested("a and ", "", deep),
        nested("a == b or ", "", deep),
        nested("a() ~ ", "", deep),
        nested("", " is defined", deep),
        nested("", "[0]", deep),
        chain("apply", deep),
        chain("filter", deep),
        chain("apply", 101),
    ] {
        fails(&source);
    }
    assert_eq!(fails(&format!("\n\n{}", chain("apply", 101))).line, 3);
    ok(&chain("apply", 100));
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
            "<title>{% if twig_true(meta.title) %}{{ meta.title }} | {% endif %}{{ site_title }}</title>",
            "{% if twig_true(meta.description) %}",
            "{% if twig_true(meta.robots) %}",
            "{% if twig_true(current_page) %}",
            r#"<body{% if twig_true(config.theme_config.widescreen) %} class="widescreen"{% endif %}>"#,
            "{% if twig_true(pages._meta.meta.logo) %}",
            r#"<a href="{{ 'index'|link }}">"#,
            r#"<img src="{{ pages._meta.meta.logo|url }}" alt="" />"#,
            r#"<div id="title"{{ (' class="tagline"'|safe if twig_true(pages._meta.meta.tagline) else '') }}>"#,
            r#"<a href="{{ 'index'|link }}">"#,
            "{{ pages._meta.meta.tagline|markdown|safe }}",
            "{% for page in pages(depthOffset=-1) if twig_true(page.title) and not twig_true(page.hidden) %}",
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
        "defined",
        "range",
        "namespace",
        "a",
        "super",
        "not",
        "in",
        "if",
        "with",
    ];
    let missing: Vec<_> = used
        .iter()
        .filter(|(kind, name)| !has(*kind, name) && !known.contains(&name.as_str()))
        .filter(|(_, name)| !name.starts_with("twig_macro_") && !name.starts_with("twig_from_"))
        .collect();
    assert!(missing.is_empty(), "{missing:?}");
    assert!(used.len() > 40, "{used:?}");
}
