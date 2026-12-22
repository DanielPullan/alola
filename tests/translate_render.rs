//! Renders translated templates, with small stand-ins for the helpers. The
//! wanted output is what Twig 1.44 gives, worked out from its source.

use std::collections::BTreeMap;

use alola::theme::translate::{NameKind, required_names, syntax, translate};
use minijinja::value::{Kwargs, Rest, Value, ValueKind};
use minijinja::{AutoEscape, Environment, Error, ErrorKind, State, UndefinedBehavior, context};

fn text(v: &Value) -> String {
    match v.kind() {
        ValueKind::Undefined | ValueKind::None => String::new(),
        ValueKind::Bool => if v.is_true() { "1" } else { "" }.into(),
        ValueKind::Number => f64::try_from(v.clone())
            .map(|n| n.to_string())
            .unwrap_or_default(),
        _ => v.to_string(),
    }
}

fn number(v: &Value) -> f64 {
    match v.kind() {
        ValueKind::String => v.as_str().and_then(|s| s.parse().ok()).unwrap_or(0.0),
        ValueKind::Bool => f64::from(u8::from(v.is_true())),
        _ => f64::try_from(v.clone()).unwrap_or(0.0),
    }
}

fn whole(n: f64) -> Value {
    match n.fract() == 0.0 {
        true => Value::from(n as i64),
        false => Value::from(n),
    }
}

fn items(v: &Value) -> Vec<(Value, Value)> {
    let iter = v.try_iter().into_iter().flatten();
    match v.kind() {
        ValueKind::Map => iter
            .map(|k| (k.clone(), v.get_item(&k).unwrap_or_default()))
            .collect(),
        ValueKind::Seq | ValueKind::Iterable => {
            iter.enumerate().map(|(i, v)| (Value::from(i), v)).collect()
        }
        _ => Vec::new(),
    }
}

fn values(v: Value) -> Vec<Value> {
    items(&v).into_iter().map(|i| i.1).collect()
}

/// PHP's truth. Captured text is an object to PHP, so there `0` is true.
fn truth(v: &Value) -> bool {
    match v.kind() {
        ValueKind::Undefined | ValueKind::None => false,
        ValueKind::Bool => v.is_true(),
        ValueKind::Number => number(v) != 0.0,
        ValueKind::String => !text(v).is_empty() && (v.is_safe() || text(v) != "0"),
        _ => v.len() != Some(0),
    }
}

/// PHP's `==`.
fn equal(a: &Value, b: &Value) -> bool {
    use ValueKind::{Bool, None, Number, String, Undefined};
    match (a.kind(), b.kind()) {
        (None | Undefined, String) | (String, None | Undefined) => text(a) == text(b),
        (Bool | None | Undefined, _) | (_, Bool | None | Undefined) => truth(a) == truth(b),
        (Number, String) | (String, Number) => {
            let as_number = |v: &Value| text(v).trim().parse::<f64>().ok();
            match (as_number(a), as_number(b)) {
                (Some(a), Some(b)) => a == b,
                _ => text(a) == text(b),
            }
        }
        _ => a == b,
    }
}

/// Captured text where a number is wanted.
fn refuse_safe(values: &[&Value]) -> Result<(), Error> {
    let is_object = |v: &&Value| v.is_safe() && !text(v).is_empty();
    if values.iter().any(is_object) {
        let msg = "captured text is not a number; write `(a ~ '')`";
        return Err(Error::new(ErrorKind::InvalidOperation, msg));
    }
    Ok(())
}

fn escape(v: &Value) -> String {
    let mut out = String::new();
    for c in text(v).chars() {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            '\'' => out += "&#039;",
            _ => out.push(c),
        }
    }
    out
}

