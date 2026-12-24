//! What stops a template that asks for too much, and what doesn't.

mod support;

use std::fmt::Write;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use alola::site::Site;
use alola::theme::ThemeEnv;
use support::{folder, get, render_at, request, site, small_site};

/// Renders one hostile template from a thread with a small stack.
fn hostile(files: &[(&str, &str)]) -> String {
    hostile_at(small_site(), files)
}

fn hostile_at(site: &'static Site, files: &[(&str, &str)]) -> String {
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
    std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(move || {
            let files: Vec<(&str, &str)> = files
                .iter()
                .map(|(a, b)| (a.as_str(), b.as_str()))
                .collect();
            render_at(site, "/", &files, true)
        })
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn hostile_templates_end_with_an_error() {
    let deep = "nested";
    let work = "too much work";
    let long = "over the limit";
    let rows = [
        ("{% include 'a' %}", deep),
        ("{% include 'a' only %}", "nested"),
        (
            "{% macro m() %}{{ _self.m() }}{% endmacro %}{{ _self.m() }}",
            deep,
        ),
        (
            "{% macro m(a) %}{{ _self.m(a)|upper|trim }}{% endmacro %}{{ _self.m(1) }}",
            deep,
        ),
        ("{% block b %}{{ block('b') }}{% endblock %}", deep),
        (
            "{{ _self.m() }}{% macro m() %}{{ _self.m() }}{% endmacro %}",
            deep,
        ),
        ("{{ (1..99999)|reduce((c, v) => [c]) ? 1 }}", "deep"),
        ("{{ (1..99999)|reduce((c, v) => c ~ c, 'aaaaaaaa') }}", long),
        (
            "{{ (1..99999)|filter(v => (1..99999)|filter(w => (1..99999)|filter(x => 0))) }}",
            work,
        ),
        ("{% for a in 1..9999999 %}{% endfor %}", long),
        (
            "{% for a in 1..99999 %}{% for b in 1..99999 %}{% endfor %}{% endfor %}",
            work,
        ),
        (
            "{% for a in 1..99999 %}{{ content }}{% for b in pages %}{{ b.content }}{% endfor %}{% endfor %}",
            "",
        ),
        (
            "{% set s = 'aaaaaaaaaaaaaaaa' %}{% for a in 1..99 %}{% set s = s ~ s %}{% endfor %}",
            long,
        ),
        (
            "{% set s = 'a' %}{% for a in 1..99 %}{% set s = s|replace({a: 'aaaaaaaaaaaaaaaaaa'}) %}{% endfor %}",
            long,
        ),
        (
            "{% set s = '&' %}{% for a in 1..99 %}{% set s = (s ~ s)|e %}{% endfor %}",
            long,
        ),
        (
            "{% set s = '\n' %}{% for a in 1..99 %}{% set s = s|nl2br|replace({b: \"\n\"}) %}{% endfor %}",
            work,
        ),
        (
            "{% set s = ['a'] %}{% for a in 1..99 %}{% set s = [s|join('aaaaaaaaaaaaaaaaaa'), s|join('a')] %}{% endfor %}",
            long,
        ),
        (
            "{% set s = ['a'] %}{% for a in 1..99 %}{% set s = s|merge(s) %}{% endfor %}",
            work,
        ),
        (
            "{% set s = 'a' %}{% for a in 1..24 %}{% set s = s ~ s %}{% endfor %}{{ s|split('')|length }}",
            long,
        ),
        (
            "{% set a = [] %}{% for i in 1..99999 %}{% set a = [a] %}{% endfor %}",
            deep,
        ),
        (
            "{% set a = [] %}{% for i in 1..99999 %}{% set a = [a ?? 1] %}{% endfor %}",
            deep,
        ),
        (
            "{% set a = {} %}{% for i in 1..99999 %}{% set a = {b: a} %}{% endfor %}",
            deep,
        ),
        (
            "{% set a = [] %}{% for i in 1..99999 %}{% set a = [t ? a : 1] %}{% endfor %}",
            deep,
        ),
        (
            "{% set a = [] %}{% for i in 1..99999 %}{% set a = [a|default(1)] %}{% endfor %}",
            deep,
        ),
        (
            "{% set a = [] %}{% for i in 1..99999 %}{% set a = [[[a]]] %}{% endfor %}",
            deep,
        ),
        (
            "{% set a = [] %}{% for i in 1..99999 %}{% set a = [a|raw|merge([a])] %}{% endfor %}",
            "",
        ),
        (
            "{% set a = [] %}{% for i in 1..99999 %}{% set a = [a]|batch(1) %}{% endfor %}",
            deep,
        ),
        (
            "{% set a = [1] %}{% for i in 1..200 %}{% set a = [a, a] %}{% endfor %}",
            work,
        ),
        (
            "{% set a = [1] %}{% for i in 1..30 %}{% set a = [a, a] %}{% endfor %}{{ a == [a, a] }}",
            work,
        ),
        (
            "{% set a = [1] %}{% for i in 1..22 %}{% set a = [a, a] %}{% endfor %}{{ a|json_encode }}",
            "",
        ),
        (
            "{% for i in 1..99999 %}{% for j in 1..999 %}{% if (1..50000)|sort is empty %}{% endif %}{% endfor %}{% endfor %}",
            work,
        ),
        (
            "{% for i in 1..99999 %}{{ pages()|length }}{{ pages|sort_by('id')|length }}{% endfor %}",
            "",
        ),
    ];
    let loops = |code: &str| {
        format!(
            "{{% for i in 1..99999 %}}{{% for j in 1..999 %}}{{% if ({code}) is null %}}{{% endif %}}{{% endfor %}}{{% endfor %}}"
        )
    };
    let slow = [
        "'%config.'|markdown",
        "'%config.setting1%'|markdown",
        "'a'|markdown",
        "'a'|markdown(singleLine=true)",
        "pages('', 0, 1000)|length",
        "pages('', n, 1000)|length",
        "'%base_url%/a'|url",
        "'d1/p1'|content|length",
        "0|date('cccccccccccccccccccccccccccc')",
        "(1..99999)[99998]",
        "[1]|filter(v => v)",
        "(1..99999)|filter(v => v)",
        "(1..99999)|reduce((c, v) => c + v)",
        "pages|filter(p => p.id)",
        "_context['a' ~ '']",
    ]
    .map(loops);
    let small = rows.iter().map(|(a, b)| (small_site(), *a, *b));
    let big = slow
        .iter()
        .map(|source| (big_site(), source.as_str(), work));
    for (site, source, part) in small.chain(big) {
        // Not a part of the time.
        big_site();
        let start = Instant::now();
        let got = hostile_at(site, &[("a", source)]);
        let place = got.starts_with("a:");
        let is_error = place && got.contains(part);
        assert!(!got.contains("took too long"), "{source}");
        assert!(
            is_error || part.is_empty(),
            "{source}\n{}",
            &got[..got.len().min(300)]
        );
        let limit = if cfg!(debug_assertions) { 120 } else { 15 };
        assert!(
            start.elapsed().as_secs() < limit,
            "{source}: {:?}",
            start.elapsed()
        );
        println!("{:?} {source}", start.elapsed());
    }
    // Includes that go round.
    let got = hostile(&[
        ("a", "{% include 'b' only %}"),
        ("b", "{% include 'a' only %}"),
    ]);
    assert!(got.contains("nested"), "{got}");
    let got = hostile(&[("a", "{% extends 'b' %}"), ("b", "{% extends 'a' %}")]);
    assert!(got.starts_with(['a', 'b']) && got.contains(':'), "{got}");
}

/// A site with many settings and pages.
fn big_site() -> &'static Site {
    static SITE: OnceLock<Site> = OnceLock::new();
    SITE.get_or_init(|| {
        let config: String = (0..10_000)
            .map(|i| format!("setting{i}: value{i}\n"))
            .collect();
        assert!(config.len() > 189 * 1024);
        let mut files = vec![("config/config.yml".to_owned(), config)];
        for i in 0..1000 {
            files.push((format!("content/d{}/p{i}.md", i % 30), "Text".to_owned()));
        }
        let files: Vec<(&str, &str)> = files.iter().map(|(a, b)| (&**a, &**b)).collect();
        site(&files)
    })
}

