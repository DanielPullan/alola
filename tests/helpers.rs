//! Twig's filters, functions and tests, and Pico's. The wanted output is
//! worked out from the source of both, and from what is known of PHP 8.

mod support;

use support::{check, render, render_at, small_site};

/// Text that `set` captured, which is an object to PHP.
const SAFE: &str = "{% set s %}5{% endset %}";

#[test]
fn every_name_is_there() {
    let theme = alola::theme::ThemeEnv::from_sources(&[], true).unwrap();
    assert_eq!(theme.missing_names(), []);
}

#[test]
fn missing_and_null_values() {
    check(&[
        (
            "[{{ n|upper }}{{ n|lower }}{{ n|title }}{{ n|capitalize }}{{ n|striptags }}{{ n|trim }}]",
            "[]",
        ),
        (
            "[{{ n|e }}{{ n|raw }}{{ n|nl2br }}{{ n|spaceless }}{{ n|url_encode }}{{ n|url }}]",
            "[]",
        ),
        (
            "[{{ n|first }}{{ n|last }}{{ n|join(',') }}{{ n|reverse }}{{ n|slice(1) }}{{ n|markdown }}]",
            "[]",
        ),
        (
            "{{ n|abs }}{{ n|round }}{{ n|number_format }}{{ n|length }}{{ n|number_format(2) }}",
            "00000.00",
        ),
        (
            "{{ n|json_encode }}{{ n|keys|json_encode }}{{ n|split(',')|json_encode }}",
            "null[][&quot;&quot;]",
        ),
        (
            "{{ n|default('d') }}{{ n|link }}[{{ n|content }}]{{ n|replace({a: 'b'}) }}",
            "dhttp://x/[]",
        ),
        (
            "{{ n b-and 3 }}{{ n b-or 3 }}{{ n b-xor 3 }}{{ n + 1 }}{{ n ~ 'a' }}",
            "0331a",
        ),
        ("{{ n|batch(2) }}", "!only works with lists and maps"),
        ("{{ n|map('a') }}", "!only works with lists and maps"),
        ("{{ n|merge([]) }}", "!only works with lists and maps"),
        ("{{ [1]|merge(n) }}", "!only works with lists and maps"),
        ("{{ n|sort }}", "!only works with lists and maps"),
        ("{{ n|sort_by('a') }}", "!only works with lists and maps"),
        ("{{ 'a'|replace(n) }}", "!only works with lists and maps"),
    ]);
}

#[test]
fn printing() {
    check(&[
        ("{{ t }}|{{ f }}|{{ n }}", "1||"),
        (
            "{{ 1.0 }} {{ 2.50 }} {{ 0.1 + 0.2 }} {{ 1 / 3 }} {{ '1e30' + 0 }}",
            "1 2.5 0.3 0.33333333333333 1.0E+30",
        ),
        ("{{ html ~ \"&'/\" ~ '\"' }}", "&lt;b&gt;&amp;&#039;/&quot;"),
        (
            "{{ list }}|{{ list|e }}|{{ list|raw }}",
            "Array|Array|Array",
        ),
        ("{{ pages }}", "Array"),
        ("{{ current_page }}", "Array"),
        ("{{ list ~ 'a' }}", "Arraya"),
        ("{{ [[1], 2]|join(',') }}", "Array,2"),
        ("{{ list|upper }}", "!can't be used as text"),
    ]);
}

#[test]
fn sums() {
    check(&[
        (
            "{{ 7 / 2 }} {{ 6 / 2 }} {{ -7 // 2 }} {{ 7.5 // 2 }}",
            "3.5 3 -4 3",
        ),
        (
            "{{ 7 % -3 }} {{ -7 % 3 }} {{ 7.9 % 3.9 }} {{ 5 % -1 }}",
            "1 -1 1 0",
        ),
        (
            "{{ 2 ** -1 }} {{ 2 ** 0.5 }} {{ 2 ** 63 }}",
            "0.5 1.4142135623731 9.2233720368548E+18",
        ),
        ("{{ 9223372036854775807 + 1 }}", "9.2233720368548E+18"),
        (
            "{{ '3' * ' 4 ' }} {{ '1.5' + t }} {{ '1e2' + 0 }}",
            "12 2.5 100",
        ),
        ("{{ 'inf' + 1 }}", "!\"inf\" is not a number"),
        ("{{ '5 apples' + 1 }}", "!is not a number"),
        ("{{ '' + 1 }}", "!is not a number"),
        ("{{ list + 1 }}", "!is not a number"),
        ("{{ 1 / 0 }}", "!division by zero"),
        ("{{ 1 // 0 }}", "!division by zero"),
        ("{{ 1 % 0 }}", "!division by zero"),
        ("{{ 1 is divisible by(0) }}", "!division by zero"),
        ("{{ -5|abs }}{{ (-5)|abs }}{{ '-2.5'|abs }}", "-552.5"),
        ("{{ 'x'|abs }}", "!is not a number"),
        (
            "{{ 6 b-and 3 }}{{ 6 b-or 3 }}{{ 6 b-xor 3 }}{{ '6' b-and 3.9 }}",
            "2752",
        ),
    ]);
}

#[test]
fn rounding() {
    check(&[
        // Halves of the shortest decimal text.
        (
            "{{ 1.005|round(2) }} {{ 8.575|number_format(2) }} {{ (17.15 * 0.5)|number_format(2) }}",
            "1.01 8.58 8.58",
        ),
        (
            "{{ 2.5|round }} {{ (-2.5)|round }} {{ 1.4|round }} {{ 1234.5|round(-2) }} {{ 50|round(-2) }} {{ 49|round(-2) }}",
            "3 -3 1 1200 100 0",
        ),
        (
            "{{ 9.995|round(2) }} {{ 0.05|round(1) }} {{ 0.04|round(1) }} {{ 0.005|round(1) }}",
            "10 0.1 0 0",
        ),
        (
            "{{ 1.21|round(1, 'ceil') }} {{ 1.29|round(1, 'floor') }} {{ 1.1|round(method='ceil') }} {{ 1234|round(-2, 'ceil') }}",
            "1.3 1.2 2 1300",
        ),
        ("{{ '1.5'|round }}", "2"),
        ("{{ 'a'|round }}", "!is not a number"),
        ("{{ 1|round(1, 'up') }}", "!only knows"),
        (
            "{{ 1234567.891|number_format }} {{ 1234567.891|number_format(2) }} {{ 1234567.891|number_format(2, ',', '.') }}",
            "1,234,568 1,234,567.89 1.234.567,89",
        ),
        (
            "{{ 1234.5|number_format(1, thousandSep='') }} {{ 1234.5|number_format(n, n, n) }} {{ 999|number_format }}",
            "1234.5 1,235 999",
        ),
        (
            "{{ (-0.4)|number_format }} {{ (-0.5)|number_format }} {{ (-1234)|number_format(1) }}",
            "0 -1 -1,234.0",
        ),
        (
            "{{ '12abc'|number_format }} {{ 'abc'|number_format(1) }} {{ ' 1.5e1x'|number_format }}",
            "12 0.0 15",
        ),
        ("{{ '1e15'|number_format }}", "1,000,000,000,000,000"),
        ("{{ list|number_format }}", "!not a number"),
        ("{{ 1|number_format(-1) }}", "!from 0 to 100"),
    ]);
}

