//! Templates and what Twig 1.44 prints for them. `cargo xtask twig-cases`
//! writes them to `corpus/twig/cases.json`, for a check with the real Twig.

/// The files of every site that tests make.
pub const BASE_SITE: &[(&str, &str)] = &[
    ("themes/default/index.twig", "{{ content }}"),
    ("themes/default/pico-theme.yml", "api_version: 3"),
    ("content/index.md", "---\nTitle: Home\n---\nWelcome"),
];

/// The further files of the site which the templates below are rendered for.
pub const SMALL_SITE: &[(&str, &str)] = &[
    ("content/sub/index.md", "---\nTitle: Sub\nRank: 2\n---\nSub"),
    (
        "content/sub/page.md",
        "---\nTitle: Page\nRank: 1\n---\n*Hi* %meta.title%",
    ),
    ("content/2020.md", "---\nTitle: Year\n---\nYear"),
    ("content/_meta.md", "---\nLogo: l.png\n---\n"),
];

/// The variables that the templates use besides Pico's, as JSON.
pub const VARIABLES: &str = r#"{
    "t": true,
    "f": false,
    "n": null,
    "nothing": null,
    "two": 2.0,
    "word": "word",
    "html": "<b>",
    "lines": "a\n<",
    "zero": 0,
    "text0": "0",
    "list": ["a", "b", "c"],
    "map": {"k1": "v1", "k2": "v2"},
    "deep": {"a": {"b": "c"}},
    "o": "context"
}"#;

