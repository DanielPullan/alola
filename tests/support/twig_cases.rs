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
    "odd": "\u0000\u0001\u0002\u0003\u0004\u0005\u0006\u0007\b\t\n\u000b\f\r\u000e\u000f\u0010\u0011\u0012\u0013\u0014\u0015\u0016\u0017\u0018\u0019\u001a\u001b\u001c\u001d\u001e\u001f !\"\u0023$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~\u007f\u0080\u009f\u00a0\u00e9\u00ff\u0100\u20ac\u2028\ufeff\uffff\ud83d\ude00",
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
    // Arrow functions.
    (
        "{{ [{x: 1, y: 1}, {x: 2}, {x: 3, y: 0}]|filter(p => not p.y)|length }}{{ list|filter(v => v != 'b')|keys|join(',') }}{{ list|filter((v, k) => k > 0)|join(',') }}",
        "20,2b,c",
    ),
    (
        "{{ map|reduce((c, v) => c ~ v, 'i') }}|{{ [1, 2]|reduce((c, v) => c + v) }}|{{ [1, 2]|reduce((c, v) => c + v, 5) }}|{{ [1, 2]|reduce(initial=0, arrow=(c, v) => c + v) }}|{{ [1, 2]|reduce(c => c + 1, 0) }}",
        "iv1v2|3|8|3|2",
    ),
    (
        "{% set x = 'b' %}{% set v = 'V' %}{{ list|filter(v => v == x)|join(',') }}{{ v }}{{ list|filter(w => w == 'a')|join }}{{ w ?? '-' }}",
        "bVa-",
    ),
    (
        "{{ ['0', 'a', 0, '']|filter(v => v)|join(',') }}{{ list|filter((v) => v == 'a' ? 1 : 0)|join }}{{ list|filter(arrow = v => v == 'a')|join }}",
        "aaa",
    ),
    (
        "{{ [[1, 2], [3]]|filter(v => v|filter(w => w > 2 and v)|length)|length }}{{ [[1, 2], [3]]|reduce((c, v) => c|merge(v), [])|join(',') }}",
        "11,2,3",
    ),
    (
        "{{ []|filter(v => v) is empty ? 'E' }}{{ []|reduce((c, v) => v) is null ? 'N' }}{{ []|reduce((c, v) => v, 3) }}{{ [missing]|filter(v => v is defined)|length }}",
        "EN31",
    ),
    (
        "{{ {b: 1, a: 2}|filter(v => true)|keys|join }}{{ [1, 2, 3]|filter(v => v > 1)|merge([9])|keys|join }}{{ {a: 1, b: 2}|filter(_ => _ > 1)|keys|join }}",
        "ba012b",
    ),
    (
        "{% for p in list|filter(v => v != 'a') %}{{ loop.index }}{{ p }}{{ loop.last ? '.' }}{% endfor %}{% for a in list|filter(v => v != 'a') if a != 'b' %}{{ a }}{% endfor %}",
        "1b2c.c",
    ),
    (
        "{% for i in 1..2 %}{{ [1, 2, 3]|filter(v => v > loop.index)|length }}{% endfor %}{% set l = \"it's \\\\ \\\"q\\\"\" %}{{ [l, 'x']|filter(v => v == \"it's \\\\ \\\"q\\\"\")|length }}",
        "211",
    ),
    (
        "{{ pages|filter(p => p.id != 'index')|keys|join(',') }}|{{ pages|filter(p => p.title)|length }}|{{ pages|reduce((c, p) => c + 1, 0) }}|{{ list|filter(v => pages(v)|length)|length }}",
        "2020,sub/index,sub/page,_meta|4|5|0",
    ),
    (
        "{% macro m(a) %}{{ a|filter(v => v != word and v != 'c')|join }}{% endmacro %}{{ _self.m(list) }}{{ list|filter(v => _context['v'] == 'a')|join }}",
        "aba",
    ),
    (
        "{% set a %}0{% endset %}{{ [a, 0]|filter(v => v)|length }}{{ [html]|reduce((c, v) => c ~ v, '') }}{{ [html]|reduce((c, v) => v) }}{{ [a]|reduce((c, v) => v) }}",
        "1&lt;b&gt;&lt;b&gt;0",
    ),
    // Pico's own `map` takes the place of Twig's, and does nothing with a function.
    (
        "{{ map|map((v, k) => k ~ v)|join(',') }}{{ [1, 2]|map(v => 5)|join }}{{ list|map('x')|join }}{{ [{a: 1}, {a: 2}]|map('a')|join }}",
        "v1,v212abc12",
    ),
    // Loops whose condition reads what they set.
    (
        "{% set end = false %}{% for a in list if not end %}{{ a }}{% if a == 'b' %}{% set end = true %}{% endif %}{% endfor %}{{ end ? 'E' }}",
        "abE",
    ),
    (
        "{% for a in list if not end %}{{ a }}{% set end = true %}{% endfor %}{{ end ?? '-' }}",
        "a-",
    ),
    (
        "{% set n = 0 %}{% for a in ['x', 'a', 'y', 'b', 'z'] if a != 'x' and n < 2 %}{{ a }}{{ loop.index }}{{ loop.index0 }}{{ loop.first ? 'F' : '-' }}{% set n = n + 1 %}{% endfor %}{{ n }}",
        "a10Fy21-2",
    ),
    (
        "{% set n = 5 %}{% for a in list if n < 2 %}{{ a }}{% set n = n + 1 %}{% else %}none{{ n }}{% endfor %}{{ n }}",
        "none55",
    ),
    (
        "{% set n = 0 %}{% for a in list if n < 1 %}{{ a }}{% set n = n + 1 %}{% else %}none{% endfor %}{{ n }}",
        "a1",
    ),
    (
        "{% for a in [1, 2, 3, 4] if a != skip %}{{ a }}{% set skip = a + 1 %}{% endfor %}{% for k, v in map if v != last %}{{ k }}{% set last = 'v2' %}{% endfor %}",
        "13k1",
    ),
    (
        "{% for a in list if n ?? true %}{{ a }}{% for b in [1, 2] if not done %}{{ b }}{% set done = true %}{% set n = false %}{% endfor %}{{ done ?? '-' }}{% endfor %}",
        "a1-",
    ),
    (
        "{% for i in 1..2 %}{% for a in list if n ?? true %}{{ a }}{{ loop.index }}{% set n = false %}{% endfor %}{{ loop.index }}{% endfor %}",
        "a112",
    ),
    (
        "{% set v = 1 %}{% for v in [1, 2, 3] if v != 2 %}{{ v }}{% set v = 2 %}{% endfor %}{{ v }}",
        "131",
    ),
    (
        "{% for a in list if _context['st' ~ 'op'] is not defined %}{{ a }}{% set stop = 1 %}{% endfor %}",
        "a",
    ),
    (
        "{% macro m(l) %}{% for a in l if n < 1 %}{{ a }}{% set n = n + 1 %}{% else %}{{ a }}{% endfor %}{% endmacro %}{{ _self.m(list) }}{{ _self.m([]) }}",
        "a",
    ),
    (
        "{% set n = 0 %}{% for a in list if n < 2 %}\n{{ a }}\n{% set n = n + 1 %}\n{% else %}\nnone\n{% endfor %}\nend",
        "a\nb\nend",
    ),
    (
        "{% set n = 9 %}{% for a in list if n < 2 %}\n{{ a }}\n{% set n = n + 1 %}\n{% else %}\nnone{% set n = 5 %}\n{% endfor %}\nend{{ n }}",
        "noneend5",
    ),
    // The `else` still has the last item, if the condition was false for all.
    (
        "{% set a = 9 %}{% for a in list if a == 'q' %}{% else %}[{{ a }}]{% endfor %}{{ a }}{% for k, v in map if false %}{% else %}[{{ k }}{{ v }}]{% endfor %}{% for a in [] if a %}{% else %}[{{ a }}]{% endfor %}",
        "[c]9[k2v2][9]",
    ),
    // Macros before their definition, and those which call each other.
    (
        "\n{{ _self.m(1) }}{% macro m(a) %}[{{ a }}]{% endmacro %}\n{{ _self.m(2) }}",
        "\n[1][2]",
    ),
    (
        "{% import _self as m %}{{ m.a(2) }}{% macro a(n) %}{{ n }}{% import _self as s %}{{ n > 0 ? s.b(n - 1) }}{% endmacro %}{% macro b(n) %}b{{ n }}{{ n > 0 ? _self.a(n - 1) }}{% endmacro %}{{ m.b(1) }}",
        "2b10b10",
    ),
    (
        "{% macro a(n) %}{{ n > 0 ? _self.b(n - 1) }}{% endmacro %}{{ _self.a(1) }}{% macro b(n) %}b{{ n }}{{ o }}{% endmacro %}",
        "b0",
    ),
    (
        "{% set r %}{{ _self.m(1) }}{% endset %}{{ r }}{% for i in 1..2 %}{{ _self.m(i) }}{% endfor %}{% macro m(a = 'd', b = [1]) %}\n[{{ a }}{{ b|join }}]\n{% endmacro %}\n{{ _self.m() }}",
        "[11]\n[11]\n[21]\n[d1]\n",
    ),
    ("{{ _self.nope() }}{{ _self.nope(1) is null ? 'N' }}", "N"),
    // A macro and a variable of the same name.
    (
        "{% macro nav(nav) %}{{ nav }}{% endmacro %}{% set nav = 'V' %}{{ _self.nav(nav) }}{{ nav }}",
        "VV",
    ),
    (
        "{% macro item(x) %}<{{ x }}>{% endmacro %}{% import _self as m %}{% for item in list %}{{ m.item(item) }}{% endfor %}{{ item ?? 'none' }}",
        "<a><b><c>none",
    ),
    (
        "{% import _self as nav %}{% macro word() %}{{ word ?? 'no' }}{% endmacro %}{{ word }}{{ nav.word() }}{% for nav in list %}{{ nav }}{% endfor %}",
        "wordnoabc",
    ),
    (
        "{% macro meta() %}M{% endmacro %}{{ _self.meta() }}{{ meta.title }}{% macro range(a) %}R{{ a }}{% endmacro %}{{ _self.range(1) }}{{ range(1, 2)|join }}",
        "MHomeR112",
    ),
    (
        "{% macro a(x) %}{% set b = 1 %}{{ b }}{{ x ? _self.b() }}{% endmacro %}{% macro b() %}B{% endmacro %}{{ _self.a(1) }}{% from _self import b as word %}{{ word() }}{{ word }}",
        "1BBword",
    ),
    (
        "{% macro if(a) %}I{{ a }}{% endmacro %}{% macro loop(a) %}L{{ a }}{% endmacro %}{{ _self.if(1) }}{{ _self.loop(2) }}",
        "I1L2",
    ),
    // `_context`.
    (
        "{{ _context['word'] }}{% set k = 'html' %}{{ _context[k] }}{{ _context.two }}{{ _context['no'] ?? 'n' }}{{ _context[missing] ?? 'm' }}{{ _context['x-y'] ?? 'u' }}{{ _context['ra' ~ 'nge'] ?? 'f' }}",
        "word&lt;b&gt;2nmuf",
    ),
    (
        "{% for name in ['word', 'nope'] %}{{ _context[name] is defined ? _context[name] : 'none' }}{% set tt = name %}{{ _context['t' ~ 't'] }}{% endfor %}{{ _context['t' ~ 't'] ?? '-' }}",
        "wordwordnonenope-",
    ),
    (
        "{% macro m(a) %}{{ _context['a'] }}{{ _context.word ?? '-' }}{% endmacro %}{{ _self.m(3) }}",
        "3-",
    ),
    // Of nested loops with an `else`, each keeps its own last item.
    (
        "{% for a in list if false %}{% else %}{% for a in [1, 2] if false %}{% else %}{{ a }}{% endfor %}{{ a }}{% endfor %}{% for a in list if false %}{% else %}{% for a in [] if false %}{% else %}{{ a }}{% endfor %}{% for a in [5] %}{{ a }}{% endfor %}{% endfor %}",
        "2cc5",
    ),
    // The names of macros ignore case, but only that of ASCII letters.
    (
        "{% macro nav(a) %}N{{ a }}{% endmacro %}{{ _self.Nav(1) }}{% import _self as m %}{{ m.NAV(2) }}{% from _self import Nav %}{{ Nav(3) }}{% from _self import nav as q %}{{ q(4) }}",
        "N1N2N3N4",
    ),
    // Only `_self` takes a macro which isn't there as nothing.
    (
        "{{ _self.nope is defined ? 1 : 0 }}{{ _self.Late is defined ? 1 : 0 }}{{ _self.nope is not defined ? 1 : 0 }}{{ _self.nope ?? 'q' }}{{ _self.late ?? 'q' }}{% macro late() %}M{% endmacro %}{{ _self.late|default('d') }}{{ _self.nope|default('d') }}{{ _self.nope()|default('e') }}",
        "011qMMde",
    ),
    (
        "{% if false %}{% import _self as h %}{{ h.nope() }}{% endif %}{% from _self import nope %}x{{ attribute(_self, 'nope') }}{{ attribute(_self, 'm') }}{% macro m() %}M{% endmacro %}",
        "xM",
    ),
    (
        "{% import _self as h %}{% macro m() %}{% from _self import n as x %}{% import _self as s %}{{ x() }}{{ s.n() }}{% endmacro %}{% macro n() %}n{% endmacro %}{{ h.m() }}{% block b %}{{ h.m() }}{% import _self as i %}{{ i.n() }}{% endblock %}{% for i in 1..2 %}{% import _self as j %}{{ j.n() }}{% endfor %}",
        "nnnnnnn",
    ),
    (
        "{% import _self as h %}{% macro m() %}M{% endmacro %}{{ h.m() }}{% set h = 'v' %}{{ h }}{% for i in 1..2 %}{{ _self.m() }}{% endfor %}",
        "MvMM",
    ),
    (
        "{{ _context.word is defined ? 2 }}{{ _context.nope is defined ? 3 }}{{ attribute(_context, 'word') }}{% set m2 = missing %}{{ _context['m' ~ 2] is defined ? 'd' }}",
        "2wordd",
    ),
    (
        "{% block b %}{% set q = 2 %}{{ _context['q' ~ ''] }}{{ _context['word'] }}{% endblock %}{% with {a: 1} %}{{ _context['a' ~ ''] }}{% endwith %}{{ _context['a' ~ ''] is defined ? 1 : 0 }}",
        "2word10",
    ),
    (
        "{% block b %}{{ a ?? '-' }}{% endblock %}{% for a in list if false %}{% else %}{{ block('b') }}{% for x in [] %}{% else %}{{ block('b') }}{% endfor %}{% endfor %}",
        "-cc",
    ),
    (
        "{% import _self as m %}{{ _context['q' ~ ''] is defined ? 1 : 0 }}{% for m in [3] %}{{ _context['m' ~ ''] }}{% endfor %}{% set m = 4 %}{{ _context['m' ~ ''] }}",
        "034",
    ),
    // A name that is an import's again once a loop, block or macro is over.
    (
        "{% import _self as nav %}{% macro menu(items) %}{% for nav in items %}<li>{{ nav }}</li>{% endfor %}{% endmacro %}{{ nav.menu(list) }}",
        "<li>a</li><li>b</li><li>c</li>",
    ),
    (
        "{% import _self as f %}{% macro m(x) %}M{{ x }}{% endmacro %}{% for f in list %}{{ f }}{% endfor %}{{ f.m(1) }}",
        "abcM1",
    ),
    (
        "{% import _self as f %}{% macro m(x) %}M{{ x }}{% endmacro %}{% for f, k in list %}{{ f }}{% else %}-{% endfor %}{{ f.m(1) }}",
        "012M1",
    ),
    (
        "{% import _self as f %}{% macro m(x) %}M{{ x }}{% endmacro %}{% for f in [] %}{{ f }}{% else %}{{ f.m(2) }}{% endfor %}{{ f.m(1) }}",
        "M2M1",
    ),
    (
        "{% import _self as f %}{% macro m(x) %}M{{ x }}{% endmacro %}{% for f in list if false %}{{ f }}{% else %}{{ f }}{% endfor %}{{ f.m(1) }}",
        "cM1",
    ),
    (
        "{% import _self as f %}{% macro m(x) %}M{{ x }}{% endmacro %}{% for f in list %}{% set f = 3 %}{{ f }}{% endfor %}{{ f.m(1) }}",
        "333M1",
    ),
    (
        "{% import _self as f %}{% macro m(x) %}M{{ x }}{% endmacro %}{% for f in list %}{% for f in 1..2 %}{{ f }}{% endfor %}{{ f }}{% endfor %}{{ f.m(1) }}",
        "12a12b12cM1",
    ),
    (
        "{% import _self as f %}{% macro m(x) %}M{{ x }}{% endmacro %}{% block b %}{% set f = 4 %}{{ f }}{% endblock %}{{ f.m(1) }}",
        "4M1",
    ),
    (
        "{% import _self as f %}{% macro m(x) %}M{{ x }}{% endmacro %}{% macro q(f) %}{% set f = f ~ 1 %}{{ f }}{% endmacro %}{{ f.q(1) }}{{ f.m(1) }}",
        "11M1",
    ),
    (
        "{% import _self as f %}{% macro m(x) %}M{{ x }}{% endmacro %}{% macro q() %}{% import _self as f %}{{ f.m(3) }}{% for f in 1..2 %}{{ f }}{% endfor %}{{ f.m(4) }}{% endmacro %}{{ f.q() }}{{ f.m(1) }}",
        "M312M4M1",
    ),
    (
        "{% import _self as f %}{% macro m(x) %}M{{ x }}{% endmacro %}{% with {a: 1} %}{% set f = 5 %}{{ f }}{% endwith %}{{ f.m(1) }}",
        "5M1",
    ),
    (
        "{% import _self as f %}{% macro m(x) %}M{{ x }}{% endmacro %}{% with {f: 1} %}{{ f }}{% endwith %}{{ f.m(1) }}",
        "1M1",
    ),
    (
        "{% import _self as f %}{% macro m(x) %}M{{ x }}{% endmacro %}{% filter upper %}{% set f = 'x' %}{{ f }}{% endfilter %}{{ f.m(1) }}",
        "XM1",
    ),
    (
        "{% import _self as f %}{% macro m(x) %}M{{ x }}{% endmacro %}{% for i in 1..2 %}{% for f in list %}{{ f }}{% endfor %}{{ f.m(i) }}{% endfor %}",
        "abcM1abcM2",
    ),
    (
        "{% import _self as f %}{% macro m(x) %}M{{ x }}{% endmacro %}{% for i in 1..2 %}{% set f = i %}{% endfor %}{{ f }}",
        "2",
    ),
    (
        "{% import _self as f %}{% macro m(x) %}M{{ x }}{% endmacro %}{% if f2 %}{% set f = 1 %}{% endif %}{{ f.m(1) }}",
        "M1",
    ),
    (
        "{% import _self as f %}{% macro m(x) %}M{{ x }}{% endmacro %}{% for i in [] %}{% set f = 1 %}{% endfor %}{{ f.m(1) }}",
        "M1",
    ),
    (
        "{% import _self as f %}{% macro m(x) %}M{{ x }}{% endmacro %}{% set z %}{% set f = 2 %}{% endset %}{{ f }}",
        "2",
    ),
    // Kinds of escaping. `odd` has all of ASCII and more.
    (
        "{{ odd|e }}",
        "\u{0}\u{1}\u{2}\u{3}\u{4}\u{5}\u{6}\u{7}\u{8}\t\n\u{b}\u{c}\r\u{e}\u{f}\u{10}\u{11}\u{12}\u{13}\u{14}\u{15}\u{16}\u{17}\u{18}\u{19}\u{1a}\u{1b}\u{1c}\u{1d}\u{1e}\u{1f} !&quot;#$%&amp;&#039;()*+,-./0123456789:;&lt;=&gt;?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~\u{7f}\u{80}\u{9f}\u{a0}éÿĀ€\u{2028}\u{feff}\u{ffff}😀",
    ),
    (
        "{{ odd|e('html_attr') }}",
        "&#xFFFD;&#xFFFD;&#xFFFD;&#xFFFD;&#xFFFD;&#xFFFD;&#xFFFD;&#xFFFD;&#xFFFD;&#x09;&#x0A;&#xFFFD;&#xFFFD;&#x0D;&#xFFFD;&#xFFFD;&#xFFFD;&#xFFFD;&#xFFFD;&#xFFFD;&#xFFFD;&#xFFFD;&#xFFFD;&#xFFFD;&#xFFFD;&#xFFFD;&#xFFFD;&#xFFFD;&#xFFFD;&#xFFFD;&#xFFFD;&#xFFFD;&#x20;&#x21;&quot;&#x23;&#x24;&#x25;&amp;&#x27;&#x28;&#x29;&#x2A;&#x2B;,-.&#x2F;0123456789&#x3A;&#x3B;&lt;&#x3D;&gt;&#x3F;&#x40;ABCDEFGHIJKLMNOPQRSTUVWXYZ&#x5B;&#x5C;&#x5D;&#x5E;_&#x60;abcdefghijklmnopqrstuvwxyz&#x7B;&#x7C;&#x7D;&#x7E;&#xFFFD;&#x0080;&#x009F;&#x00A0;&#x00E9;&#x00FF;&#x0100;&#x20AC;&#x2028;&#xFEFF;&#xFFFF;&#x1F600;",
    ),
    (
        "{{ odd|e('js') }}",
        "\\u0000\\u0001\\u0002\\u0003\\u0004\\u0005\\u0006\\u0007\\b\\t\\n\\u000B\\f\\r\\u000E\\u000F\\u0010\\u0011\\u0012\\u0013\\u0014\\u0015\\u0016\\u0017\\u0018\\u0019\\u001A\\u001B\\u001C\\u001D\\u001E\\u001F\\u0020\\u0021\\u0022\\u0023\\u0024\\u0025\\u0026\\u0027\\u0028\\u0029\\u002A\\u002B,\\u002D.\\/0123456789\\u003A\\u003B\\u003C\\u003D\\u003E\\u003F\\u0040ABCDEFGHIJKLMNOPQRSTUVWXYZ\\u005B\\\\\\u005D\\u005E_\\u0060abcdefghijklmnopqrstuvwxyz\\u007B\\u007C\\u007D\\u007E\\u007F\\u0080\\u009F\\u00A0\\u00E9\\u00FF\\u0100\\u20AC\\u2028\\uFEFF\\uFFFF\\uD83D\\uDE00",
    ),
    (
        "{{ odd|e('css') }}",
        "\\0 \\1 \\2 \\3 \\4 \\5 \\6 \\7 \\8 \\9 \\A \\B \\C \\D \\E \\F \\10 \\11 \\12 \\13 \\14 \\15 \\16 \\17 \\18 \\19 \\1A \\1B \\1C \\1D \\1E \\1F \\20 \\21 \\22 \\23 \\24 \\25 \\26 \\27 \\28 \\29 \\2A \\2B \\2C \\2D \\2E \\2F 0123456789\\3A \\3B \\3C \\3D \\3E \\3F \\40 ABCDEFGHIJKLMNOPQRSTUVWXYZ\\5B \\5C \\5D \\5E \\5F \\60 abcdefghijklmnopqrstuvwxyz\\7B \\7C \\7D \\7E \\7F \\80 \\9F \\A0 \\E9 \\FF \\100 \\20AC \\2028 \\FEFF \\FFFF \\1F600 ",
    ),
    (
        "{{ odd|e('url') }}",
        "%00%01%02%03%04%05%06%07%08%09%0A%0B%0C%0D%0E%0F%10%11%12%13%14%15%16%17%18%19%1A%1B%1C%1D%1E%1F%20%21%22%23%24%25%26%27%28%29%2A%2B%2C-.%2F0123456789%3A%3B%3C%3D%3E%3F%40ABCDEFGHIJKLMNOPQRSTUVWXYZ%5B%5C%5D%5E_%60abcdefghijklmnopqrstuvwxyz%7B%7C%7D~%7F%C2%80%C2%9F%C2%A0%C3%A9%C3%BF%C4%80%E2%82%AC%E2%80%A8%EF%BB%BF%EF%BF%BF%F0%9F%98%80",
    ),
    (
        "{% for how in ['html', 'html_attr', 'js', 'css', 'url'] %}{{ '<é b=\"1\">'|escape(how) }} {% endfor %}{% set how = 'js' %}{{ '<'|e(how)|raw }}{{ '<'|e(strategy='html_attr') }}",
        "&amp;lt;é b=&amp;quot;1&amp;quot;&amp;gt; &amp;lt;&amp;#x00E9;&amp;#x20;b&amp;#x3D;&amp;quot;1&amp;quot;&amp;gt; \\u003C\\u00E9\\u0020b\\u003D\\u00221\\u0022\\u003E \\3C \\E9 \\20 b\\3D \\22 1\\22 \\3E  %3C%C3%A9%20b%3D%221%22%3E \\u003C&lt;",
    ),
    (
        "{{ html|e('js')|e('html_attr') }} {{ html|e('html_attr')|upper }} {{ html|e('js')|nl2br }} {{ (html|e('html_attr')) ~ html }} {{ t ? html|e('html_attr') : html }}",
        "&#x5C;u003Cb&#x5C;u003E &amp;LT;B&amp;GT; \\u003Cb\\u003E &amp;lt;b&amp;gt;&lt;b&gt; &lt;b&gt;",
    ),
    (
        "{% set s %}<i>{% endset %}{{ s|e('html_attr') }}{{ 5|e('js') }}{{ nothing|e('css') }}{{ t|e('url') }}{{ 1.5|e('js') }}{{ ''|e('js') }}",
        "&lt;i&gt;511.5",
    ),
    // Dates as values.
    (
        "{{ date('2020-01-02')|date('Y-m-d H:i e') }} {{ date(86400)|date('Y-m-d') }} {{ date('-1')|date('H:i:s e') }} {{ date('2020-07-01 12:00', 'Europe/London')|date('H:i') }}",
        "2020-01-02 00:00 UTC 1970-01-02 23:59:59 UTC 12:00",
    ),
    (
        "{{ date('2020-07-01 12:00', 'Europe/London')|date('H:i T', false) }} {{ date(date('2020-07-01 12:00+02:00', false), 'Asia/Tokyo')|date('H:i', false) }} {{ date(timezone='EST', date=0)|date('H:i T', false) }}",
        "13:00 BST 19:00 19:00 EST",
    ),
    (
        "{{ date('2020-01-02') < date('2020-01-03') ? 1 }}{{ date('2020-01-02') == date('2020-01-02') ? 2 }}{{ date('2020-01-02') > date() ? 3 }}{{ date() <= date('now') ? 4 }}{{ date('2020-01-02') == date('2020-01-02 01:00+01:00') ? 5 }}",
        "1245",
    ),
    (
        "{{ date() ? 1 }}{{ date(nothing) > date(0) ? 2 }}{{ date('') > date(0) ? 3 }}{{ max(date(5), date(7), date(6))|date('s') }}{{ date() is empty ? 4 }}{{ date() is iterable ? 5 }}",
        "12307",
    ),
    (
        "{{ date(5).timestamp }} {{ date('2020-07-01', 'Asia/Tokyo').offset }} {{ date('now')|date('Y') == 'now'|date('Y') ? 1 }}{{ 0|date('Z', 'Asia/Tokyo') }}",
        "5 32400 132400",
    ),
    // What a date has are methods, which brackets don't find.
    (
        "{{ date(5).nope }}|{{ date(5).nope|default('d') }}|{{ date(5).nope is defined ? 1 : 0 }}|{{ date(5).nope ?? 'q' }}|{{ date(5).nope ? 1 : 0 }}|{{ date(5).year.month }}",
        "|d|0|q|0|",
    ),
    (
        "{% set d = date(5) %}{{ d.timestamp is defined ? 1 : 0 }}{{ d.timestamp ?? 'q' }}{{ d.TimeStamp|default('d') }}{{ d.getOffset is defined ? 1 : 0 }}",
        "1551",
    ),
    (
        "{% set d = date(5) %}{{ d['timestamp'] }}|{{ d['timestamp'] is defined ? 1 : 0 }}{{ d['timestamp'] ?? 'q' }}{{ d['offset']|default('d') }}{{ d['nope'] }}{{ d['nope'] ?? 'n' }}{{ d['timezone'] ?? 'z' }}",
        "|0qdnz",
    ),
    (
        "{% set d = date(5) %}{% set k = 'timestamp' %}{{ d[k] }}|{{ d[k] ?? 'q' }}{{ attribute(d, k) }}{{ attribute(d, 'timestamp') }}{{ attribute(d, 'nope') ?? 'n' }}{{ attribute(d, 'no' ~ 'pe') is defined ? 1 : 0 }}{{ attribute(d, k) is defined ? 1 : 0 }}",
        "|q55n01",
    ),
    (
        "{% set d = date(5) %}{{ d['date'] is defined ? 1 : 0 }}{{ d['timezone_type'] ?? 'q' }}{{ d.Date is defined ? 1 : 0 }}{{ d.getDate ?? 'g' }}{{ d.Timezone_type ?? 't' }}",
        "0q0gt",
    ),
    (
        "{% set d = date(5) %}{{ d.0 }}|{{ d[0] }}|{{ d.0 ?? 'q' }}|{{ d[0] ?? 'q' }}|{{ d[''] ?? 'e' }}|{{ d[null] ?? 'n' }}|{{ d[true] ?? 't' }}",
        "||q|q|e|n|t",
    ),
    (
        "{% set p = pages.index %}{{ p['time'] ?? 'x' }}{{ {timestamp: 3}['timestamp'] }}{{ {timestamp: 3}.timestamp }}{{ [1]['timestamp'] ?? 'u' }}{{ missing['offset'] ?? 'm' }}{{ {a: {offset: 4}}['a']['offset'] }}{{ {timestamp: 3}['timestamp'] is defined ? 1 : 0 }}{{ {}['format']|default('f') }}{{ 'abc'['date'] ?? 's' }}",
        "33um41fs",
    ),
    // Only what is the same each time.
    (
        "{{ random(['a']) }}{{ random({k: 'v'}) }}{{ random('é') }}[{{ random('') }}{{ random(false) }}]{{ random(true) }}{{ random(0) }}{{ random(7, 7) }}{{ random(max=0) }}{{ random(5, 2) }}",
        "avé[]1070",
    ),
    (
        "{% set s %}ab{% endset %}{{ random(s) }}{{ random(0.9) }}{{ random(-0.5) }}{{ random(3, '3x') }}{{ random(missing, 0) }}",
        "ab0030",
    ),
    (
        "{{ date(5).getTimestamp }} {{ date('2020-07-01', 'Asia/Tokyo').getOffset }} {{ date(5).TimeStamp }} {{ attribute(date(5), 'GetTimestamp') }}",
        "5 32400 5 5",
    ),
    (
        "{% for y in [-62169984000, -62167219200, -65286000000, -60589198555, -59011361755] %}{{ y|date('Y-m-d|y|o|c') }} {{ y == -60589198555 ? y|date('r') }}\n{% endfor %}",
        "-0001-11-30|-1|-1|-001-11-30T00:00:00+00:00 \n0000-01-01|00|-1|0000-01-01T00:00:00+00:00 \n-0099-03-04|-99|-99|-099-03-04T00:00:00+00:00 \n0050-01-02|50|49|0050-01-02T03:04:05+00:00 Sun, 02 Jan 0050 03:04:05 +0000\n0100-01-02|00|99|0100-01-02T03:04:05+00:00 \n",
    ),
    // Twig doesn't cut before a line end that is the last letter.
    (
        "{% for i in 1..50 %}{{ random(\"a\\n\")|length }}{{ random(\"\\n\\n\")|length }}{{ random(\"éb\\n\") in ['é', \"b\\n\"] ? '' : 'x' }}{% endfor %}",
        "2222222222222222222222222222222222222222222222222222222222222222222222222222222222222222222222222222",
    ),
    (
        "{% for i in 1..50 %}{{ random() in 0..3 or random() >= 0 ? '' : 'x' }}{{ random(3) in 0..3 ? '' : 'x' }}{{ random(-3) in -3..0 ? '' : 'x' }}{{ random(4, 6) in 4..6 ? '' : 'x' }}{{ random(list) in list ? '' : 'x' }}{{ random('aé') in ['a', 'é'] ? '' : 'x' }}{{ random(list)|length }}{% endfor %}",
        "11111111111111111111111111111111111111111111111111",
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
    // A child's macros and imports stay its own.
    (
        &[
            (
                "a",
                "{% extends 'b' %}{% macro m() %}C{% endmacro %}{% block x %}{{ _self.m() }}{% endblock %}",
            ),
            (
                "b",
                "{% macro m() %}P{% endmacro %}{{ _self.m() }}{% block x %}{% endblock %}{{ _self.m() }}",
            ),
        ],
        "PCP",
    ),
    (
        &[
            (
                "a",
                "{% extends 'b' %}{% block x %}[{{ _self.m() }}]{% endblock %}",
            ),
            (
                "b",
                "{% macro m() %}P{% endmacro %}{% block x %}{% endblock %}",
            ),
        ],
        "[]",
    ),
    (
        &[
            (
                "a",
                "{% extends 'b' %}{% import 'f' as f %}{% from 'f' import m %}{% block x %}{{ f.m() }}{{ m() }}{% endblock %}",
            ),
            (
                "b",
                "{% import 'g' as f %}{% from 'g' import m %}{{ f.m() }}{% block x %}{% endblock %}{{ f.m() }}{{ m() }}",
            ),
            ("f", "{% macro m() %}F{% endmacro %}"),
            ("g", "{% macro m() %}G{% endmacro %}"),
        ],
        "GGFGG",
    ),
    (
        &[
            (
                "a",
                "{% extends 'b' %}{% import _self as f %}{% from _self import m %}{% macro m() %}C{% endmacro %}{% block x %}{{ f.m() }}{{ m() }}{% endblock %}",
            ),
            (
                "b",
                "{% from _self import m %}{% macro m() %}P{% endmacro %}{{ m() }}{% block x %}{% endblock %}",
            ),
        ],
        "PCC",
    ),
    (
        &[
            (
                "a",
                "{% extends 'b' %}{% import _self as f %}{% macro m() %}C{% endmacro %}{% block x %}{{ f.m() }}{% endblock %}",
            ),
            ("b", "{% import 'g' as f %}{% block x %}{% endblock %}"),
            ("g", "{% macro m() %}G{% endmacro %}"),
        ],
        "G",
    ),
    (
        &[
            (
                "a",
                "{% extends 'b' %}{% set r = _self.m() %}{% macro m() %}M{% endmacro %}",
            ),
            ("b", "[{{ r }}]"),
        ],
        "[M]",
    ),
    // The names of macros in other files, also with a variable of that name.
    (
        &[
            (
                "a",
                "{% import 'f' as f %}{{ f._m() }}{{ f.pages(1) }}{{ f.range(2) }}{% from 'f' import _m, pages as p %}{{ _m() }}{{ p(1) }}",
            ),
            (
                "f",
                "{% macro _m() %}U{% endmacro %}{% macro pages(a) %}P{{ a }}{% endmacro %}{% macro range(a) %}R{{ a }}{% endmacro %}",
            ),
        ],
        "UP1R2UP1",
    ),
    (
        &[
            (
                "a",
                "{% macro m() %}own{% endmacro %}{% from 'f' import m %}{{ m() }}{{ _self.m() }}",
            ),
            ("f", "{% macro m() %}F{% endmacro %}"),
        ],
        "Fown",
    ),
    (
        &[
            (
                "a",
                "{% macro nav() %}N{% endmacro %}{% include 'b' %}{{ _self.nav() }}",
            ),
            ("b", "{{ nav ?? 'none' }}{% if nav %}bad{% endif %}"),
        ],
        "noneN",
    ),
    (
        &[
            (
                "a",
                "{% from 'f' import nav %}{% import 'f' as f %}{% set nav = 'V' %}{{ nav }}{{ nav() }}{{ f.nav() }}",
            ),
            (
                "f",
                "{{ _self.nav() }}{% macro nav() %}N{{ _self.x() }}{% endmacro %}{% macro x() %}x{% endmacro %}",
            ),
        ],
        "VNxNx",
    ),
    // `_context` in another file.
    (
        &[
            (
                "a",
                "{% for a in list if false %}{% else %}{% include 'b' %}{% endfor %}{% include 'b' %}",
            ),
            ("b", "{{ a ?? '-' }}"),
        ],
        "c-",
    ),
    (
        &[
            (
                "a",
                "{% extends 'b' %}{% import 'f' as f %}{% from 'f' import m %}{% set z = f.m() %}{% block x %}{{ f.m() }}{{ m() }}{% include 'f' %}{{ _self.o() }}{% endblock %}{% macro o() %}O{% endmacro %}",
            ),
            (
                "b",
                "{% include 'f' %}{{ z }}{% block x %}{% endblock %}{% block y %}{{ _self.o() }}{% endblock %}{% macro o() %}P{% endmacro %}",
            ),
            (
                "f",
                "{% block x %}[{{ _self.m() }}]{% endblock %}{% macro m() %}m{{ _self.n() }}{% endmacro %}{% macro n() %}n{% endmacro %}",
            ),
        ],
        "[mn]mnmnmn[mn]OP",
    ),
    // An `import` is a variable, so the parent's can replace the child's.
    (
        &[
            (
                "a",
                "{% extends 'b' %}{% import _self as h %}{% macro m() %}C{% endmacro %}{% block x %}{{ h.m() }}{% endblock %}",
            ),
            (
                "b",
                "{% macro m() %}P{% endmacro %}{% import _self as h %}{% block x %}{% endblock %}{{ h.m() }}",
            ),
        ],
        "PP",
    ),
    (
        &[
            (
                "a",
                "{% extends 'b' %}{% import _self as h %}{% macro m() %}C{% endmacro %}{% block x %}{% import _self as h %}{{ h.m() }}{% endblock %}",
            ),
            (
                "b",
                "{% import _self as h %}{% macro m() %}P{% endmacro %}{% block x %}{% endblock %}{{ h.m() }}",
            ),
        ],
        "CP",
    ),
    (
        &[
            (
                "a",
                "{% import 'f' as f %}{% import _self as h %}{% include 'b' %}{% for f in 1..2 %}{% include 'b' %}{% endfor %}",
            ),
            (
                "b",
                "{{ f ? 1 : 0 }}{{ h is defined ? 1 : 0 }}{% if g %}bad{% endif %}",
            ),
            ("f", "x"),
        ],
        "111111",
    ),
    (
        &[
            (
                "a",
                "{% import 'f' as f %}{{ f.Nav(1) }}{% from 'f' import NAV as n, nope %}{{ n(2) }}",
            ),
            ("f", "{% macro nav(a) %}N{{ a }}{% endmacro %}"),
        ],
        "N1N2",
    ),
    (
        &[
            (
                "a",
                "{% from 'f' import m %}{% for i in 1..2 %}{{ m() }}{% endfor %}{% set m = 'v' %}{{ m }}{{ m() }}{% from 'g' import m %}{{ m() }}",
            ),
            ("f", "{% macro m() %}F{% endmacro %}"),
            ("g", "{% macro m() %}G{% endmacro %}"),
        ],
        "FFvFG",
    ),
    (
        &[
            (
                "a",
                "{% include 'b' %}{% set zz = 1 %}{% for i in 1..2 %}{% include 'c' with {yy: 2} %}{% endfor %}",
            ),
            (
                "b",
                "{% set q = 1 %}{{ _context['q'] }}{{ _context['q' ~ ''] }}",
            ),
            (
                "c",
                "{{ _context['y' ~ 'y'] }}{{ _context['z' ~ 'z'] }}{{ _context['i' ~ ''] }}",
            ),
        ],
        "11211212",
    ),
    // A child's block can read what the parent's didn't.
    (
        &[
            (
                "a",
                "{% extends 'b' %}{% block x %}{{ c ?? '-' }}{% endblock %}",
            ),
            (
                "b",
                "{% for c in 1..3 if false %}{% else %}{% block x %}{% endblock %}{% endfor %}{{ c ?? '-' }}",
            ),
        ],
        "3-",
    ),
    // An import with the name of another one, or of a variable.
    (
        &[
            (
                "a",
                "{% import _self as f %}{% macro m(x) %}M{{ x }}{% endmacro %}{% for i in 1..2 %}{% import 'g' as f %}{{ f.m(i) }}{% endfor %}{{ f.m(1) }}",
            ),
            ("g", "{% macro m(x) %}G{{ x }}{% endmacro %}"),
        ],
        "G1G2G1",
    ),
    (
        &[
            (
                "a",
                "{% import _self as f %}{% macro m(x) %}M{{ x }}{% endmacro %}{% with {} %}{% import 'g' as f %}{{ f.m(2) }}{% endwith %}{{ f.m(1) }}",
            ),
            ("g", "{% macro m(x) %}G{{ x }}{% endmacro %}"),
        ],
        "G2M1",
    ),
    (
        &[
            (
                "a",
                "{% import _self as f %}{% macro m(x) %}M{{ x }}{% endmacro %}{% block b %}{% import 'g' as f %}{{ f.m(2) }}{% endblock %}{{ f.m(1) }}",
            ),
            ("g", "{% macro m(x) %}G{{ x }}{% endmacro %}"),
        ],
        "G2M1",
    ),
    (
        &[
            (
                "a",
                "{% import _self as f %}{% macro m(x) %}M{{ x }}{% endmacro %}{% filter upper %}{% import 'g' as f %}{{ f.m(2) }}{% endfilter %}{{ f.m(1) }}",
            ),
            ("g", "{% macro m(x) %}G{{ x }}{% endmacro %}"),
        ],
        "G2M1",
    ),
    (
        &[
            (
                "a",
                "{% import _self as f %}{% macro m(x) %}M{{ x }}{% endmacro %}{% if t %}{% import 'g' as f %}{{ f.m(2) }}{% endif %}{{ f.m(1) }}",
            ),
            ("g", "{% macro m(x) %}G{{ x }}{% endmacro %}"),
        ],
        "G2G1",
    ),
    (
        &[
            (
                "a",
                "{% import 'g' as f %}{% for i in 1..2 %}{{ f.m(i) }}{% import _self as f %}{% endfor %}{{ f.m(1) }}{% macro m(x) %}M{{ x }}{% endmacro %}",
            ),
            ("g", "{% macro m(x) %}G{{ x }}{% endmacro %}"),
        ],
        "G1M2M1",
    ),
    (
        &[
            (
                "a",
                "{% extends 'b' %}{% import _self as f %}{% macro m(x) %}M{{ x }}{% endmacro %}{% block x %}{% for f in 1..2 %}{{ f }}{% endfor %}{{ f.m(1) }}{% endblock %}{% block y %}{{ f.m(2) }}{% endblock %}",
            ),
            (
                "b",
                "{% block x %}{% endblock %}{% block y %}{% endblock %}",
            ),
        ],
        "12M1M2",
    ),
    // An import in a loop is still there in the next round, but not after it.
    (
        &[
            (
                "a",
                "{% for i in 1..2 %}{{ m is defined ? 1 : 0 }}{% include 'b' %}{% import _self as m %}{% endfor %}{% include 'b' %}",
            ),
            ("b", "{{ m ? 'y' : 'n' }}"),
        ],
        "0n1yn",
    ),
    // A loop has one of the same name as its variable, and a loop in it another.
    (
        &[
            (
                "a",
                "{% import 'g' as f %}{% for f in [1] %}{% for i in 1..2 %}{% import 'h' as f %}{% endfor %}{% endfor %}{{ f.m(1) }}",
            ),
            ("g", "{% macro m(x) %}G{{ x }}{% endmacro %}"),
            ("h", "{% macro m(x) %}H{{ x }}{% endmacro %}"),
        ],
        "G1",
    ),
    (
        &[
            (
                "a",
                "{% import 'g' as f %}{% for f, v in [1] %}{% for i in 1..2 %}{% import 'h' as f %}{% endfor %}{% endfor %}{{ f.m(1) }}",
            ),
            ("g", "{% macro m(x) %}G{{ x }}{% endmacro %}"),
            ("h", "{% macro m(x) %}H{{ x }}{% endmacro %}"),
        ],
        "G1",
    ),
    (
        &[
            (
                "a",
                "{% import 'g' as f %}{% for v, f in [1] %}{% for i in 1..2 %}{% if t %}{% import 'h' as f %}{% endif %}{% endfor %}{% endfor %}{{ f.m(1) }}",
            ),
            ("g", "{% macro m(x) %}G{{ x }}{% endmacro %}"),
            ("h", "{% macro m(x) %}H{{ x }}{% endmacro %}"),
        ],
        "G1",
    ),
    (
        &[
            (
                "a",
                "{% import 'g' as f %}{% for f in [1] %}{% for i in 1..2 %}{% set f = i %}{% endfor %}{{ f }}{% endfor %}{{ f.m(1) }}",
            ),
            ("g", "{% macro m(x) %}G{{ x }}{% endmacro %}"),
            ("h", "{% macro m(x) %}H{{ x }}{% endmacro %}"),
        ],
        "2G1",
    ),
    (
        &[
            (
                "a",
                "{% import 'g' as f %}{% for j in [1] %}{% for f in 1..2 %}{% for i in 1..2 %}{% import 'h' as f %}{% endfor %}{% endfor %}{{ f.m(j) }}{% endfor %}",
            ),
            ("g", "{% macro m(x) %}G{{ x }}{% endmacro %}"),
            ("h", "{% macro m(x) %}H{{ x }}{% endmacro %}"),
        ],
        "G1",
    ),
    (
        &[
            (
                "a",
                "{% import 'g' as f %}{% for j in [1] %}{% for i in 1..2 %}{% import 'h' as f %}{% endfor %}{% endfor %}{{ f.m(1) }}",
            ),
            ("g", "{% macro m(x) %}G{{ x }}{% endmacro %}"),
            ("h", "{% macro m(x) %}H{{ x }}{% endmacro %}"),
        ],
        "H1",
    ),
];