fn stand_ins(env: &mut Environment) {
    for (kind, name) in required_names() {
        let missing = move |_: Rest<Value>| -> Result<Value, Error> {
            Err(Error::new(ErrorKind::InvalidOperation, "no stand-in"))
        };
        match kind {
            NameKind::Filter => env.add_filter(name, missing),
            NameKind::Function => env.add_function(name, missing),
            NameKind::Test => env.add_test(name, |_: Rest<Value>| false),
            NameKind::Method => {}
        }
    }
    env.add_filter("safe", |v: Value| Value::from_safe_string(text(&v)));
    env.add_filter("escape", |v: Value| escape(&v));
    env.add_filter("twig_escape", |v: Value| match v.is_safe() {
        true => v,
        false => Value::from_safe_string(escape(&v)),
    });
    env.add_filter("upper", |v: Value| text(&v).to_uppercase());
    env.add_filter("lower", |v: Value| text(&v).to_lowercase());
    env.add_filter("striptags", |v: Value| {
        let mut inside = false;
        let mut keep = |c: char| {
            let kept = !inside && c != '<';
            inside = c == '<' || (inside && c != '>');
            kept
        };
        text(&v).chars().filter(|c| keep(*c)).collect::<String>()
    });
    env.add_filter("nl2br", |v: Value| text(&v).replace('\n', "<br />\n"));
    env.add_filter("spaceless", |v: Value| {
        text(&v).replace("> <", "><").replace(">\n<", "><")
    });
    env.add_filter("markdown", |v: Value, _: Kwargs| {
        format!("<p>{}</p>", text(&v))
    });
    env.add_filter("content", |v: Value| format!("<i>{}</i>", text(&v)));
    env.add_filter("url", |v: Value| text(&v).replace("%base_url%", "http://x"));
    env.add_filter("link", |v: Value| match text(&v).as_str() {
        "" => "/".into(),
        "index" if !v.is_safe() => "/".into(),
        page => format!("/?{page}"),
    });
    env.add_filter("length", |v: Value| v.len().unwrap_or(text(&v).len()));
    env.add_filter("default", |v: Value, or: Option<Value>| {
        match text(&v).is_empty() || v.len() == Some(0) {
            true => or.unwrap_or_else(|| "".into()),
            false => v,
        }
    });
    env.add_filter("join", |v: Value, glue: Option<String>| {
        let parts = match v.kind() {
            ValueKind::Undefined | ValueKind::None => Vec::new(),
            ValueKind::Seq | ValueKind::Iterable | ValueKind::Map => values(v),
            _ => {
                refuse_safe(&[&v])?;
                vec![v]
            }
        };
        let parts: Vec<_> = parts.iter().map(text).collect();
        Ok::<_, Error>(parts.join(&glue.unwrap_or_default()))
    });
    env.add_filter("bitwise_and", |a: i64, b: i64| a & b);
    env.add_function("twig_concat", |parts: Rest<Value>| {
        parts.iter().map(text).collect::<String>()
    });
    env.add_function("twig_math", |a: Value, op: &str, b: Value| {
        refuse_safe(&[&a, &b])?;
        let (a, b) = (number(&a), number(&b));
        Ok::<_, Error>(whole(match op {
            "+" => a + b,
            "-" => a - b,
            "*" => a * b,
            "/" => a / b,
            "//" => (a / b).floor(),
            "%" => a % b,
            _ => a.powf(b),
        }))
    });
    env.add_function("twig_compare", |a: Value, op: &str, b: Value| {
        if a.is_number() || b.is_number() {
            refuse_safe(&[&a, &b])?;
        }
        Ok::<_, Error>(match op {
            "==" => equal(&a, &b),
            "!=" => !equal(&a, &b),
            "<" => number(&a) < number(&b),
            ">" => number(&a) > number(&b),
            "<=" => number(&a) <= number(&b),
            _ => number(&a) >= number(&b),
        })
    });
    env.add_function("twig_in", |a: Value, b: Value| match b.as_str() {
        Some(b) => b.contains(&text(&a)),
        None => values(b).iter().any(|b| equal(&a, b)),
    });
    env.add_function("twig_range", |a: i64, b: i64| -> Vec<i64> {
        match a <= b {
            true => (a..=b).take(99).collect(),
            false => (b..=a).rev().take(99).collect(),
        }
    });
    env.add_function("twig_true", |v: Value| truth(&v));
    env.add_function("twig_values", values);
    env.add_function("twig_items", |v: Value| -> Vec<Value> {
        let pairs = items(&v).into_iter();
        pairs.map(|(k, v)| Value::from(vec![k, v])).collect()
    });
    env.add_function("twig_get", |v: Value, key: Value| {
        v.get_item(&key).unwrap_or_default()
    });
    env.add_function("twig_key", |v: Value| v);
    env.add_function("twig_value", |v: Value| match v.is_undefined() {
        true => Value::from(()),
        false => v,
    });
    env.add_function(
        "twig_include",
        |state: &State, name: &str, vars: Value, ignore: bool| match state.env().get_template(name)
        {
            Err(_) if ignore => Ok(Value::from("")),
            template => template?.render(vars).map(Value::from_safe_string),
        },
    );
    env.add_function("pages", || vec!["p1", "p2"]);
    env.add_test("none", |v: Value| v.is_undefined() || v.is_none());
    env.add_test("empty", |v: Value| {
        text(&v).is_empty() || v.len() == Some(0)
    });
    fn rest(v: &Value, by: &Value) -> Result<i64, Error> {
        refuse_safe(&[v, by])?;
        Ok(number(v) as i64 % number(by) as i64)
    }
    env.add_test("odd", |v: Value| rest(&v, &2.into()).map(|r| r != 0));
    env.add_test("even", |v: Value| rest(&v, &2.into()).map(|r| r == 0));
    env.add_test("divisible_by", |v: Value, by: Value| {
        rest(&v, &by).map(|r| r == 0)
    });
    env.add_test("same_as", |a: Value, b: Value| {
        // An empty capture is plain text to PHP.
        let is_object = |v: &Value| v.is_safe() && !text(v).is_empty();
        a.kind() == b.kind() && is_object(&a) == is_object(&b) && a == b
    });
    env.set_unknown_method_callback(|_, value, name, args| {
        let other = args.first().and_then(|v| v.as_str());
        match (name, value.as_str(), other) {
            ("startswith", Some(a), Some(b)) => Ok(a.starts_with(b).into()),
            ("endswith", Some(a), Some(b)) => Ok(a.ends_with(b).into()),
            ("startswith" | "endswith", _, _) => Ok(false.into()),
            _ => Err(ErrorKind::UnknownMethod.into()),
        }
    });
}

