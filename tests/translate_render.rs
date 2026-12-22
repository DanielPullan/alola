//! Renders translated templates in the real environment. The wanted output is
//! what Twig 1.44 gives, worked out from its source.

mod support;

use alola::site::PageRequest;
use alola::theme::ThemeEnv;
use alola::theme::translate::translate;
use support::twig_cases::{FILES, PRINTS, UNESCAPED};
use support::{render_at, small_site};

fn render(files: &[(&str, &str)], escapes: bool) -> String {
    render_at(small_site(), "/", files, escapes)
}

#[test]
fn prints() {
    let mut wrong = Vec::new();
    for (source, wanted) in PRINTS {
        let out = render(&[("a.twig", source)], true);
        if out != *wanted {
            let jinja = translate(source, "");
            wrong.push(format!(
                "{source}\n  as   {jinja:?}\n  want {wanted:?}\n  got  {out:?}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// PHP would take captured text as 1, or stop. Here it always stops.
#[test]
fn captured_text_is_not_a_number() {
    for code in [
        "a > 3",
        "3 == a",
        "a + 1",
        "-a",
        "a is odd",
        "a is even",
        "a is divisible by(5)",
        "a|join(',')",
    ] {
        let source = format!("{{% set a %}}5{{% endset %}}{{{{ {code} }}}}");
        let out = render(&[("a.twig", &source)], true);
        assert!(out.contains("write `(a ~ '')`"), "{source} gave {out}");
    }
}

#[test]
fn prints_without_escaping() {
    for (source, wanted) in UNESCAPED {
        assert_eq!(render(&[("a.twig", source)], false), *wanted, "{source}");
    }
}

#[test]
fn several_files() {
    let mut wrong = Vec::new();
    for (files, wanted) in FILES {
        let out = render(files, true);
        if out != *wanted {
            wrong.push(format!("{files:?}\n  want {wanted:?}\n  got  {out:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A small random number generator, so that a failure can be repeated.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % sides
    }

    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.roll(from.len())]
    }
}

const TOKENS: &[&str] = &[
    "{{",
    "}}",
    "{%",
    "%}",
    "{#",
    "#}",
    "-",
    "~",
    "+",
    "{{-",
    "-}}",
    "{%-",
    "-%}",
    "{%~",
    "~%}",
    " ",
    "\n",
    "\r\n",
    "\t",
    "(",
    ")",
    "[",
    "]",
    "{",
    "}",
    ",",
    ":",
    "?",
    "|",
    ".",
    "..",
    "=",
    "==",
    "=>",
    "??",
    "?:",
    "**",
    "//",
    "*",
    "/",
    "%",
    "<",
    ">=",
    "!",
    "$",
    "\\",
    "'",
    "\"",
    "#{",
    "0",
    "1",
    "-1",
    "1.5",
    "99999999999999999999",
    "1e9",
    "a",
    "b",
    "é",
    "🐍",
    "\0",
    "\u{feff}",
    "loop",
    "loop.index",
    "_self",
    "_context",
    "true",
    "NULL",
    "none",
    "True",
    "not",
    "and",
    "or",
    "in",
    "is",
    "is not",
    "not in",
    "matches",
    "starts with",
    "ends with",
    "b-and",
    "defined",
    "same as",
    "divisible by",
    "empty",
    "if",
    "else",
    "elseif",
    "endif",
    "for",
    "endfor",
    "set",
    "endset",
    "block",
    "endblock",
    "extends",
    "include",
    "ignore missing",
    "with",
    "endwith",
    "only",
    "macro",
    "endmacro",
    "import",
    "from",
    "as",
    "raw",
    "endraw",
    "verbatim",
    "endverbatim",
    "filter",
    "endfilter",
    "apply",
    "endapply",
    "spaceless",
    "endspaceless",
    "autoescape",
    "endautoescape",
    "do",
    "flush",
    "pages",
    "pages()",
    "parent()",
    "block('a')",
    "|raw",
    "|e",
    "|upper",
    "|join(',')",
    "range(1, 2)",
    "attribute(a, b)",
    "embed",
    "'x'",
    "|filter(v => v)",
    "|reduce((c, v) => c ~ v)",
    "_context[a]",
    "_context|keys",
    "_self.m(1)",
];

fn expression(dice: &mut Dice, depth: usize) -> String {
    if depth == 0 {
        let simple = [
            "a",
            "b",
            "word",
            "html",
            "nothing",
            "list",
            "map",
            "1",
            "0",
            "2.5",
            "'s'",
            "\"<\"",
            "'0'",
            "true",
            "null",
            "loop.index",
            "loop.last",
            "pages",
            "{'k': 1}",
            "[]",
            "-1",
            "_self.m(1)",
            "f.n()",
            "imported()",
            "block('x')",
            "parent()",
            "o",
            "v",
            "_context['z']",
            "_context[o]",
        ];
        return dice.pick(&simple).into();
    }
    let mut part = || expression(dice, depth - 1);
    let (a, b, c) = (part(), part(), part());
    match dice.roll(18) {
        16 => format!("({a})|filter((v, k) => {b})"),
        17 => format!("({a})|reduce((o, v) => {b}, {c})"),
        0..=3 => {
            let op = dice.pick(&[
                "+",
                "-",
                "*",
                "/",
                "//",
                "%",
                "**",
                "~",
                "and",
                "or",
                "==",
                "!=",
                "<",
                ">=",
                "in",
                "not in",
                "starts with",
                "ends with",
                "..",
                "b-and",
                "??",
                "?:",
            ]);
            format!("{a} {op} {b}")
        }
        4 => format!("({a})"),
        5 => format!("{a} ? {b} : {c}"),
        6 => format!("({a} ? {b})"),
        7 => format!("not {a}"),
        8 => format!("-{a}"),
        9 => {
            let test = dice.pick(&["defined", "empty", "null", "odd", "same as(1)", "iterable"]);
            format!("{a} is {test}")
        }
        10 | 11 => {
            let filter = dice.pick(&[
                "raw",
                "upper",
                "e",
                "nl2br",
                "join(', ')",
                "length",
                "default('d')",
                "markdown",
                "striptags",
                "url",
            ]);
            format!("({a})|{filter}")
        }
        12 => format!("a.b[{a}]"),
        13 => format!("[{a}, {b}]"),
        14 => format!("{{x: {a}, ({b}): {c}}}"),
        _ => format!("\"t#{{{a}}}\""),
    }
}

/// What the condition of a loop reads: a number, or what the loop sets.
fn dice_test(name: &str) -> &str {
    match name {
        "a" | "z" => name,
        _ => "2",
    }
}

fn body(dice: &mut Dice, depth: usize, blocks: &mut usize) -> String {
    let mut out = String::new();
    for _ in 0..1 + dice.roll(3) {
        out += dice.pick(&["", " ", "\n", "\n\n", "text", "{ ", "<p>", "#", "}\n"]);
        let e = expression(dice, dice.0 as usize % 3);
        let kind = if depth == 0 {
            dice.roll(5)
        } else {
            dice.roll(18)
        };
        let name = dice.pick(&["a", "b", "o", "word", "z"]);
        let mut inside = || body(dice, depth.saturating_sub(1), blocks);
        let piece = match kind {
            0..=2 => format!("{{{{ {e} }}}}"),
            3 => format!("{{% set {name} = {e} %}}"),
            4 => "{# c #}".into(),
            5 => format!(
                "{{% if {e} %}}{}{{% else %}}{}{{% endif %}}",
                inside(),
                inside()
            ),
            6 | 7 => format!("{{% for {name} in {e} %}}{}{{% endfor %}}", inside()),
            8 => format!(
                "{{% for {name} in {e} %}}{}{{% else %}}{}{{% set {name} = {e} %}}{{% endfor %}}",
                inside(),
                inside()
            ),
            9 => format!(
                "{{% for k, v in {e} %}}{}{{% else %}}{{% set v = {e} %}}{}{{% endfor %}}",
                inside(),
                inside()
            ),
            10 => {
                let test = dice_test(name);
                let (inside, other) = (inside(), inside());
                format!(
                    "{{% for v in 1..3 if v != {test} %}}{inside}{{% set {name} = {e} %}}\
                     {{% else %}}{other}{{% endfor %}}"
                )
            }
            11 => format!("{{% set {name} %}}{}{{% endset %}}", inside()),
            12 => format!("{{% with {{{name}: {e}}} %}}{}{{% endwith %}}", inside()),
            13 => format!("{{% filter upper %}}{}{{% endfilter %}}", inside()),
            14 => format!("{{%- spaceless -%}}{}{{%- endspaceless -%}}", inside()),
            15 => format!("{{% autoescape false %}}{}{{% endautoescape %}}", inside()),
            16 => {
                let inside = inside();
                *blocks += 1;
                format!("{{% block b{blocks} %}}{inside}{{% endblock %}}")
            }
            _ => format!("{{% include 'inc' with {{{name}: {e}}} %}}"),
        };
        out += &piece;
    }
    out
}

/// Whatever the file holds, it is translated or refused, and what comes out
/// is good minijinja with the same number of lines.
#[test]
fn any_input() {
    let rounds = std::env::var("ALOLA_FUZZ").map_or(5_000, |n| n.parse().unwrap());
    let theme = include_str!("fixtures/site_basic/themes/default/index.twig");
    let mut seeds: Vec<&str> = PRINTS.iter().map(|p| p.0).chain([theme]).collect();
    seeds.extend(FILES.iter().flat_map(|f| f.0).map(|f| f.1));
    let mut dice = Dice(0x5eed_a101a);
    let (mut translated, mut rendered) = (0, 0);
    let mut unknown = Vec::new();
    for round in 0..rounds {
        let source = match round % 4 {
            // Any tokens in any order.
            0 => (0..1 + dice.roll(30))
                .map(|_| dice.pick(TOKENS).to_string() + dice.pick(&["", " "]))
                .collect(),
            // A good template with a few changes.
            1 => {
                let seed = seeds[dice.roll(seeds.len())];
                let mut chars: Vec<char> = seed.chars().collect();
                for _ in 0..1 + dice.roll(4) {
                    let at = dice.roll(chars.len() + 1);
                    let end = (at + dice.roll(4)).min(chars.len());
                    chars.splice(at..end, dice.pick(TOKENS).chars());
                }
                chars.into_iter().collect()
            }
            // Tags which are closed, with expressions which can be read.
            _ => {
                let start = "{% macro m(p) %}{{ p }}{% endmacro %}{% import 'f' as f %}\
                             {% from 'f' import n as imported %}";
                let body = body(&mut dice, 3, &mut 0);
                match round % 8 {
                    // Then the macro is there before its place.
                    2 => body + start,
                    _ => start.to_string() + &body,
                }
            }
        };
        let Ok(out) = translate(&source, "t.twig") else {
            continue;
        };
        translated += 1;
        let line_ends = |text: &str| text.matches('\n').count();
        let normal = source.replace("\r\n", "\n").replace('\r', "\n");
        assert_eq!(line_ends(&normal), line_ends(&out), "{source:?}\n{out:?}");
        let files = [
            ("t.twig", source.as_str()),
            ("inc", "[{{ o }}]"),
            ("f", "{% macro n() %}n{% endmacro %}"),
        ];
        match ThemeEnv::from_sources(&files, true) {
            Ok(_) => {}
            // A `for` with no end is left for minijinja to refuse.
            Err(e) if e[0].msg.contains("unexpected end of input") => continue,
            Err(e) => panic!("{source}\n--- gave\n{out}\n--- and\n{}", e[0]),
        }
        let result = render(&files, true);
        assert!(!result.contains("engine failed"), "{source}\n{out}");
        match result.contains("unknown filter") || result.contains("unknown test") {
            true => unknown.push(format!("{source}\n{out}\n{result}")),
            false => rendered += 1,
        }
    }
    println!("{rounds} inputs, {translated} translated, {rendered} rendered");
    assert!(unknown.is_empty(), "{}", unknown.join("\n"));
    assert!(translated > rounds / 20, "{translated} of {rounds}");
}

/// Where Twig stops, as the name holds no import there.
#[test]
fn a_name_which_is_no_import_any_more_stops_the_page() {
    let g = ("g", "{% macro m(x) %}G{{ x }}{% endmacro %}");
    let in_macro = "{% import 'g' as f %}{% macro q() %}{% if false %}{% import 'g' as f %}{% endif %}\
                    {{ f.m(2) }}{% endmacro %}{{ _self.q() }}";
    let child = "{% extends 'p' %}{% import 'g' as f %}{% block x %}{{ f.m(1) }}{% endblock %}";
    let with_parent = |parent| vec![("a", child), ("p", parent), g];
    let block = "{% block x %}{% endblock %}";
    let (set, with, loops) = (
        format!("{{% set f = 1 %}}{block}"),
        format!("{{% with {{f: 1}} %}}{block}{{% endwith %}}"),
        format!("{{% for f in [1] %}}{block}{{% endfor %}}"),
    );
    for files in [
        vec![("a", in_macro), g],
        with_parent(&set),
        with_parent(&with),
        with_parent(&loops),
    ] {
        let theme = ThemeEnv::from_sources(&files, true).unwrap();
        let context = support::small_site().context(&PageRequest::default());
        let error = theme.render("a", context.unwrap()).unwrap_err().to_string();
        assert!(
            error.contains("its `import` tag was not reached"),
            "{error}"
        );
    }
    let parent = "{% set f = 9 %}{% if false %}{% import 'g' as f %}{% endif %}{{ f.m(1) }}";
    let files = [
        ("a", "{% extends 'p' %}{% import 'g' as f %}"),
        ("p", parent),
        g,
    ];
    let theme = ThemeEnv::from_sources(&files, true).unwrap();
    let context = support::small_site().context(&PageRequest::default());
    let error = theme.render("a", context.unwrap()).unwrap_err().to_string();
    assert!(
        error.contains("its `import` tag was not reached"),
        "{error}"
    );
    let later = format!("{block}{{% set f = 1 %}}");
    assert_eq!(render(&with_parent(&later), true), "G1");
}

/// Pages where `loop` has another value than in Pico. What each prints was
/// compared with the real Twig.
#[test]
fn a_loop_which_differs_is_warned_about() {
    const READER: &str = "{% block x %}\n{{ loop.index }}{% endblock %}";
    let warnings = |body: &str, parent: &str| {
        let child = format!("{{% extends 'p' %}}{{% block x %}}\n\n{body}{{% endblock %}}");
        let part = ("i", parent.trim_start_matches("{% block x %}"));
        let part = (part.0, part.1.trim_end_matches("{% endblock %}"));
        ThemeEnv::from_sources(&[("c", &child), ("p", parent), part], true)
            .unwrap()
            .warnings
    };
    let differs = [
        (
            "{% for a in 5..6 %}{{ parent() }}{% endfor %}",
            "parent's block",
        ),
        (
            "{% for a in 5..6 %}{{ parent() }}{% include 'i' only %}{% endfor %}",
            "parent's block",
        ),
        (
            "{% for a in 5..6 %}{{ parent() }}{% for b in 1..1 %}{{ loop.index }}{% endfor %}{% endfor %}",
            "parent's block",
        ),
        (
            "{% for a in 5..6 %}{{ loop.index }}{% for b in 1..2 %}{% if t %}{{ parent() }}{% endif %}{% endfor %}{% endfor %}",
            "parent's block",
        ),
        (
            "{% for q in 5..6 %}{% for a in [] %}{% else %}{{ parent() }}{% endfor %}{% endfor %}",
            "parent's block",
        ),
        (
            "{% for a in [] %}{{ loop.index }}{% else %}{{ parent() }}{% endfor %}",
            "`else`",
        ),
        (
            "{% for a in [] %}{% else %}{% include 'i' %}{% endfor %}",
            "`else`",
        ),
        (
            "{% for a in [] %}{% else %}{{ include('i') }}{% endfor %}",
            "`else`",
        ),
        (
            "{% for a in [] %}{% else %}{% block y %}{% include 'i' %}{% endblock %}{% endfor %}",
            "`else`",
        ),
        (
            "{% for a in [] %}{% else %}{{ block('x') }}{% endfor %}",
            "`else`",
        ),
    ];
    for (body, part) in differs {
        let found = warnings(body, READER);
        let [warning] = &found[..] else {
            panic!("{body}: {found:?}");
        };
        assert!(warning.starts_with("c:3: "), "{warning}");
        assert!(
            warning.contains(part) && warning.contains(":2 reads"),
            "{warning}"
        );
        // Nothing reads it.
        let other = "{% block x %}{% for a in 1..2 %}{{ loop.index }}{% endfor %}{% endblock %}";
        assert_eq!(warnings(body, other), [""; 0], "{body}");
    }
    for body in [
        "{{ parent() }}{% include 'i' %}{{ block('x') }}",
        "{% for a in 5..6 %}{{ loop.index }}{{ parent() }}{% endfor %}",
        "{% for a in 5..6 %}{{ parent() }}{% include 'i' %}{% endfor %}",
        "{% for a in 5..6 %}{{ parent() }}{{ include('i') }}{% endfor %}",
        "{% for a in 5..6 %}{{ parent() }}{% for b in 1..1 %}{% include 'i' %}{% endfor %}{% endfor %}",
        "{% for a in 5..6 %}{{ parent() }}{% for b in 1..1 %}{{ loop.index }}{{ map[a] }}{% endfor %}{% endfor %}",
        "{% for a in 5..6 %}{{ parent() }}{% block y %}{% endblock %}{% endfor %}",
        "{% for a in 5..6 %}{{ parent() }}{{ block('x') }}{% endfor %}",
        "{% for a in [] %}{% else %}{{ parent() }}{% endfor %}",
        "{% for q in 5..6 %}{{ loop.index }}{% for a in [] %}{% else %}{{ parent() }}{% endfor %}{% endfor %}",
        "{% for a in [] %}{% else %}{% include 'i' only %}{% endfor %}",
        "{% for a in [] %}{% else %}{% for z in 7..8 %}{% include 'i' %}{% endfor %}{% endfor %}",
    ] {
        assert_eq!(warnings(body, READER), [""; 0], "{body}");
    }
    // This one needs no other template.
    let list = "{% for a in 5..6 %}{% for b in 1..loop.index %}{{ b }}{% endfor %}{% endfor %}";
    let found = warnings(list, "");
    assert!(
        found.len() == 1 && found[0].starts_with("c:3: "),
        "{found:?}"
    );
    let list = "{% for a in 5..6 %}{{ loop.first }}{% for b in 1..loop.index %}{{ b }}{% endfor %}{% endfor %}";
    assert_eq!(warnings(list, READER), [""; 0]);

    let many = "{% for a in 5..6 %}{{ parent() }}{% endfor %}\n".repeat(30);
    let found = warnings(&many, READER);
    assert_eq!(found.len(), 11);
    assert!(found[10].starts_with("20 more places"), "{found:?}");
}

/// Only what stands at the place counts, and not some other part of the theme.
#[test]
fn a_loop_warning_is_about_what_is_shown_there() {
    let card = "{{ loop.index }}";
    let own = "{% for a in 1..2 %}{{ loop.index }}{% include 'card' %}{% endfor %}";
    let warnings = |body: &str| {
        let files = [
            ("a", body),
            ("card", card),
            ("empty", "-"),
            ("own", own),
            (
                "deep",
                "{% if t %}{% include './empty' %}{% include './card' %}{% endif %}",
            ),
            ("only", "{% include 'card' only %}"),
            ("any", "{% include word %}"),
            ("child", "{% extends 'base' %}{% block own %}{% endblock %}"),
            (
                "base",
                "{% block own %}{% endblock %}{% block card %}{% include 'card' %}{% endblock %}",
            ),
            ("round", "{% include 'round' %}"),
        ];
        ThemeEnv::from_sources(&files, true).unwrap().warnings
    };
    let page = |shown: &str| {
        format!("{{% for p in pages %}}{{% include 'card' %}}{{% else %}}{shown}{{% endfor %}}")
    };
    for (shown, is_odd) in [
        ("{% include 'empty' %}", false),
        ("{% include 'own' %}", false),
        ("{% include 'only' %}", false),
        ("{% include 'round' %}", false),
        ("{% include 'missing' ignore missing %}", false),
        ("{% include ['missing', 'empty'] %}", false),
        ("{% block b %}{% include 'own' %}{% endblock %}", false),
        ("{% include 'card' %}", true),
        ("{% include 'deep' %}", true),
        ("{% include 'child' %}", true),
        ("{% include ['empty', 'card'] %}", true),
        ("{% block b %}{{ loop.index }}{% endblock %}", true),
        (
            "{% block b %}{% block c %}{% include 'deep' %}{% endblock %}{% endblock %}",
            true,
        ),
        // What these show is only known later.
        ("{% include word %}", true),
        ("{% include t ? 'empty' : 'own' %}", true),
        ("{% include 'any' %}", true),
    ] {
        let found = warnings(&page(shown));
        assert_eq!(found.len(), usize::from(is_odd), "{shown}: {found:?}");
        assert!(found.iter().all(|warning| warning.starts_with("a:1: ")));
    }
    let blocks = "{% block one %}{% endblock %}{% block two %}{{ loop.index }}{% endblock %}";
    for (name, count) in [("one", 0), ("two", 1)] {
        let called = page(&format!("{{{{ block('{name}') }}}}")) + blocks;
        assert_eq!(warnings(&called).len(), count, "{name}");
        let child = format!(
            "{{% extends 'p' %}}{{% block {name} %}}{{% for a in 1..2 %}}{{{{ parent() }}}}{{% endfor %}}{{% endblock %}}"
        );
        let files = [("a", &*child), ("p", blocks)];
        let theme = ThemeEnv::from_sources(&files, true).unwrap();
        assert_eq!(theme.warnings.len(), count, "{name}");
    }
}

/// These differ for sure, so they are among the named ones.
#[test]
fn lists_of_inner_loops_are_named_first() {
    let list = "{% for a in 5..6 %}{% for b in 1..loop.index %}{% endfor %}{% endfor %}";
    let page = "{% for a in [] %}{% else %}{% include 'i' %}{% endfor %}\n".repeat(12) + list;
    let files = [("a", &*page), ("i", "{{ loop.index }}")];
    let found = ThemeEnv::from_sources(&files, true).unwrap().warnings;
    assert_eq!(found.len(), 11);
    assert!(
        found[0].starts_with("a:13: `loop` in the list"),
        "{found:?}"
    );
    assert!(found[1].starts_with("a:1: "), "{found:?}");
    assert!(found[10].starts_with("3 more places"), "{found:?}");
}

#[test]
fn some_names_of_a_date_stop_the_page() {
    for name in ["date", "timezone_type"] {
        for test in ["is defined ? 1", "?? 'q'", "|default('d')"] {
            let page = format!("{{% set d = date(5) %}}{{{{ d.{name} {test} }}}}");
            let theme = ThemeEnv::from_sources(&[("a", &page)], true).unwrap();
            let context = support::small_site().context(&PageRequest::default());
            let error = theme.render("a", context.unwrap()).unwrap_err().to_string();
            assert!(
                error.contains(&format!("a date has no `{name}` here")),
                "{error}"
            );
        }
    }
}