#[test]
fn captured_text_as_a_number_is_an_error() {
    for code in [
        "s + 1",
        "s|abs",
        "s|round",
        "s|number_format",
        "s b-and 1",
        "1 b-or s",
        "1 b-xor s",
        "1|round(s)",
        "1|round(s, 'ceil')",
        "1|number_format(s)",
        "range(1, s)|length",
        "range(s, 9)|length",
        "range(1, 9, s)|length",
        "cycle([1], s)",
        "'abc'|slice(s)",
        "'abc'|slice(0, s)",
        "[1]|batch(s)|length",
        "max(s, 1)",
        "min(1, s)",
        "1 in [s]",
        "url_param('a', s)",
    ] {
        let got = render(&format!("{SAFE}{{{{ {code} }}}}"));
        assert!(got.contains("write `(a ~ '')`"), "{code} gave {got}");
    }
}

#[test]
fn comparing() {
    check(&[
        (
            "{{ 0 == 'a' ? 1 }}{{ '1' == '01' ? 2 }}{{ '10' == '1e1' ? 3 }}{{ 100 == '1e2' ? 4 }}",
            "234",
        ),
        (
            "{{ n == '' ? 1 }}{{ n == f ? 2 }}{{ n == 0 ? 3 }}{{ n == '0' ? 4 }}{{ n == [] ? 5 }}",
            "1235",
        ),
        (
            "{{ t == 'a' ? 1 }}{{ f == '0' ? 2 }}{{ f == [] ? 3 }}{{ t == [0] ? 4 }}",
            "1234",
        ),
        (
            "{{ 'abc' < 'abd' ? 1 }}{{ '10' < '9' ? 2 }}{{ '10' < '9a' ? 3 }}{{ 10 < '9a' ? 4 }}",
            "134",
        ),
        (
            "{{ 2 < 'inf' ? 1 }}{{ ' 5' == '5 ' ? 2 }}{{ 1.0 == 1 ? 3 }}{{ 'B' < 'a' ? 4 }}",
            "1234",
        ),
        // Lists of the same size go by their items.
        (
            "{{ [1, 2] < [1, 3] ? 1 }}{{ [2] < [1, 1] ? 2 }}{{ [1, 2] == ['1', 2.0] ? 3 }}{{ [1] == [1, 2] ? 4 }}",
            "123",
        ),
        (
            "{{ {a: 1} == {b: 1} ? 1 }}{{ {a: 1, b: 2} == {b: 2, a: 1} ? 2 }}{{ {a: 1} < {b: 1} ? 3 }}{{ {a: 1} >= {b: 1} ? 4 }}",
            "2",
        ),
        (
            "{{ [] > 'z' ? 1 }}{{ [] == 'z' ? 2 }}{{ 5 < [] ? 3 }}",
            "13",
        ),
        (
            "{{ 1 != 2 ? 1 }}{{ 2 >= 2 ? 2 }}{{ 2 <= 1 ? 3 }}{{ 3 > 2 ? 4 }}",
            "124",
        ),
        (
            "{{ pages['sub/page'] == pages['sub/page'] ? 1 }}{{ pages['sub/page'] == current_page ? 2 }}{{ current_page != pages['2020'] ? 3 }}",
            "13",
        ),
        (
            "{{ pages['sub/page'] < current_page ? 1 }}",
            "!pages can't be put in order",
        ),
        // Safe text goes by its text, unless a boolean or null is there.
        (
            "{% set s %}0{% endset %}{{ s == '0' ? 1 }}{{ s == t ? 2 }}{{ s == n ? 3 }}{{ s == '0.0' ? 4 }}",
            "124",
        ),
        (
            "{{ content == t ? 1 }}{{ content == '<p>Welcome</p>' ? 2 }}",
            "12",
        ),
    ]);
}

#[test]
fn being_in() {
    check(&[
        (
            "{{ 1 in ['1'] ? 1 }}{{ 'a' in {x: 'a'} ? 2 }}{{ 'x' in {x: 'a'} ? 3 }}{{ 0 in ['a'] ? 4 }}",
            "12",
        ),
        (
            "{{ '' in 'abc' ? 1 }}{{ 'b' in 'abc' ? 2 }}{{ 1 in 'a1' ? 3 }}{{ n in 'abc' ? 4 }}{{ 'a' in n ? 5 }}{{ 1 in 12 ? 6 }}",
            "123",
        ),
        (
            "{% set s %}b{% endset %}{{ s in 'abc' ? 1 }}{{ s in ['b'] ? 2 }}{{ 'b' in s ? 3 }}{{ s in [t] ? 4 }}",
            "1234",
        ),
        // In a list, safe text counts as its text.
        (
            "{% set s %}5{% endset %}{{ s in [1] ? 1 }}{{ s in [5] ? 2 }}",
            "2",
        ),
        (
            "{{ current_page in pages ? 1 }}{{ pages['2020'] in [current_page] ? 2 }}",
            "1",
        ),
    ]);
}

#[test]
fn ranges() {
    check(&[
        (
            "{{ range(1, 3)|join }} {{ range(3, 1)|join }} {{ range(0, 10, 5)|join('-') }} {{ range(10, 0, -5)|join('-') }}",
            "123 321 0-5-10 10-5-0",
        ),
        (
            "{{ range('a', 'e')|join }} {{ range('e', 'a', 2)|join }} {{ range('1', '3')|join }}",
            "abcde eca 123",
        ),
        (
            "{{ range(0, 1, 0.25)|join(' ') }} {{ range(1, 1)|join }} {{ range(1, 0, 0.5)|join(' ') }}",
            "0 0.25 0.5 0.75 1 1 1 0.5 0",
        ),
        ("{{ range(n, 2)|join }}", "012"),
        ("{{ range(0, 9, 0)|join }}", "!can't be 0"),
        (
            "{{ range(1, 2, 5)|join }}",
            "!the step of `range` is larger than the range; use a smaller step, or write `[1]` for only the first value",
        ),
        ("{{ range(0.5, 1, 3)|join }}", "!or write `[0.5]`"),
        ("{{ range('a', 'c', 9)|join }}", "!or write `['a']`"),
        ("{{ range(0, 99999999999)|length }}", "!over the limit"),
        ("{{ range(1, 'a')|length }}", "!not a number"),
        ("{% for i in n..2 %}{{ i }}{% endfor %}", "012"),
    ]);
}