/// `escapes` is false for a site which has `autoescape: false`.
fn environment(files: &[(&str, &str)], escapes: bool) -> Environment<'static> {
    let mut env = Environment::new();
    env.set_syntax(syntax());
    env.set_undefined_behavior(UndefinedBehavior::Chainable);
    // Always on. Otherwise what `set` and macros give isn't marked as safe.
    env.set_auto_escape_callback(|_| AutoEscape::Html);
    // minijinja's own also escapes `/`, and prints `None`.
    env.set_formatter(move |out, _, value| {
        let escaped = match value.is_safe() || !escapes {
            true => text(value),
            false => escape(value),
        };
        out.write_str(&escaped).map_err(Error::from)
    });
    stand_ins(&mut env);
    for (name, source) in files {
        let source = translate(source, name).unwrap_or_else(|e| panic!("{source}\n{e}"));
        env.add_template_owned(name.to_string(), source.clone())
            .unwrap_or_else(|e| panic!("{source}\n{e:#}"));
    }
    env
}

fn variables() -> Value {
    context! {
        t => true,
        f => false,
        nothing => Value::from(()),
        two => 2.0,
        word => "word",
        html => "<b>",
        lines => "a\n<",
        zero => 0,
        text0 => "0",
        list => ["a", "b", "c"],
        map => BTreeMap::from([("k1", "v1"), ("k2", "v2")]),
        deep => context! { a => context! { b => "c" } },
        o => "context",
    }
}

fn render(files: &[(&str, &str)], escapes: bool) -> String {
    let env = environment(files, escapes);
    let template = env.get_template(files[0].0).unwrap();
    match template.render(variables()) {
        Ok(out) => out,
        Err(e) => format!("{e:#}"),
    }
}

/// One file, and what Twig prints.
const PRINTS: &[(&str, &str)] = &[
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
        "/ / /?aad0",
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

#[test]
fn prints() {
    let mut wrong = Vec::new();
    for (source, wanted) in PRINTS {
        let out = render(&[("a.twig", source)], true);
        if out != *wanted {
            let jinja = translate(source, "").unwrap();
            wrong.push(format!(
                "{source}\n  as   {jinja}\n  want {wanted:?}\n  got  {out:?}"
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

/// One file, and what Twig prints for a site which has `autoescape: false`.
const UNESCAPED: &[(&str, &str)] = &[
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

#[test]
fn prints_without_escaping() {
    for (source, wanted) in UNESCAPED {
        assert_eq!(render(&[("a.twig", source)], false), *wanted, "{source}");
    }
}

/// Several files. The first is printed.
const FILES: &[(&[(&str, &str)], &str)] = &[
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
        ];
        return dice.pick(&simple).into();
    }
    let mut part = || expression(dice, depth - 1);
    let (a, b, c) = (part(), part(), part());
    match dice.roll(16) {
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
            10 => format!("{{% for v in 1..3 if v != 2 %}}{}{{% endfor %}}", inside()),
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
    let env = environment(
        &[
            ("inc", "[{{ o }}]"),
            ("f", "{% macro n() %}n{% endmacro %}"),
        ],
        true,
    );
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
                start.to_string() + &body(&mut dice, 3, &mut 0)
            }
        };
        let Ok(out) = translate(&source, "t.twig") else {
            continue;
        };
        translated += 1;
        let line_ends = |text: &str| text.matches('\n').count();
        let normal = source.replace("\r\n", "\n").replace('\r', "\n");
        assert_eq!(line_ends(&normal), line_ends(&out), "{source:?}\n{out:?}");
        let template = match env.template_from_named_str("t.twig", &out) {
            Ok(template) => template,
            // A `for` with no end is left for minijinja to refuse.
            Err(e) if e.to_string().contains("unexpected end of input") => continue,
            Err(e) => panic!("{source}\n--- gave\n{out}\n--- and\n{e:#}"),
        };
        match template.render(variables()) {
            Ok(_) => rendered += 1,
            Err(e) => {
                let kind = e.kind();
                if matches!(kind, ErrorKind::UnknownFilter | ErrorKind::UnknownTest) {
                    unknown.push(format!("{source}\n{out}\n{e}"));
                }
            }
        }
    }
    println!("{rounds} inputs, {translated} translated, {rendered} rendered");
    assert!(unknown.is_empty(), "{}", unknown.join("\n"));
    assert!(translated > rounds / 20, "{translated} of {rounds}");
}