/// One file, and what Twig prints.
pub const PRINTS: &[(&str, &str)] = &[
    (
        "{{ t }}{{ f }}{{ nothing }}{{ two }}{{ missing.a.b }}",
        "12",
    ),
    ("{{ 'a' ~ t ~ nothing ~ two }}", "a12"),
    ("{{ word and 5 }}{{ nothing or 'x' }}{{ f and t }}", "11"),
    (
        "{{ 1 + 2 * 3 }} {{ 2 ** 3 ** 2 }} {{ 7 // 2 }} {{ -7 % 3 }}",
        "7 512 3 -1",
    ),
    ("{{ 1 < 2 ? 'y' : 'n' }}{{ '1' == 1 ? 'y' : 'n' }}", "yy"),
    (
        "{{ missing ?? nothing ?? 'last' }}{{ word ?? 'no' }}",
        "lastword",
    ),
    ("{{ missing ?: 'or' }}{{ f ? 'x' }}", "or"),
    (
        "{{ deep.a.b }}{{ deep['a']['b'] }}{{ map[list[9]] }}{{ list[1] }}",
        "ccb",
    ),
    (
        "{{ 'a' in list ? 1 }}{{ 'z' not in list ? 2 }}{{ 'or' in word ? 3 }}",
        "123",
    ),
    (
        "{{ word starts with 'w' ? 1 }}{{ missing ends with 'd' ? 2 }}",
        "1",
    ),
    ("{{ 6 b-and 3 }}", "2"),
    ("{{ \"#{word}-#{1 + 1}\" }}", "word-2"),
    // Escaping.
    ("{{ html }}{{ html|raw }}{{ '<i>' }}", "&lt;b&gt;<b><i>"),
    ("{{ '<i>' ~ word }}", "&lt;i&gt;word"),
    (
        "{{ t ? '<i>' : html }}{{ f ? '<i>' : html }}",
        "<i>&lt;b&gt;",
    ),
    (
        "{{ html|raw|upper }}{{ html|e }}{{ html|e|upper }}",
        "&lt;B&gt;&lt;b&gt;&amp;LT;B&amp;GT;",
    ),
    (
        "{{ lines|nl2br }}{{ lines|raw|nl2br }}",
        "a<br />\n&lt;a<br />\n<",
    ),
    (
        "{% set a = html|raw %}{{ a }}{% set b %}{{ html|raw }}{% endset %}{{ b }}",
        "&lt;b&gt;<b>",
    ),
    ("{% set a = '<i>' %}{{ a }}", "&lt;i&gt;"),
    (
        "{% autoescape false %}{{ html }}{% endautoescape %}{{ html }}",
        "<b>&lt;b&gt;",
    ),
    (
        "{% autoescape %}{{ html }}{{ html|raw }}{% endautoescape %}",
        "&lt;b&gt;<b>",
    ),
    (
        "{{ word|markdown }}{{ word|markdown|upper }}",
        "<p>word</p>&lt;P&gt;WORD&lt;/P&gt;",
    ),
    (
        "{% filter upper %}{{ html }}<i>{% endfilter %}",
        "&amp;LT;B&amp;GT;&lt;I&gt;",
    ),
    (
        "{% filter raw %}<i>{% endfilter %}{% filter upper|raw %}<i>{% endfilter %}",
        "<i><I>",
    ),
    (
        "{% spaceless %}<a> <b>{{ html }}{% endspaceless %}",
        "<a><b>&lt;b&gt;",
    ),
    // Loops.
    (
        "{% for v in map %}{{ v }}{% endfor %}{% for v in word %}{{ v }}{% endfor %}",
        "v1v2",
    ),
    (
        "{% for k, v in map %}{{ k }}{{ v }}{% endfor %}{% for k, v in list %}{{ k }}{{ v }}{% endfor %}",
        "k1v1k2v20a1b2c",
    ),
    (
        "{% for v in list %}{{ loop.index }}{{ loop.last ? '.' : ',' }}{% endfor %}",
        "1,2,3.",
    ),
    ("{% for v in missing %}{% else %}none{% endfor %}", "none"),
    (
        "{% for i in 3..1 %}{{ i }}{% endfor %}{% for i in 1..3 if i != 2 %}{{ i }}{% endfor %}",
        "32113",
    ),
    (
        "{% set n = 0 %}{% for i in 1..3 %}{% set n = n + i %}{% endfor %}{{ n }}",
        "6",
    ),
    (
        "{% for i in 1..3 %}{% set x = (x ?? 0) + 1 %}{{ x }}{% endfor %}[{{ x ?? 'gone' }}]",
        "123[gone]",
    ),
    (
        "{% set n = 0 %}{% for i in 1..2 %}{% for j in 1..2 %}{% if t %}{% set n = n + 1 %}{% endif %}{% endfor %}{% endfor %}{{ n }}",
        "4",
    ),
    (
        "{% set n = '' %}{% for i in 1..2 %}{% set n %}{{ n }}{{ i }}{% endset %}{% endfor %}{{ n }}",
        "12",
    ),
    (
        "{% set n = 1 %}{% for i in [] %}{% else %}{% set n = 2 %}{% set q = 3 %}{% endfor %}{{ n }}{{ q ?? '-' }}",
        "2-",
    ),
    (
        "{% for i in 1..2 %}{% set o = o ~ i %}{% endfor %}{{ o }}",
        "context12",
    ),
    (
        "{% set i = 9 %}{% for i in 1..2 %}{% set i = 5 %}{% endfor %}{{ i }}",
        "9",
    ),
    (
        "{% for i in 1..2 %}{% with {n: 1} %}{% set n = 7 %}{% set m = 1 %}{% endwith %}{{ m ?? '-' }}{% endfor %}",
        "--",
    ),
    (
        "{% for a in list %}{% if loop.index % 2 == 0 %}{{ a }}{% endif %}{% endfor %}",
        "b",
    ),
    // The loop's own variable, set in `else`.
    (
        "{% for i in ['X', 'Y'] %}{{ i }}{% else %}{% set i = 'none' %}{% endfor %}",
        "XY",
    ),
    (
        "{% set i = 9 %}{% for i in ['X', 'Y'] %}{{ i }}{% else %}{% set i = 'none' %}{% endfor %}{{ i }}",
        "XY9",
    ),
    (
        "{% set i = 1 %}{% for i in [] %}{% else %}{% set i = 2 %}{% endfor %}{{ i }}",
        "1",
    ),
    (
        "{% set i = 1 %}{% for i in [] %}{% else %}{{ i }}{% set i = 2 %}{{ i }}{% endfor %}{{ i }}",
        "121",
    ),
    (
        "{% set v = 1 %}{% for k, v in map %}{{ k }}{{ v }}{% else %}{% set k = 2 %}{% set v = 3 %}{% endfor %}{{ k ?? '-' }}{{ v }}",
        "k1v1k2v2-1",
    ),
    (
        "{% set v = 1 %}{% for k, v in [] %}{% else %}{% set k = 2 %}{% set v = 3 %}{{ k }}{{ v }}{% endfor %}{{ k ?? '-' }}{{ v }}",
        "23-1",
    ),
    (
        "{% for i in 1..2 %}{% for i in ['a'] %}{{ i }}{% else %}{% set i = 7 %}{% endfor %}{{ i }}{% endfor %}",
        "a1a2",
    ),
    (
        "{% for i in 1..2 %}{% for j in [] %}{% else %}{% set i = 7 %}{% set j = 8 %}{{ i }}{{ j }}{% endfor %}{{ i }}{{ j ?? '-' }}{% endfor %}",
        "787-787-",
    ),
    // `'0'` is false, in all conditions.
    (
        "{% if text0 %}a{% elseif '0' %}b{% else %}c{% endif %}",
        "c",
    ),
    (
        "{% if not text0 %}a{% endif %}{% if not '0' %}b{% endif %}",
        "ab",
    ),
    (
        "{% if word and text0 %}a{% endif %}{% if text0 or '0' %}b{% endif %}{{ word and '0' }}{{ text0 or word }}",
        "1",
    ),
    (
        "{{ text0 ? 'a' : 'b' }}{{ '0' ? 'a' : 'b' }}{{ text0 ?: 'c' }}{{ '0' ?: 'd' }}{{ word ?: 'e' }}",
        "bbcdword",
    ),
    (
        "{% for v in ['0', 'a', 0, 'b', ''] if v %}{{ v }}{% endfor %}",
        "ab",
    ),
    (
        "{% if html ? '0' : 1 %}a{% endif %}{% if text0|upper %}b{% endif %}",
        "",
    ),
    // `set` and macros give an object, which is true, unless it is empty.
    (
        "{% set a %}0{% endset %}{% set b %}{% endset %}{{ a ? 'a' }}{{ b ? 'b' }}{{ a ?: 'c' }}{{ not b }}",
        "a01",
    ),
    (
        "{% macro m(a) %}{{ a }}{% endmacro %}{{ _self.m(0) ? 'a' }}{{ _self.m('') ? 'b' }}",
        "a",
    ),
    // `raw` gives back what it got: text from `block()`, but an object from
    // `set` or a macro.
    (
        "{% block a %}0{% endblock %}{% if block('a')|raw %}T{% endif %}{{ block('a')|raw|raw ?: 'F' }}",
        "0F",
    ),
    (
        "{% block a %}<b>{% endblock %}{% set x = block('a')|raw %}{{ x }}{{ block('a')|raw }}{{ block('a')|raw|raw }}",
        "<b>&lt;b&gt;<b><b>",
    ),
    (
        "{% block a %}<b>{% endblock %}{{ block('a')|raw|default('x') }}{{ block('a')|raw|upper }}",
        "<b>&lt;b&gt;&lt;B&gt;",
    ),
    (
        "{% set a %}0{% endset %}{% if a|raw %}T{% endif %}{% set b = a|raw %}{{ b ? 'T' }}",
        "TT",
    ),
    (
        "{% set a %}<b>{% endset %}{% set b = a|raw %}{{ b }}{{ a|raw|default('x') }}{{ a|raw|upper }}",
        "<b><b>&lt;B&gt;",
    ),
    (
        "{% macro m(a) %}<b>{{ a }}{% endmacro %}{% macro n(a) %}{{ a }}{% endmacro %}{% set b = _self.m(1)|raw %}{{ b }}{{ _self.n(0)|raw ? 'T' }}{{ _self.m(1)|raw|upper }}",
        "<b>1T&lt;B&gt;1",
    ),
    ("{% set a = missing|raw %}{{ a is null ? 1 }}", "1"),
    // So does `default`, but filters which make new text don't.
    (
        "{% set a %}<b>{% endset %}{{ a|default('x') }}{{ a|upper }}{{ ''|default('<i>') }}",
        "<b>&lt;B&gt;&lt;i&gt;",
    ),
    // Such an object is no number, but the hint's `~ ''` makes it text.
    (
        "{% set a %}5{% endset %}{{ (a ~ '') > 3 ? 'T' }}{{ (a ~ '') + 1 }}{{ -(a ~ '') }}{{ (a ~ '') is odd ? 'O' }}{{ (a ~ '') is divisible by(5) ? 'D' }}",
        "T6-5OD",
    ),
    (
        "{% set a %}5{% endset %}{{ a == '5' ? 1 }}{{ a == true ? 2 }}{{ a is same as('5') ? 3 }}{{ a is same as(a ~ '') ? 4 }}",
        "12",
    ),
    (
        "{% set a %}{% endset %}{{ a is same as('') ? 1 }}{{ a == false ? 2 }}{{ a|default('d') }}",
        "12d",
    ),
    // Null and other odd values.
    (
        "{{ missing|link }} {{ 'index'|link }} {{ 'a'|link }}{{ missing|join(',') }}{{ 'a'|join(',') }}{{ []|default('d') }}{{ 0|default('d') }}{{ missing|upper }}",
        "http://x/ http://x/ http://x/aad0",
    ),
    (
        "{{ -3 is odd ? 1 }}{{ -3 is even ? 2 }}{{ missing is even ? 3 }}",
        "13",
    ),
    // But a block's text is only text.
    (
        "{% block a %}0{% endblock %}{{ block('a') ? 'a' : 'b' }}{% block b %}x{% endblock %}{{ block('b') ? 'c' }}",
        "0bxc",
    ),
    (
        "{{ [] ? 1 }}{{ [0] ? 2 }}{{ zero ? 3 }}{{ 0.0 ? 4 }}{{ two ? 5 }}{{ missing ? 6 }}",
        "25",
    ),
    // Setting.
    (
        "{{ {a: missing}.a is defined ? 1 }}{{ [missing][0] is defined ? 2 }}{{ {a: 1}.b is defined ? 3 }}",
        "12",
    ),
    (
        "{% set a, b = 1, 2 %}{% set a, b = b, a %}{{ a }}{{ b }}",
        "21",
    ),
    (
        "{% set a = missing %}{{ a is defined ? 'y' : 'n' }}{{ missing is defined ? 'y' : 'n' }}",
        "yn",
    ),
    (
        "{% filter upper %}{% set a = 1 %}x{% endfilter %}{{ a ?? '-' }}",
        "X-",
    ),
    (
        "{% with {a: word, word: 'x'} %}{{ a }}{{ word }}{% endwith %}{{ a ?? '-' }}{{ word }}",
        "wordx-word",
    ),
    ("{% do word|upper %}{% flush %}{# {{ no }} #}.", "."),
    // Tests.
    (
        "{{ nothing is null ? 1 }}{{ missing is null ? 2 }}{{ word is not null ? 3 }}",
        "123",
    ),
    (
        "{{ [] is empty ? 1 }}{{ 3 is odd ? 2 }}{{ 6 is divisible by(3) ? 3 }}{{ not (1 is same as('1')) ? 4 }}",
        "1234",
    ),
    // Macros.
    (
        "{% macro m(a, b = 'd') %}[{{ a }}{{ b }}{{ o }}{{ word }}]{% endmacro %}{% import _self as x %}{{ x.m('<i>') }}{{ _self.m(1, 2) }}",
        "[&lt;i&gt;d][12]",
    ),
    (
        "{% macro m(n) %}{{ n }}{% import _self as s %}{% if n > 0 %}{{ s.m(n - 1) }}{% endif %}{% endmacro %}{% from _self import m as go %}{{ go(2) }}",
        "210",
    ),
    (
        "{% macro m(a) %}{{ a is defined ? 'y' : 'n' }}{{ a is null ? 'y' : 'n' }}{% endmacro %}{{ _self.m() }}{{ _self.m(missing) }}",
        "yyyy",
    ),
    (
        "{% macro m() %}{% for i in 1..2 %}{% set o = o ~ i %}{{ o }}{% endfor %}{% endmacro %}{{ _self.m() }}{{ o }}",
        "112context",
    ),
    // Blocks.
    (
        "{% block a %}x{% set z = 1 %}{% endblock %}{{ block('a') }}{{ z ?? '-' }}",
        "xx-",
    ),
    ("{% block a word|upper %}", "WORD"),
    (
        "{% for i in 1..2 %}{% block a %}{{ i }}{% set i = 7 %}{% endblock %}{{ i }}{% endfor %}",
        "1122",
    ),
    // Whitespace.
    ("{% if t %}\na\n{% endif %}\nb\n", "a\nb\n"),
    (
        "a \n {%- if t -%} \n b {{- word -}} \n c {%~ endif ~%} \n d",
        "abwordc\n d",
    ),
    ("{{ word }}\n{# c #}\nx{# c #}\n\ny", "word\nx\ny"),
    ("{% raw %}\n{{ a }}\n{% endraw %}\nb", "\n{{ a }}\n\nb"),
    (
        "{% verbatim %}{% raw %}x{% endraw %}{% endverbatim %}",
        "{% raw %}x{% endraw %}",
    ),
    (
        "{% import _self as m %}\n\na{% autoescape %}\nb{% endautoescape %}\nc{% flush %}\nd",
        "\nabcd",
    ),
    ("{ {%- if t %}{{- word }}{% endif %}", "{word"),
    ("{% if t %}{%- endif %}\r\nx\r\n", "x\n"),
    ("{% if t -%}{% endif %}\n\nx", "\nx"),
    ("{% for i in 1..2 %}{% set x = i %}{% endfor %}\n\nx", "\nx"),
    (
        "{% set x = 1 %}{% for i in 1..2 -%}\n\n{% set x = i %}{% endfor ~%}\n\nx",
        "\n\nx",
    ),
];