#[test]
fn getting() {
    check(&[
        (
            "{{ list['1'] }}{{ list[1.9] }}{{ list[t] }}{{ list[f] }}{{ list['x'] }}{{ list[-1] }}{{ list[9] }}",
            "bbba",
        ),
        (
            "{% set k = 'k1' %}{{ map[k] }}{{ {(n): 'e'}[''] }}{{ {1: 'a'}['1'] }}{{ {'1': 'b'}[1] }}{{ {(2.7): 'c'}[2] }}",
            "v1eabc",
        ),
        (
            "{% set i = 0 %}{{ word[i] }}{{ zero.x }}{{ n.x.y }}{{ map.x is defined ? 1 }}{{ map.k1 is defined ? 2 }}",
            "2",
        ),
        ("{% set k = [] %}{{ map[k] }}", "!can't be a key"),
        ("{% set k %}k1{% endset %}{{ map[k] }}", "!can't be a key"),
        (
            "{{ cycle(['a', 'b'], 3) }}{{ cycle('x', 1) }}[{{ cycle(['a', 'b'], -1) }}]",
            "bx[]",
        ),
        ("{{ cycle([], 1) }}", "!at least one value"),
        (
            "{{ max(1, '3', 2) }}{{ min([3, 1, 2]) }}{{ max('a', 5) }}{{ max([1, 2], [1, 3])|join }}{{ max({a: 4}) }}",
            "31a134",
        ),
        (
            "{{ max(1, '1') is same as(1) ? 1 }}{{ min('1', 1) is same as('1') ? 2 }}",
            "12",
        ),
        ("{{ max(5) }}", "!several values"),
        ("{{ max([]) }}", "!at least one value"),
    ]);
}

#[test]
fn letters() {
    check(&[
        (
            "{{ 'hELLO wORLD'|capitalize }}|{{ 'éCOLE'|capitalize }}|{{ 'ÀB'|lower }}|{{ 'straße é'|upper }}",
            "Hello world|École|àb|STRASSE É",
        ),
        (
            "{{ \"it's a o'neil-SMITH 3d école\"|title|raw }}",
            "It's A O'neil-Smith 3D École",
        ),
        ("{{ \"a\\nb\\r\\nc\"|nl2br }}", "a<br />\nb<br />\r\nc"),
        (
            "{{ '<a>b'|escape|upper }}{{ 5|escape + 1 }}{{ '<'|e('html') }}",
            "&amp;LT;A&amp;GT;B6&lt;",
        ),
        (
            "{{ 'abcabc'|replace({a: 'b', b: 'c', abc: 'X', '': 'no'}) }}{{ 'aab'|replace({a: 'b', b: 1}) }}",
            "XXbb1",
        ),
        (
            "{{ 'a1'|replace({1: 'é'}) }}{{ 'àè'|replace({'è': 'e'}) }}",
            "aéàe",
        ),
        (
            "{{ ' <a>  <b> x </b>\n<i> '|spaceless|e }}",
            "&lt;a&gt;&lt;b&gt; x &lt;/b&gt;&lt;i&gt;",
        ),
        (
            "{{ 'a<b>b</b>c<!-- > x -->d<br/>e'|striptags }}|{{ '1 < 2 > 1'|striptags }}|{{ '<a title=\">\">x</a'|striptags }}|{{ 'a <b'|striptags }}",
            "abcde|1 &lt; 2 &gt; 1|x|a ",
        ),
        (
            "{{ 'a<?php echo \"?>\"; ?>b'|striptags }}|{{ 'a<? f(1) ?>b<? c'|striptags }}|{{ 'a<?= ( ?>b'|striptags }}|{{ 'a<?xml v=\"1\"?>b'|striptags }}",
            "ab|ab|a|ab",
        ),
        (
            "{{ ' x '|trim }}|{{ 'xxaxx'|trim('x') }}|{{ 'abcXcba'|trim('a..c') }}|{{ ' x '|trim(side='left') }}|{{ ' x '|trim(n, 'right') }}|{{ '..a..'|trim('.') }}",
            "x|a|X|x | x|a",
        ),
        ("{{ 'a'|trim('a', 'up') }}", "!the side of `trim`"),
        ("{{ 'a'|trim('a', n) }}", "!the side of `trim`"),
        (
            "{{ 'a b/ü~+'|url_encode }}|{{ {a: 1, b: 'x y', c: [1, t, n], d: {e: f}}|url_encode|raw }}",
            "a%20b%2F%C3%BC~%2B|a=1&b=x%20y&c%5B0%5D=1&c%5B1%5D=1&d%5Be%5D=0",
        ),
        (
            "{{ 'abc'|first }}{{ 'éb'|first }}{{ 'abé'|last }}{{ ''|first }}{{ 123|last }}",
            "aéé3",
        ),
        (
            "{{ 'aéc'|reverse }}{{ 12|reverse }}{{ 'héllo'|length }}{{ 1234|length }}{{ t|length }}{{ f|length }}",
            "céa215410",
        ),
        (
            "{{ 'abcdef'|slice(1, 2) }}|{{ 'abcdef'|slice(-2) }}|{{ 'abcdef'|slice(1, -1) }}|{{ 'abc'|slice(5) }}|{{ 'abc'|slice(-9, 1) }}|{{ 'abcd'[1:2] }}",
            "bc|ef|bcde||a|bc",
        ),
    ]);
}

#[test]
fn splitting_and_joining() {
    check(&[
        (
            "{{ 'a,b,c'|split(',')|join('|') }} {{ 'a,b,c'|split(',', 2)|join('|') }} {{ 'a,b,c'|split(',', -1)|join('|') }} {{ 'a,b'|split(',', 0)|join('|') }}",
            "a|b|c a|b,c a|b a,b",
        ),
        (
            "{{ 'aéc'|split('')|join('|') }} {{ 'abcde'|split('', 2)|join('|') }} {{ 'ab'|split('', 5)|join('|') }} {{ ''|split('')|length }} {{ 'a'|split(',', -1)|length }}",
            "a|é|c ab|cd|e ab 1 0",
        ),
        (
            "{{ list|join }} {{ list|join(', ') }} {{ list|join(', ', ' and ') }} {{ list|join(', ', ', ') }} {{ [1, t, n, 2.0]|join('-') }}",
            "abc a, b, c a, b and c a, b, c 1-1--2",
        ),
        (
            "{{ 5|join(',') }}{{ 'x'|join(',') }}{{ []|join(',') }}{{ map|join('/') }}",
            "5xv1/v2",
        ),
        ("{{ [[1]]|join }}", "Array"),
        // The only item comes back as it was.
        (
            "{% set s %}<i>{% endset %}{{ [s]|join(',', ' and ') }}{{ [s]|join(',') }}",
            "<i>&lt;i&gt;",
        ),
        ("{% set s %}a{% endset %}{{ [s, s]|join(',') }}", "a,a"),
    ]);
}