/// Calls which take long count for more than one step. The number is one of
/// calls which must be too many. Without their charge, each of these loops
/// ends without an error.
#[test]
fn slow_calls_count_for_more() {
    let text = "{% set t = (1..30000)|join('é<') %}";
    let mut wrong = Vec::new();
    for (site, calls, setup, code) in [
        (big_site(), 600, "", "'%config.'|markdown"),
        (big_site(), 99_999, "", "pages('', 0, 1000)|length"),
        (big_site(), 5200, "", "pages('', n, 1000)|length"),
        (small_site(), 99_999, "", "'a'|markdown"),
        (small_site(), 99_999, "", "'a'|markdown(singleLine=true)"),
        (small_site(), 200, text, "t|markdown|length"),
        (small_site(), 200, text, "pages(t)|length"),
        (
            small_site(),
            5000,
            "{% set f = (1..2000)|join('c') %}",
            "0|date(f)|length",
        ),
    ] {
        let source = format!(
            "{setup}{{% for i in 1..{calls} %}}{{% if ({code}) is null %}}{{% endif %}}{{% endfor %}}"
        );
        let start = Instant::now();
        let got = hostile_at(site, &[("a", &source)]);
        println!("{:?} {code}", start.elapsed());
        if !got.contains("too much work") {
            wrong.push(format!("{calls} times {code}: {got}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// What costs one step must not go through a whole list.
#[test]
fn quick_steps_are_quick() {
    for (setup, calls, code) in [
        // A map with the names that a macro has is not written out each time.
        (
            "{% set m = {arguments: (1..99999)|merge([1]), caller: 1, x: 1} %}",
            9000,
            "m is iterable",
        ),
        ("{% set r = 1..99999 %}", 30_000, "r[99998] == 99999"),
        ("{% set r = 1..99999 %}", 1, "r == r"),
    ] {
        let start = Instant::now();
        let loops =
            format!("{{% for i in 1..{calls} %}}{{% if {code} %}}{{% endif %}}{{% endfor %}}");
        let got = hostile(&[("a", &format!("{setup}{loops}{{{{ {code} }}}}"))]);
        assert_eq!(got, "1", "{code}");
        let limit = if cfg!(debug_assertions) { 60 } else { 5 };
        println!("{:?} {code}", start.elapsed());
        assert!(
            start.elapsed().as_secs() < limit,
            "{code}: {:?}",
            start.elapsed()
        );
    }
}

/// Ordinary themes stay well inside the limits.
/// The template engine goes through a chain of filters by recursion, and the server
/// reads themes on threads with this much room.
#[test]
fn a_long_chain_of_filters_is_refused_or_works() {
    let load = |tag: &'static str, count: usize| {
        let read = move || {
            let filters = vec!["trim"; count].join("|");
            let text = format!("{{% {tag} {filters} %}} x {{% end{tag} %}}");
            render_at(small_site(), "/", &[("a", &text)], true)
        };
        let thread = std::thread::Builder::new().stack_size(8 * 1024 * 1024);
        thread.spawn(read).unwrap().join().unwrap()
    };
    for tag in ["apply", "filter"] {
        assert_eq!(load(tag, 100), "x");
        let got = load(tag, 200_000);
        assert!(
            got.starts_with("refused: a:1") && got.contains("100"),
            "{got}"
        );
    }
}

#[test]
fn ordinary_nesting_is_fine() {
    let macros = "{% macro menu(n) %}{% if n > 0 %}<ul>{{ _self.menu(n - 1) }}</ul>{% endif %}{% endmacro %}{{ _self.menu(20) }}";
    assert_eq!(hostile(&[("a", macros)]).matches("<ul>").count(), 20);
    let files = [
        ("a", "{% include 'b' %}"),
        ("b", "{% include 'c' %}"),
        ("c", "{% include 'd' only %}"),
        ("d", "{% include 'e' only %}"),
        ("e", "{% include 'f' %}"),
        ("f", "end"),
    ];
    assert_eq!(hostile(&files), "end");
}

/// The time each of these takes has to be in line with what it counts for. The
/// limit on the time of a page must not be what ends them.
#[test]
fn work_is_counted_by_what_is_read() {
    static LONG: OnceLock<Site> = OnceLock::new();
    let long_page = LONG.get_or_init(|| {
        let page = "Some *text* and so on.\n".repeat(40_000);
        site(&[("content/index.md", &page)])
    });
    // The same long text 16,384 times.
    let list = "{% set t = (1..90000)|join('') %}{% set l = [t] %}\
                {% for i in 1..14 %}{% set l = l|merge(l) %}{% endfor %}";
    let mut map = "{% set k = (1..20000)|join('a') %}{% set m = {".to_owned();
    let mut texts = "{% set t = (1..90000)|join('a') %}{% set v = {".to_owned();
    for i in 0..20 {
        write!(map, "('{i}' ~ k): 1, ").unwrap();
        write!(texts, "'k{i}': t, ").unwrap();
    }
    map += "} %}";
    texts += "} %}";
    let no_digits = "{0: '', 1: '', 2: '', 3: '', 4: '', 5: '', 6: '', 7: '', 8: '', 9: ''}";
    let markdown = |count: usize, text: &str| {
        format!("{{% set d = (0..{count})|join('{text}')|replace({no_digits}) %}}")
    };
    let nested = markdown(2048, "- ")
        + &format!("{{% set d = d ~ 'x' ~ (0..4096)|join('\n')|replace({no_digits}) %}}");
    let abbreviations = markdown(4000, "ab ") + "{% set d = '*[ab]: c\n\n' ~ d %}";
    let (small, big) = (small_site(), big_site());
    let mut rows: Vec<(&Site, &str, &str)> = Vec::new();
    for code in [
        "5 in l",
        "'x' in l",
        "min(l)",
        "max(l)",
        "l == l",
        "l is same as(l)",
        "l|sort|length",
        "l|map('a')|length",
        "l|batch(3)|length",
        "t|round",
        "('0.' ~ t)|number_format",
        "(10.0 ** 300)|number_format(100)",
        "range(0.0, 9999, 0.1)|join|length",
        "('é'|replace({'é': t}))|json_encode|length",
        "url_param('q', 'bool', 1, l)",
        "t + 1",
        "range(t, t)|length",
        "[1][t]",
        "t starts with t",
    ] {
        rows.push((small, list, code));
    }
    for code in [
        "m|merge({y: 1})|length",
        "m == m",
        "m is same as(m)",
        "m|slice(0, 1000)|length",
        "m|slice(0, 1000, true)|length",
        "m|reverse|length",
        "m|sort|length",
        "m|map('a')|length",
        "m|batch(50)|length",
        "m['1' ~ k]",
        "[m, m, m, m, m, m, m, m]|map('1' ~ k)|length",
        "[m, m, m, m, m, m, m, m]|sort_by('1' ~ k)|length",
        "pages['1' ~ k].id",
        "('1' ~ k)|content",
        "'a'|link(m)|length",
        "m|url_encode|length",
        "m|json_encode|length",
        "'a'|markdown(m)|length",
        "'a'|replace(m)",
    ] {
        rows.push((small, &map, code));
    }
    for code in ["'x'|replace(v)", "v|join|length", "v|url_encode|length"] {
        rows.push((small, &texts, code));
    }
    let markdowns: Vec<String> = [
        "[a](",
        "[^a]",
        "a\n",
        "a*",
        "~",
        "a\n-|\n",
        "\\\\",
        "*",
        "_",
        "<a ",
        "<div markdown=1>b</div>\n",
    ]
    .iter()
    .map(|text| markdown(4000, text))
    .chain([nested, abbreviations])
    .collect();
    for setup in &markdowns {
        rows.push((small, setup, "d|markdown|length"));
        rows.push((small, setup, "d|markdown(singleLine=true)|length"));
    }
    for code in [
        "content|upper|length",
        "content|title|length",
        "content|length",
        "content|striptags|length",
        "content == '1'",
        "content|json_encode|length",
        "content ~ 'a' == 1",
    ] {
        rows.push((long_page, "", code));
    }
    for code in [
        "pages|map('url')|length",
        "pages|map('tree_node')|length",
        "pages|sort_by('title')|length",
        "pages|keys|length",
        "current_page|keys|length",
    ] {
        rows.push((big, "", code));
    }

    let mut sources: Vec<(&Site, String)> = rows
        .iter()
        .map(|(site, setup, code)| {
            let loops = format!("{{% for i in 1..99999 %}}{{% for j in 1..999 %}}{{% if ({code}) is null %}}{{% endif %}}{{% endfor %}}{{% endfor %}}");
            (*site, format!("{setup}{loops}"))
        })
        .collect();
    for names in [
        "l ignore missing",
        "['x', t] ignore missing",
        "l ignore missing only",
        "t ignore missing",
    ] {
        sources.push((
            small,
            format!("{list}{{% for i in 1..99999 %}}{{% include {names} %}}{{% endfor %}}"),
        ));
    }
    // One call.
    sources.push((small, format!("{list}{{{{ 5 in l }}}}")));

    let limit = if cfg!(debug_assertions) { 60.0 } else { 2.0 };
    let mut wrong = Vec::new();
    let mut times = Vec::new();
    for (site, source) in &sources {
        let start = Instant::now();
        let mut theme = ThemeEnv::from_sources(&[("a", source)], true)
            .unwrap_or_else(|e| panic!("{source}: {}", e[0]));
        if cfg!(debug_assertions) {
            theme.time_limit = Duration::from_secs(60);
        }
        let context = site.context(&request("/")).unwrap();
        let result = theme.render("a", context);
        let took = start.elapsed().as_secs_f64();
        let end = source.replace("{% for i in 1..99999 %}{% for j in 1..999 %}", "…");
        let end = end.chars().rev().take(110).collect::<Vec<_>>();
        let end: String = end.into_iter().rev().collect();
        let got = result.unwrap_or_else(|e| e.to_string());
        let got: String = got.chars().take(60).collect();
        times.push(format!("{took:5.2} s {got:?} {end}"));
        if took > limit || got.contains("took too long") {
            wrong.push(times.last().unwrap().clone());
        }
    }
    times.sort_by(|a, b| b.cmp(a));
    println!("{}", times.join("\n"));
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// One call which reads much more than its arguments are long.
#[test]
fn single_calls_are_counted_in_full() {
    let double = |name: &str, start: &str, times: usize| {
        format!(
            "{{% set {name} = '{start}' %}}{{% for i in 1..{times} %}}\
             {{% set {name} = {name} ~ {name} %}}{{% endfor %}}"
        )
    };
    let trim = double("t", "a", 18) + &double("m", "b", 16) + "{{ t|trim(m ~ 'a')|length }}";
    let start = Instant::now();
    assert_eq!(hostile(&[("a", &trim)]), "0");
    let took = start.elapsed().as_secs_f64();
    assert!(took < support::at_most(2.0).as_secs_f64(), "{took}");

    let deep = double("t", ">", 12) + "{{ t|markdown|length }}";
    let got = hostile(&[("a", &deep)]);
    assert!(
        got.starts_with("a:1: the `markdown` filter: ") && got.contains("100 levels"),
        "{got}"
    );
}

/// The same goes for a page's own text, which no template asks for.
#[test]
fn a_page_with_too_deep_quotes_is_an_error() {
    let deep = ">".repeat(2000);
    let row = |cell: &str| format!("|{cell}").repeat(20) + "|\n";
    let large = row("a") + &row("-") + &row("b").repeat(5000);
    let site = site(&[
        ("content/deep.md", &deep),
        ("content/large.md", &large),
        ("content/404.md", &deep),
        ("themes/default/index.twig", "{{ content }}"),
        (
            "themes/default/filter.twig",
            "{% if url_param('id', 'string') %}{{ url_param('id', 'string')|content }}{% endif %}",
        ),
        ("content/other.md", "---\nTemplate: filter\n---\n"),
    ]);
    for (url, file) in [
        ("/deep", "content/deep.md"),
        ("/nowhere", "content/404.md"),
        ("/other?id=deep", "content/deep.md"),
    ] {
        let page = get(&site, url);
        let error = page.error.unwrap_or_default();
        assert_eq!(page.status, 500, "{url}");
        assert!(
            error.contains(&format!("{file}:1: ")) && error.contains("100 levels"),
            "{url}: {error}"
        );
    }
    for url in ["/large", "/other?id=large"] {
        let page = get(&site, url);
        assert_eq!(page.status, 200, "{url}: {:?}", page.error);
        assert_eq!(page.body.matches("<td>").count(), 100_000);
    }
}

/// The last resort, if something takes longer than it counts for.
#[test]
fn a_page_which_takes_too_long_is_stopped() {
    let root = folder(&[
        (
            "themes/default/slow.twig",
            "\n{% for i in 1..99999 %}{% if 'a'|upper == 'b' %}{% endif %}{% endfor %}",
        ),
        ("content/slow.md", "---\nTemplate: slow\n---\n"),
    ]);
    let mut site = Site::load(root.path()).unwrap();
    assert_eq!(site.theme.time_limit, Duration::from_secs(10));
    assert_eq!(get(&site, "/slow").status, 200);
    site.theme.time_limit = Duration::from_millis(5);
    let page = get(&site, "/slow");
    assert_eq!(page.status, 500);
    let error = page.error.unwrap();
    assert!(
        error.starts_with("themes/default/slow.twig:2: this page took too long"),
        "{error}"
    );
    // The time starts again for each page.
    site.theme.time_limit = Duration::from_secs(5);
    assert_eq!(get(&site, "/slow").status, 200);
}

/// What a real blog may ask for.
#[test]
fn large_blogs_work() {
    let mut files = vec![(
        "themes/default/index.twig".to_owned(),
        "{% for page in pages|sort_by(['meta', 'date'])|reverse if page.id != 'index' %}\
         <li><a href=\"{{ page.url }}\">{{ page.title }}</a> {{ page.date|date('j F Y') }} \
         {{ page.description|striptags|slice(0, 100) }}</li>{% endfor %}"
            .to_owned(),
    )];
    files.push((
        "themes/default/full.twig".to_owned(),
        "{% for page in pages|slice(0, 100) %}<article>{{ page.id|content }}</article>{% endfor %}"
            .to_owned(),
    ));
    files.push((
        "content/index.md".to_owned(),
        "---\nTitle: Home\n---\n".to_owned(),
    ));
    files.push((
        "content/full.md".to_owned(),
        "---\nTemplate: full\n---\n".to_owned(),
    ));
    let text = "Some *text* with a [link](%base_url%?a), and `code`.\n\n".repeat(220);
    assert!(text.len() > 12 * 1024 - 1024);
    // Many more pages which are full of links.
    let links = "Some *text* with a [link](%base_url%?a), and `code`.\n\n".repeat(190);
    let mut many: Vec<(String, String)> = (0..2000)
        .map(|i| (format!("content/p{i}.md"), links.clone()))
        .collect();
    many.push((
        "themes/default/index.twig".to_owned(),
        "{% for page in pages %}<article>{{ page.id|content }}</article>{% endfor %}".to_owned(),
    ));
    let many: Vec<(&str, &str)> = many.iter().map(|(a, b)| (&**a, &**b)).collect();
    let start = Instant::now();
    let page = get(&site(&many), "/");
    assert_eq!(page.status, 200, "{:?}", page.error);
    assert_eq!(page.body.matches("<article>").count(), 2001);
    println!("{:?} 2,000 pages of links, with loading", start.elapsed());

    for i in 0..1000 {
        let (month, day) = (i % 12 + 1, i % 28 + 1);
        let page = format!(
            "---\nTitle: Post {i}\nDate: 2020-{month:02}-{day:02}\nDescription: About {i}\n---\n{text}"
        );
        files.push((format!("content/blog/p{i}.md"), page));
    }
    let files: Vec<(&str, &str)> = files.iter().map(|(a, b)| (&**a, &**b)).collect();
    let site = site(&files);
    for (url, tag, count) in [("/", "<li>", 1001), ("/full", "<article>", 100)] {
        let start = Instant::now();
        let page = get(&site, url);
        assert_eq!(page.status, 200, "{:?}", page.error);
        assert_eq!(page.body.matches(tag).count(), count);
        println!("{:?} {url}", start.elapsed());
    }
}