/// One file, and what Twig prints for a site which has `autoescape: false`.
pub const UNESCAPED: &[(&str, &str)] = &[
    ("{{ html }}{{ html|e }}{{ html|raw }}", "<b>&lt;b&gt;<b>"),
    (
        "{% set a %}0{% endset %}{% if a %}T{% endif %}{% set b %}{% endset %}{% if b %}F{% endif %}",
        "T",
    ),
    (
        "{% macro m(a) %}{{ a }}{% endmacro %}{{ _self.m(html) }}{{ _self.m(0) ? 'T' }}{% autoescape %}{{ _self.m(html) }}{% endautoescape %}",
        "<b>T<b>",
    ),
    (
        "{% set a %}{{ html }}{% endset %}{{ a }}{% autoescape %}{{ a }}{{ html }}{{ a|upper }}{% endautoescape %}",
        "<b><b>&lt;b&gt;&lt;B&gt;",
    ),
    (
        "{% block a %}0{% endblock %}{{ block('a') ? 'T' : 'F' }}",
        "0F",
    ),
];

/// Several files. The first is printed.
pub const FILES: &[(&[(&str, &str)], &str)] = &[
    (
        &[
            (
                "a",
                "\n{% extends 'b' %}\n{% set s = 1 %}\n{% block x %}{{ parent() }}-{{ s }}{{ html }}{% endblock %}\n",
            ),
            ("b", "<{% block x %}p{% endblock %}>"),
        ],
        "<p-1&lt;b&gt;>",
    ),
    (
        &[
            ("a", "{% extends 'b' %}{% block x %}2{% endblock %}"),
            ("b", "{% extends 'c' %}{% block y %}3{% endblock %}"),
            (
                "c",
                "{% block x %}{% endblock %}{% block y %}{% endblock %}{{ block('x') }}",
            ),
        ],
        "232",
    ),
    (
        &[
            (
                "a",
                "{% include 'b' %}{{ v ?? '-' }}{% include 'b' with {o: 1} %}{% include 'b' with {o: 1} only %}{{ o }}",
            ),
            ("b", "[{{ o }}{{ word }}{% set v = 1 %}{% set o = 2 %}]"),
        ],
        "[contextword]-[1word][1]context",
    ),
    (
        &[
            (
                "a",
                "{% include 'no' ignore missing %}{% include ['no', 'b'] %}{{ include('b', {o: 5}) }}{% include 'no' ignore missing only %}",
            ),
            ("b", "{{ o }}"),
        ],
        "context5",
    ),
    (
        &[
            (
                "a",
                "{% set n = 'b' %}{% include n %}{% set n = {x: 'no', y: 'b'} %}{% include n %}{% include n only %}{% include [o, n.x] ignore missing %}",
            ),
            ("b", "b"),
        ],
        "bbb",
    ),
    (
        &[
            (
                "a",
                "{% for i in 1..2 %}{% include 'b' %}{{ v ?? '-' }}{% endfor %}",
            ),
            ("b", "{{ i }}{% set v = i %}{% set i = 9 %}"),
        ],
        "1-2-",
    ),
    (
        &[
            (
                "a",
                "{% import 'f' as f %}{% from 'f' import two as deux, one %}{{ f.two(html) }}{{ deux(1) }}{{ one() }}",
            ),
            (
                "f",
                "{% macro one() %}1{% endmacro %}{% macro two(a) %}{{ a }}{{ _self.one() }}{{ o }}{% endmacro %}",
            ),
        ],
        "&lt;b&gt;1111",
    ),
    (
        &[
            (
                "a",
                "{% set q = 1 %}{% macro m(p) %}{% include 'b' with {p: p} only %}{% endmacro %}{{ _self.m(3) }}",
            ),
            ("b", "[{{ p }}{{ q }}{{ o }}]"),
        ],
        "[3]",
    ),
    (
        &[
            (
                "a",
                "{% extends 'b' %}{% block x %}{% set p = parent()|raw %}{{ p }}{{ parent()|raw }}{% endblock %}",
            ),
            ("b", "{% block x %}<b>{% endblock %}"),
        ],
        "&lt;b&gt;<b>",
    ),
    (
        &[
            (
                "a",
                "{% include 'q' with {items: missing.x} only %}{% include 'q' with {items: missing.x} %}{% include 'q' only %}",
            ),
            ("q", "{{ items is defined ? 'y' : 'n' }}"),
        ],
        "yyn",
    ),
    (
        &[
            ("a", "{% extends 'b' %}{% set t = '0' %}"),
            ("b", "{% if t %}x{% else %}y{% endif %}"),
        ],
        "y",
    ),
];