#[test]
fn lists_and_maps() {
    check(&[
        (
            "{{ [5, 6, 7]|batch(2)|json_encode|raw }}",
            "[[5,6],{\"2\":7}]",
        ),
        (
            "{{ [5, 6, 7]|batch(2, 'x')|json_encode|raw }}{{ [5, 6, 7]|batch(1.5, 0, false)|json_encode|raw }}",
            "[[5,6],{\"2\":7,\"3\":\"x\"}][[5,6],[7,0]]",
        ),
        (
            "{{ {a: 1}|batch(2, 0)|json_encode|raw }}{{ []|batch(3, 'x')|json_encode }}{{ [5]|batch(9)|json_encode }}",
            "[{\"a\":1,\"0\":0}][][[5]]",
        ),
        ("{{ [1]|batch(0)|length }}", "!at least 1"),
        ("{{ [1]|batch(999999999, 'x')|length }}", "!over the limit"),
        (
            "{{ list|first }}{{ list|last }}{{ map|first }}{{ map|last }}{{ [[]|first]|json_encode }}",
            "acv1v2[false]",
        ),
        (
            "{{ map|keys|join }}{{ list|keys|join }}{{ 'x'|keys|length }}{{ pages|keys|first }}",
            "k1k20120index",
        ),
        (
            "{{ list|length }}{{ map|length }}{{ pages|length }}{{ []|length }}{{ (1..4)|length }}",
            "32504",
        ),
        (
            "{{ [1, 2]|merge([3])|json_encode }}{{ {a: 1, 5: 2}|merge({a: 3, 5: 4})|json_encode|raw }}{{ {}|merge([])|json_encode }}",
            "[1,2,3]{\"a\":3,\"0\":2,\"1\":4}[]",
        ),
        (
            "{{ [1, 2]|reverse|json_encode }}{{ [1, 2]|reverse(true)|json_encode|raw }}{{ {a: 1, 7: 2}|reverse|json_encode|raw }}",
            "[2,1]{\"1\":2,\"0\":1}{\"0\":2,\"a\":1}",
        ),
        (
            "{{ [1, 2, 3]|slice(1)|json_encode }}{{ [1, 2, 3]|slice(1, 1, true)|json_encode|raw }}{{ [1, 2, 3][-2:1]|json_encode }}{{ {a: 1, 9: 2, b: 3}|slice(1)|json_encode|raw }}{{ [1]|slice(5)|json_encode }}{{ [1, 2, 3]|slice(0, -1)|json_encode }}",
            "[2,3]{\"1\":2}[2]{\"0\":2,\"b\":3}[][1,2]",
        ),
        (
            "{{ [3, 1, 2]|sort|join }}{{ [3, 1]|sort|json_encode|raw }}{{ ['b', 'a', 'B']|sort|join }}{{ ['10', 9, '1e1']|sort|join(' ') }}",
            "123{\"1\":1,\"0\":3}Bab9 10 1e1",
        ),
        ("{% set s %}b{% endset %}{{ [s, 'a']|sort|join }}", "ab"),
        // '10' < '1a' and '1a' < '2', but '2' < '10'.
        ("{{ ['10', '1a', '2']|sort|join }}", "!no single order"),
        ("{{ [10, '1a', 2]|sort|join }}", "!no single order"),
        ("{{ ['2', '10', '1a', 'z']|sort|join }}", "!no single order"),
        ("{{ ['a', t, 1]|sort|length }}", "!no single order"),
        ("{{ [{a: 1}, {b: 1}]|sort|length }}", "!no single order"),
        // These are mixed and do have one.
        (
            "{{ ['abc', 10, 'b', 9, '1']|sort|join(' ') }}",
            "1 9 10 abc b",
        ),
        (
            "{{ [t, n, f, '', 5]|sort|json_encode|raw }}",
            "{\"1\":null,\"2\":false,\"3\":\"\",\"0\":true,\"4\":5}",
        ),
        (
            "{{ [[2], [1, 1], [1]]|sort|json_encode|raw }}",
            "{\"2\":[1],\"0\":[2],\"1\":[1,1]}",
        ),
        ("{{ (1..2500)|merge(['x', 'y'])|sort|last }}", "y"),
        (
            "{{ n|default('a') }}{{ ''|default('b') }}{{ []|default('c') }}{{ f|default('d') }}{{ 0|default('e') }}{{ '0'|default('g') }}[{{ n|default }}]",
            "abcd00[]",
        ),
    ]);
}

#[test]
fn mapping_and_sorting_by_a_key() {
    const ROWS: &str =
        "{% set rows = [{r: 2, n: 'a'}, {n: 'b'}, {r: 1, n: 'c'}, {r: n, n: 'd'}] %}";
    let rows: Vec<(String, &str)> = [
        ("{{ rows|map('n')|join }}", "abcd"),
        ("{{ {x: {a: {b: 1}}}|map(['a', 'b'])|json_encode|raw }}", "{\"x\":1}"),
        // A row without the key stays whole, and so do all for a false key.
        ("{{ rows|map('r')|json_encode|raw }}", "[2,{\"n\":\"b\"},1,{\"r\":null,\"n\":\"d\"}]"),
        ("{{ rows|map(0)|first.n }}{{ [[7]]|map(0)|json_encode }}{{ [[7]]|map('0')|json_encode }}{{ [[7, 8]]|map(1)|json_encode }}", "a[[7]][[7]][8]"),
        ("{{ rows|sort_by('r')|map('n')|join }}", "cabd"),
        ("{{ rows|sort_by('r', 'top')|map('n')|join }}", "bdca"),
        ("{{ rows|sort_by('r', 'remove')|map('n')|join }}", "ca"),
        ("{{ [{n: 'x'}]|sort_by('r', 'remove')|map('n')|join }}", "x"),
        ("{{ rows|sort_by(0)|map('n')|join }}{{ rows|sort_by('')|map('n')|join }}", "abcdabcd"),
        ("{{ rows|sort_by('r')|keys|join }}", "2013"),
        ("{{ [{r: 1, n: 'a'}, {r: 1.0, n: 'b'}, {r: '1', n: 'c'}]|sort_by('r')|map('n')|join }}", "abc"),
        ("{{ rows|sort_by('r', 'up') }}", "!only knows the fallbacks"),
        ("{{ rows|sort_by('r', n) }}", "!only knows the fallbacks"),
        ("{{ [{r: 2, n: 'a'}, {n: 'b'}, {r: 3, n: 'c'}]|sort_by('r', 'keep')|map('n')|join }}", "abc"),
        ("{{ [{n: 'a'}, {r: 3, n: 'b'}, {n: 'c'}, {n: 'd'}]|sort_by('r', 'keep')|map('n')|join }}", "abcd"),
        // A before N, N before C, and C before A.
        ("{{ [{n: 'A', r: 3}, {n: 'N'}, {n: 'C', r: 1}, {n: 'D', r: 0}]|sort_by('r', 'keep')|length }}", "!use the fallback \"bottom\", \"top\" or \"remove\""),
        ("{{ [{n: 'A', r: 3}, {n: 'N'}, {n: 'C', r: 1}, {n: 'D', r: 0}]|sort_by('r')|map('n')|join }}", "DCAN"),
        ("{{ [{r: '10'}, {r: '1a'}, {r: '2'}]|sort_by('r')|length }}", "!no single order"),
    ]
    .iter()
    .map(|(source, wanted)| (format!("{ROWS}{source}"), *wanted))
    .collect();
    let rows: Vec<(&str, &str)> = rows.iter().map(|(s, w)| (s.as_str(), *w)).collect();
    check(&rows);
}

#[test]
fn json() {
    check(&[
        (
            "{{ [1, 3.0, 0.1, t, n, 'é/\"\\\\', '🐍', \"\\n\\t\"]|json_encode|raw }}",
            "[1,3,0.1,true,null,\"\\u00e9\\/\\\"\\\\\",\"\\ud83d\\udc0d\",\"\\n\\t\"]",
        ),
        (
            "{{ {a: {b: []}}|json_encode|raw }}{{ {1: 'x'}|json_encode|raw }}{{ {0: 'x'}|json_encode|raw }}",
            "{\"a\":{\"b\":[]}}{\"1\":\"x\"}[\"x\"]",
        ),
        (
            "{{ (0.1 + 0.2)|json_encode }} {{ ('1e25' + 0)|json_encode }} {{ 0.00001|json_encode }} {{ 1.5e-7|json_encode }} {{ 0.0001|json_encode }}",
            "0.30000000000000004 1.0e+25 1.0e-5 1.5e-7 0.0001",
        ),
        (
            "{% set s %}<i>{% endset %}{{ {a: [s]}|json_encode|raw }}{{ content|json_encode|raw }}",
            "{\"a\":[\"<i>\"]}\"<p>Welcome<\\/p>\"",
        ),
        (
            "{{ meta|json_encode|raw|slice(0, 15) }}",
            "{&quot;title&quot;:&quot;Home&quot;",
        ),
        (
            "{{ pages|json_encode }}",
            "!a page can't be written out whole",
        ),
        (
            "{{ current_page|url_encode }}",
            "!a page can't be written out whole",
        ),
    ]);
}

#[test]
fn tests_of_values() {
    check(&[
        (
            "{{ n is null ? 1 }}{{ x is null ? 2 }}{{ '' is null ? 3 }}{{ 0 is none ? 4 }}",
            "12",
        ),
        (
            "{{ '' is empty ? 1 }}{{ f is empty ? 2 }}{{ n is empty ? 3 }}{{ [] is empty ? 4 }}{{ 0 is empty ? 5 }}{{ '0' is empty ? 6 }}{{ x is empty ? 7 }}",
            "12347",
        ),
        (
            "{{ list is iterable ? 1 }}{{ pages is iterable ? 2 }}{{ 'a' is iterable ? 3 }}{{ n is iterable ? 4 }}{{ map is iterable ? 5 }}",
            "125",
        ),
        (
            "{{ 2.9 is even ? 1 }}{{ '3' is odd ? 2 }}{{ -2 is even ? 3 }}{{ 9 is divisible by(3) ? 4 }}{{ 9.5 is divisible by('4') ? 5 }}",
            "1234",
        ),
        ("{{ 'a' is odd }}", "!is not a number"),
        (
            "{{ 1 is same as(1.0) ? 1 }}{{ 1 is same as(1) ? 2 }}{{ n is same as(f) ? 3 }}{{ [1, 'a'] is same as([1, 'a']) ? 4 }}{{ {a: 1, b: 2} is same as({b: 2, a: 1}) ? 5 }}",
            "24",
        ),
        (
            "{{ current_page is same as(pages.index) ? 1 }}{{ current_page is same as(pages['2020']) ? 2 }}",
            "1",
        ),
        (
            "{% set a %}x{% endset %}{% set b %}y{% endset %}{{ a is same as(b) ? 1 }}{{ a is same as('x') ? 2 }}",
            "",
        ),
        (
            "{% set a %}x{% endset %}{{ a is same as(a) }}",
            "!same object",
        ),
        (
            "{{ 'ab' starts with 'a' ? 1 }}{{ 'ab' ends with '' ? 2 }}{{ 12 starts with 1 ? 3 }}{{ 'a' starts with n ? 4 }}",
            "12",
        ),
        ("{% set a %}xy{% endset %}{{ a starts with 'x' ? 1 }}", ""),
    ]);
}

#[test]
fn dates() {
    check(&[
        (
            "{{ 0|date }}|{{ '86400'|date('Y-m-d') }}|{{ '-1'|date('H:i:s') }}|{{ 20200102|date('Y') }}",
            "January 1, 1970 00:00|1970-01-02|23:59:59|1970",
        ),
        (
            "{{ '2020-02-03 04:05:06'|date('d D j l N S w z W F m M n t L o Y y') }}",
            "03 Mon 3 Monday 1 rd 1 33 06 February 02 Feb 2 29 1 2020 2020 20",
        ),
        (
            "{{ '2020-02-03 14:05:06'|date('a A g G h H i s I O P p e T U') }}",
            "pm PM 2 14 02 14 05 06 0 +0000 +00:00 Z UTC UTC 1580738706",
        ),
        (
            "{{ '2020-02-03'|date('c') }} {{ '2020-02-03'|date('r') }}",
            "2020-02-03T00:00:00+00:00 Mon, 03 Feb 2020 00:00:00 +0000",
        ),
        ("{{ '2020-02-03'|date('\\\\Y\\\\\\\\Y é') }}", "Y\\2020 é"),
        (
            "{{ '2021-01-01'|date('o-W jS') }} {{ '2021-01-22'|date('jS') }} {{ '2021-01-11 00:30'|date('jS g A') }}",
            "2020-53 1st 22nd 11th 12 AM",
        ),
        (
            "{{ '2020-07-01 12:00'|date('H:i T I e', 'Europe/London') }} {{ '2020-07-01 12:00'|date('H:i P e', '+05:30') }} {{ '2020-07-01 12:00'|date('H:i T', 'EST') }}",
            "13:00 BST 1 Europe/London 17:30 +05:30 +05:30 07:00 EST",
        ),
        // `false` keeps the zone of the text.
        (
            "{{ '2020-07-01T12:00+02:00'|date('H:i P', false) }} {{ '2020-07-01T12:00+02:00'|date('H:i P') }} {{ '@0'|date('H:i e', false) }} {{ '2020-07-01 12:00 EDT'|date('H:i T I', false) }} {{ '2020-07-01'|date('e', false) }}",
            "12:00 +02:00 10:00 +00:00 00:00 +00:00 12:00 EDT 1 UTC",
        ),
        (
            "{{ n|date('Y') > 2024 ? 1 }}{{ ''|date('Y') > 2024 ? 2 }}{{ f|date('Y') > 2024 ? 3 }}{{ 'now'|date('Y') > 2024 ? 4 }}",
            "1234",
        ),
        ("{{ 'soon'|date }}", "!can't read the date"),
        // Those of `strtotime` that hang on the present.
        (
            "{{ 'tomorrow'|date('H:i') }} {{ '10:30'|date('H:i') }} {{ 1.5|date('H:i:s') }} {{ '7 July, 2016'|date('m-d H:i') }}",
            "00:00 10:30 01:05:00 07-07 20:16",
        ),
        ("{{ 0|date('Y', 'Mars') }}", "!unknown timezone"),
        ("{{ 0|date('Y', '') }}", "!unknown timezone"),
        ("{{ 0|date('u') }}", "!not supported"),
        (
            "{{ 0|date('Y B') }}",
            "!the date letter \"B\" is not supported",
        ),
        ("{{ 0|date('\\\\B') }}", "B"),
        // PHP goes on to the next such day.
        (
            "{{ 'Mon, 3 Feb 2020'|date('Y-m-d') }} {{ 'Saturday 1 February 2020'|date('d') }}",
            "2020-02-03 01",
        ),
        // The next such day.
        (
            "{{ 'Tue, 3 Feb 2020'|date('Y-m-d') }} {{ 'Sunday 2020-02-03'|date('Y-m-d') }} {{ '2020-02-03 +2 weeks'|date('Y-m-d') }}",
            "2020-02-04 2020-02-09 2020-02-17",
        ),
        ("{{ 0|date('T', '+01:00') }}", "!needs a zone with a name"),
    ]);
}

/// As PHP 7.4.33 gives them.
#[test]
fn names_of_zones() {
    for (zone, wanted) in [
        ("Etc/GMT+5", "19:00 -05:00 -05 Etc/GMT+5 0"),
        ("Etc/GMT-3", "03:00 +03:00 +03 Etc/GMT-3 0"),
        ("EST", "19:00 -05:00 EST EST 0"),
        // One hour less than after a time.
        ("bst", "00:00 +00:00 BST BST 0"),
        ("CEST", "01:00 +01:00 CEST CEST 0"),
        ("europe/berlin", "02:00 +02:00 CEST europe/berlin 1"),
        ("Europe/London", "01:00 +01:00 BST Europe/London 1"),
    ] {
        let template = format!("{{{{ 1467849600|date('H:i P T e I', '{zone}') }}}}");
        check(&[(&template, wanted)]);
    }
}

#[test]
fn dates_as_values() {
    check(&[
        ("{{ date() }}", "!write it with the `date` filter"),
        ("{{ date() ~ '' }}", "!write it with the `date` filter"),
        ("{{ date() + 1 }}", "!use its `timestamp`"),
        ("{{ [date()]|json_encode }}", "!`date` filter first"),
        ("{{ date() > '2020-01-02' ? 1 }}", "!another `date()`"),
        ("{{ date() in [1] ? 1 }}", "!another `date()`"),
        ("{{ date() is same as(date()) ? 1 }}", "!same object"),
        ("{{ {(date()): 1}|length }}", "!can't be a key"),
        ("{{ date('no date')|date }}", "!can't read the date"),
        ("{{ date(0, 'Mars')|date }}", "!unknown timezone"),
        ("{{ date([1])|date }}", "!can't be used as text"),
        ("{{ date().format }}", "!a date has no `format` here"),
        ("{{ date().getTimezone }}", "!a date has no `getTimezone`"),
        ("{{ date().timezone ?? 1 }}", "!a date has no `timezone`"),
        (
            "{{ attribute(date(), 'time' ~ 'zone') }}",
            "!a date has no `timezone` here",
        ),
    ]);
}

#[test]
fn kinds_of_escaping_that_are_not_there() {
    check(&[
        ("{{ 'a'|e(word) }}", "!no kind of escaping \"word\""),
        (
            "{{ 'a'|e(n) }}",
            "!these work: html, html_attr, js, css, url",
        ),
        ("{{ 'a'|e(list) }}", "!can't be used as text"),
    ]);
}

#[test]
fn random_errors() {
    check(&[
        ("{{ random([]) }}", "!empty list"),
        ("{{ random({}) }}", "!empty list"),
        ("{{ random(1, [2]) }}", "!must be a number"),
    ]);
}

/// Every value there can be comes up.
#[test]
fn random_gives_all_values() {
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..20 {
        let text = render("{% for i in 1..50 %}{{ random(-2) }},{{ random('xyz') }},{% endfor %}");
        seen.extend(text.split_terminator(',').map(str::to_owned));
    }
    assert_eq!(
        seen.into_iter().collect::<Vec<_>>(),
        ["-1", "-2", "0", "x", "y", "z"]
    );
}

#[test]
fn links() {
    check(&[
        (
            "{{ 'index'|link }} {{ 'sub/index'|link }} {{ 'sub/page'|link }} {{ ''|link }} {{ '0'|link }}",
            "http://x/ http://x/sub http://x/sub/page http://x/ http://x/",
        ),
        (
            "{{ 'my page/é'|link }} {{ 'xindex'|link }}",
            "http://x/my%20page/%C3%A9 http://x/xindex",
        ),
        (
            "{{ 'a'|link({b: 'c d', e: '~'})|raw }} {{ 'a'|link('q=1') }} {{ ''|link('q=1') }} {{ 'a'|link('') }} {{ 'a'|link({}) }}",
            "http://x/a?b=c+d&e=%7E http://x/a?q=1 http://x/?q=1 http://x/a http://x/a",
        ),
        (
            "{{ 'index'|link(dropIndex=false) }} {{ 'sub/index'|link(n, false) }}",
            "http://x/index http://x/sub/index",
        ),
        (
            "{% set s %}index{% endset %}{{ s|link }} {% set s %}sub/index{% endset %}{{ s|link }}",
            "http://x/index http://x/sub",
        ),
        ("{{ 'a'|link(5) }}", "!a map or text"),
        (
            "{{ '%base_url%/a %base_url%?b %theme_url% %assets_url% %themes_url% %plugins_url% %version%'|url }}",
            "http://x/a http://x/b http://x/themes/default http://x/assets http://x/themes http://x/plugins %version%",
        ),
    ]);
}

#[test]
fn page_contents() {
    check(&[
        ("{{ 'sub/page'|content }}", "<p><em>Hi</em> Page</p>"),
        (
            "{{ 2020|content }}{{ 'none'|content is null ? 1 }}",
            "<p>Year</p>1",
        ),
        (
            "{{ '**b** %meta.a% %version%'|markdown({a: 'x'}) }}",
            "<p><strong>b</strong> x 2.1.4</p>",
        ),
        (
            "{{ '*a*'|markdown(singleLine=true) }}{{ '*a*'|markdown|upper }}",
            "<em>a</em>&lt;P&gt;&lt;EM&gt;A&lt;/EM&gt;&lt;/P&gt;",
        ),
        ("{{ 'a'|markdown(n) }}", "!must be a map"),
        (
            "{{ content }}{{ content ? 1 }}{{ content|upper }}",
            "<p>Welcome</p>1&lt;P&gt;WELCOME&lt;/P&gt;",
        ),
        // Only the page being shown has it, and those asked for before.
        (
            "{{ current_page.content|raw }}{{ pages['2020'].content is defined ? 1 }}{{ '2020'|content }}{{ pages['2020'].content|raw }}",
            "<p>Welcome</p><p>Year</p><p>Year</p>",
        ),
    ]);
}

#[test]
fn pages_and_their_values() {
    check(&[
        (
            "{% for p in pages %}{{ p.id }} {% endfor %}",
            "index 2020 sub/index sub/page _meta ",
        ),
        (
            "{% for id, p in pages %}{{ id }}={{ p.title }} {% endfor %}",
            "index=Home 2020=Year sub/index=Sub sub/page=Page _meta= ",
        ),
        (
            "{{ pages['_meta'].meta.Logo }}{{ pages['2020'].id }}{{ pages[2020].id }}{{ pages.index.id }}{{ pages.none.meta.x }}",
            "l.png20202020index",
        ),
        (
            "{{ pages[2020].id is same as('2020') ? 1 }}{{ pages|keys|slice(1, 1)|first is same as(2020) ? 2 }}",
            "12",
        ),
        (
            "{% set p = pages['sub/page'] %}{{ p.url }} {{ p.title }} {{ p.meta.Rank }} [{{ p.description }}{{ p.author }}{{ p.time }}{{ p.date }}{{ p.date_formatted }}{{ p.hidden }}] {{ p.raw_content|length }}",
            "http://x/sub/page Page 1 [] 45",
        ),
        (
            "{{ pages['_meta'].hidden }}{{ pages['sub/page'].keys }}{{ current_page|keys|join(',') }}",
            "1id,url,title,description,author,time,date,date_formatted,hidden,raw_content,meta,content,previous_page,next_page,tree_node",
        ),
        (
            "{% for p in pages if not p.hidden %}{{ p.previous_page.id }}<{{ p.next_page.id }} {% endfor %}",
            "<2020 index<sub/index 2020<sub/page sub/index< ",
        ),
        (
            "{{ previous_page is null ? 1 }}{{ next_page.id }}{{ next_page.previous_page.next_page.id }}{{ pages._meta.previous_page is null ? 2 }}",
            "1202020202",
        ),
        (
            "{% for p in pages|sort_by(['meta', 'Rank'])|slice(0, 2) %}{{ p.id }} {% endfor %}",
            "sub/page sub/index ",
        ),
        (
            "{{ pages|sort_by(['meta','title'])|map('id')|join(',') }}",
            "_meta,index,sub/page,sub/index,2020",
        ),
        (
            "{% set node = pages.index.tree_node %}{{ node.id }}{{ node.page.id }}{{ node.children|keys|join(',') }} {{ node.children.sub.children['sub/page'].page.title }}{{ node.children[2020].children is defined ? 1 }}",
            "/index2020,sub,_meta Page",
        ),
    ]);
}

#[test]
fn pages_as_a_function() {
    let ids = |args: &str| {
        render(&format!(
            "{{% for p in pages({args}) %}}{{{{ p.id }}}} {{% endfor %}}"
        ))
    };
    for (args, wanted) in [
        ("", "2020 sub/index _meta "),
        ("depthOffset=-1", "index 2020 sub/index _meta "),
        ("'', n, 0, 0", "index 2020 sub/index sub/page _meta "),
        ("depth=n", "2020 sub/index sub/page _meta "),
        ("depth=1", "2020 sub/index sub/page _meta "),
        ("offset=2", "sub/page "),
        ("'', 0, -2, 2", "index 2020 sub/index sub/page _meta "),
        ("'sub'", "sub/page "),
        ("'sub/index'", "sub/page "),
        ("'sub', offset=0", "sub/index "),
        ("'sub/index', offset=-1", "index "),
        ("'sub/page', offset=-1", "sub/index "),
        ("'index'", "2020 sub/index _meta "),
        ("'none'", ""),
        ("'sub/none'", ""),
    ] {
        assert_eq!(ids(args), wanted, "pages({args})");
    }
    check(&[
        ("{{ pages(depth=-2)|length }}", "!negative depths"),
        (
            "{{ pages('sub')|keys|join }}{{ pages('sub')['sub/page'].title }}",
            "sub/pagePage",
        ),
    ]);
}

#[test]
fn url_parameters() {
    let query = "/?a=5&b=x%20y&c[]=1&d.e=<b>&neg=-0&oct=010&f=1.5&yes=ON&big=99999999999999999999&nul=&q=%22a%22%26&no=no&s=%20%207%20\
        &p1=a%3C?php%20f(1)%20%3E%20b?%3Ec&p2=a%3C?%20b&p3=a%3C?f(?%3Eb&p4=a%3C?xml%20x?%3Eb";
    let mut wrong = Vec::new();
    for (code, wanted) in [
        ("url_param('a')|json_encode", "false"),
        ("url_param('a', 'nonsense')|json_encode", "false"),
        ("url_param('a', 'callback')|json_encode", "false"),
        ("url_param('a', 1024)|json_encode", "false"),
        ("url_param('a', 'int')|json_encode", "5"),
        ("url_param('a', 257)|json_encode", "5"),
        ("url_param('s', 'int')|json_encode", "7"),
        ("url_param('b', 'int')|json_encode", "false"),
        ("url_param('b', 'int', 9)|json_encode", "9"),
        ("url_param('b', 'int', {default: 'd'})|json_encode", "\"d\""),
        ("url_param('none')|json_encode", "false"),
        ("url_param('none', '', 'd')|json_encode", "false"),
        ("url_param('none', 'callback', 'd')|json_encode", "false"),
        ("url_param('none', 1024, 'd')|json_encode", "false"),
        ("form_param('none', 'nonsense', 'd')|json_encode", "false"),
        ("url_param('none', 'nonsense', 4)|json_encode", "false"),
        ("url_param('none', 'int')|json_encode", "null"),
        ("url_param('none', 'int', 3)|json_encode", "3"),
        (
            "url_param('none', 'int', {min_range: 3})|json_encode",
            "null",
        ),
        ("url_param('c', 'int', 4)|json_encode", "4"),
        ("url_param('a', 'int', {min_range: 6})|json_encode", "false"),
        (
            "url_param('a', 'int', {min_range: 5, max_range: 5})|json_encode",
            "5",
        ),
        ("url_param('neg', 'int')|json_encode", "0"),
        ("url_param('oct', 'int')|json_encode", "false"),
        ("url_param('big', 'int')|json_encode", "false"),
        ("url_param('f', 'float')|json_encode", "1.5"),
        ("url_param('a', 'float')|json_encode", "5"),
        ("url_param('b', 'float')|json_encode", "false"),
        ("url_param('yes', 'bool')|json_encode", "true"),
        ("url_param('yes', 'boolean')|json_encode", "true"),
        ("url_param('nul', 'bool')|json_encode", "false"),
        ("url_param('no', 'bool', t)|json_encode", "true"),
        (
            "url_param('no', 'bool', t, 'null_on_failure')|json_encode",
            "false",
        ),
        (
            "url_param('b', 'bool', n, 'NULL_ON_FAILURE')|json_encode",
            "null",
        ),
        ("url_param('b', 'unsafe_raw')", "x y"),
        ("url_param('d_e', 'unsafe_raw')", "&lt;b&gt;"),
        ("url_param('d_e', 'string')|json_encode", "\"\""),
        ("url_param('q', 'string')|raw", "&#34;a&#34;&"),
        ("url_param('q', 'special_chars')|raw", "&#34;a&#34;&#38;"),
        ("url_param('neg', 'number_int')", "-0"),
        (
            "url_param('d_e', 'full_special_chars')",
            "!not supported yet",
        ),
        ("url_param('b', 'encoded')", "!not supported yet"),
        ("url_param('q', 'add_slashes')", "!not supported yet"),
        ("url_param('f', 'number_float')", "!not supported yet"),
        // Also if the visitor sends no such parameter.
        ("url_param('none', 'email')", "!not supported yet"),
        ("url_param('none', 522, 'x')", "!not supported yet"),
        (
            "url_param('none', 'int', 5, 'allow_hex')",
            "!not supported yet",
        ),
        ("url_param('none', 'int', 5, 4096)", "!not supported yet"),
        (
            "url_param('none', 'int', {min_range: 'x'})",
            "!not a number",
        ),
        ("url_param('b', 'int', {max_range: 'x'})", "!not a number"),
        (
            "url_param('none', 'float', {min_range: 'x'})",
            "!not a number",
        ),
        ("form_param('none', 'email')", "!not supported yet"),
        // PHP code goes, up to its end.
        ("url_param('p1', 'string')", "ac"),
        ("url_param('p2', 'string')", "a"),
        ("url_param('p3', 'string')", "a"),
        ("url_param('p4', 'string')", "ab"),
        ("url_param('a', 'validate_email')", "!not supported yet"),
        ("url_param('a', 'email')", "!not supported yet"),
        (
            "url_param('a', 'int', n, 'allow_hex')",
            "!not supported yet",
        ),
        ("form_param('a', 'int', 8)|json_encode", "8"),
        ("form_param('a', 'int')|json_encode", "null"),
        ("form_param('a')|json_encode", "false"),
        ("url_param('none', 'int', s)", "<i>"),
    ] {
        let source = format!("{{% set s %}}<i>{{% endset %}}{{{{ {code} }}}}");
        // JSON is compared as it is.
        let source = source.replace("|json_encode", "|json_encode|raw");
        let got = render_at(small_site(), query, &[("a.twig", &source)], true);
        let is_right = match wanted.strip_prefix('!') {
            Some(part) => got.contains(part),
            None => got == wanted,
        };
        if !is_right {
            wrong.push(format!("{code}\n  want {wanted:?}\n  got  {got:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Helpers find the request also in macros and includes.
#[test]
fn helpers_work_everywhere() {
    let files = [
        (
            "a",
            "{% import 'm' as m %}{{ m.go('sub/page') }}{% include 'i' only %}{% include 'i' %}{% macro x() %}{{ 'a'|link }}{% endmacro %}{{ _self.x() }}",
        ),
        (
            "m",
            "{% macro go(id) %}[{{ id|content }}{{ id|link }}{{ pages()|length }}]{% endmacro %}",
        ),
        ("i", "<{{ 'b'|link }}>"),
    ];
    assert_eq!(
        render_at(small_site(), "/", &files, true),
        "[<p><em>Hi</em> Page</p>http://x/sub/page3]<http://x/b><http://x/b>http://x/a"
    );
}

/// A mask is looked up as one set, also where its parts overlap.
#[test]
fn trim_with_long_and_overlapping_masks() {
    check(&[
        ("[{{ 'abcxcba'|trim('a..cb..b') }}]", "[x]"),
        ("[{{ 'zaxaz'|trim('x..za') }}]", "[]"),
        ("[{{ 'éaxaé'|trim('aé') }}]", "[x]"),
        ("[{{ 'a.xa.'|trim('a.') }}]", "[x]"),
        ("[{{ 'cxc'|trim('c..a') }}]", "[x]"),
        ("[{{ 'bxb'|trim('c..a') }}]", "[bxb]"),
        ("[{{ '  x '|trim('') }}]", "[  x ]"),
        ("[{{ 'dbxbd'|trim('d..fa..b') }}]", "[x]"),
    ]);
}

/// Where Pico stops, or gives something that Alola can't, there is an error
/// with the line of the template.
#[test]
fn arrows_and_context_that_fail() {
    check(&[
        ("{{ missing|filter(v => v) }}", "!lists and maps"),
        ("{{ word|filter(v => v) }}", "!lists and maps"),
        ("{{ missing|reduce((c, v) => v) }}", "!lists and maps"),
        ("{{ missing|map(v => v) }}", "!lists and maps"),
        ("{{ list|map((a, b, c) => a) }}", "!takes 3 arguments"),
        ("{{ list|filter((a, b, c) => a) }}", "!takes 3 arguments"),
        ("{{ list|reduce((c, v, k) => c) }}", "!takes 3 arguments"),
        ("{{ [[1]]|filter(v => v + 1) }}", "!not a number"),
        (
            "{{ [[1]]|filter(v => v|filter(w => v + 1)) }}",
            "!not a number",
        ),
        ("{{ _context['lo' ~ 'op'] }}", "!Twig's own"),
        (
            "{% import _self as m %}{{ _context['m' ~ ''] is defined }}",
            "!`m` is an import",
        ),
    ]);
}

/// Where Twig stops at a macro, so does Alola, with the author's name for it.
#[test]
fn macros_that_fail() {
    let f = "{% macro m() %}{% endmacro %}";
    for (a, b, wanted) in [
        (
            "\n{% import _self as h %}{{ h.nope() }}",
            "",
            "a:2: there is no macro `nope`",
        ),
        (
            "{% from _self import nope %}\n{{ nope() }}",
            "",
            "a:2: there is no macro `nope`",
        ),
        (
            "{% from _self import nope as x %}{{ x() }}",
            "",
            "a:1: there is no macro `nope`",
        ),
        (
            "{% import 'b' as f %}{{ f.nope() }}",
            f,
            "a:1: there is no macro `nope`",
        ),
        (
            "{% from 'b' import nope %}{{ nope() }}",
            f,
            "a:1: there is no macro `nope`",
        ),
        // The import didn't happen.
        (
            "{% if false %}{% import 'b' as f %}{% endif %}{{ f.m() }}",
            f,
            "a:1: `m()` is called, but",
        ),
        (
            "{% if false %}{% from _self import m %}{% endif %}{{ m() }}{% macro m() %}{% endmacro %}",
            "",
            "a:1: `m()` is called, but",
        ),
        // It isn't an import any more.
        (
            "{% import 'b' as f %}{% set f = 1 %}{{ f.m() }}",
            f,
            "a:1: `m()` is called, but",
        ),
        (
            "{% import 'b' as f %}{% for i in 1..2 %}{{ f.m() }}{% set f = i %}{% endfor %}",
            f,
            "a:1: `m()` is called, but",
        ),
        (
            "{% import 'b' as f %}{% if false %}{% set f = 1 %}{% endif %}{{ f }}",
            f,
            "a:1: a macro can't be used as text",
        ),
        // The parent's `h` takes the place of the child's, and has no `m`.
        (
            "{% extends 'b' %}{% import _self as h %}{% macro m() %}{% endmacro %}{% block x %}{{ h.m() }}{% endblock %}",
            "{% import _self as h %}{% block x %}{% endblock %}",
            "a:1: there is no macro `m`",
        ),
        // To Twig this is a file, which it could print or call.
        (
            "{% import _self as h %}{% include 'b' %}",
            "{{ h }}",
            "b:1: ",
        ),
        (
            "{% import _self as h %}{% include 'b' %}",
            "{{ h.m }}",
            "b:1: ",
        ),
        (
            "{% import _self as h %}{% include 'b' %}",
            "{{ h|length }}",
            "b:1: ",
        ),
    ] {
        let got = render_at(small_site(), "/", &[("a", a), ("b", b)], true);
        assert!(got.starts_with(wanted), "{a}\n{b}\n{got}");
        assert!(!got.contains("twig_"), "{got}");
    }
    // A macro stays on its line, also if it is there before.
    let early = "{{ _self.m() }}\n{% macro m() %}\n{{ [1]|upper }}{% endmacro %}";
    let got = render_at(small_site(), "/", &[("a", early)], true);
    assert!(got.starts_with("a:3: "), "{got}");
}
