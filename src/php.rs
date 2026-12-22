//! How PHP turns values into text and compares them.

use std::cmp::Ordering;

use serde_json::{Number, Value};

/// What PHP prints for a value: `1` for true, nothing for false and null, and
/// `1` for 1.0. `None` for a list or map, which PHP can't print.
pub(crate) fn to_text(value: &Value) -> Option<String> {
    match value {
        Value::Null | Value::Bool(false) => Some(String::new()),
        Value::Bool(true) => Some("1".into()),
        Value::Number(n) => Some(number_text(n)),
        Value::String(s) => Some(s.clone()),
        Value::Array(_) | Value::Object(_) => None,
    }
}

fn number_text(number: &Number) -> String {
    match number.as_i64() {
        Some(whole) => whole.to_string(),
        None => float_text(number.as_f64().unwrap_or_default()),
    }
}

/// PHP prints floats with up to 14 digits, and with an exponent when they are
/// very large or small.
pub(crate) fn float_text(number: f64) -> String {
    if !number.is_finite() {
        let text = if number.is_nan() { "NAN" } else { "INF" };
        return if number < 0.0 {
            format!("-{text}")
        } else {
            text.into()
        };
    }
    let rounded = format!("{number:.13e}");
    let Some((digits, exponent)) = rounded.split_once('e') else {
        return rounded;
    };
    let exponent: i32 = exponent.parse().unwrap_or_default();
    if (-4..14).contains(&exponent) {
        let decimals = usize::try_from(13 - exponent).unwrap_or_default();
        let text = format!("{number:.decimals$}");
        return if text.contains('.') {
            text.trim_end_matches('0').trim_end_matches('.').into()
        } else {
            text
        };
    }
    let digits = digits.trim_end_matches('0');
    let zero = if digits.ends_with('.') { "0" } else { "" };
    format!("{digits}{zero}E{exponent:+}")
}

/// Orders two values much as PHP's `<` does, to put pages in order.
///
/// `compare` in `theme/twig_api/compare.rs` is PHP's own `<=>`, for what themes
/// compare. The two differ on purpose: a site must load whatever its pages
/// say, so here there always is an order, while a theme gets PHP's answer or
/// an error.
///
/// PHP's own answers can go in a circle (`2 < 10`, `10 < "1a"`, `"1a" < "2"`),
/// which is no use for sorting. So values are first put in groups, in this
/// order, and only compared within a group:
///
/// 1. null, false and empty text, which are all equal;
/// 2. numbers and numeric text, by value, so `"10"` equals `10.0`;
/// 3. other text, by its bytes;
/// 4. true;
/// 5. lists and maps, by how many items they have. Those of the same size
///    count as equal.
pub(crate) fn compare(a: &Value, b: &Value) -> Ordering {
    let (a, b) = (SortKey::new(a), SortKey::new(b));
    a.partial_cmp(&b).unwrap_or(Ordering::Equal)
}

/// The derived order is that of the variants, then of what they hold.
#[derive(PartialEq, PartialOrd)]
enum SortKey<'a> {
    Empty,
    /// The whole part tells apart large numbers which are the same as floats.
    Number(f64, i128),
    Text(&'a [u8]),
    True,
    Items(usize),
}

impl SortKey<'_> {
    fn new(value: &Value) -> SortKey<'_> {
        match value {
            Value::Null | Value::Bool(false) => SortKey::Empty,
            Value::Bool(true) => SortKey::True,
            Value::Number(n) => match n.as_i64() {
                Some(whole) => SortKey::whole(whole),
                None => SortKey::float(n.as_f64().unwrap_or_default()),
            },
            Value::String(s) if s.is_empty() => SortKey::Empty,
            Value::String(s) => match numeric(s) {
                Some(Num::Int(whole)) => SortKey::whole(whole),
                Some(Num::Float(number)) => SortKey::float(number),
                None => SortKey::Text(s.as_bytes()),
            },
            Value::Array(list) => SortKey::Items(list.len()),
            Value::Object(map) => SortKey::Items(map.len()),
        }
    }

    fn whole(number: i64) -> Self {
        SortKey::Number(number as f64, number.into())
    }

    fn float(number: f64) -> Self {
        SortKey::Number(number, number as i128)
    }
}

/// A PHP number. Whole numbers too large for an `int` are floats.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Num {
    Int(i64),
    Float(f64),
}

impl Num {
    pub(crate) fn float(self) -> f64 {
        match self {
            Num::Int(whole) => whole as f64,
            Num::Float(number) => number,
        }
    }
}

/// Reads text which PHP counts as a number, such as `" 1.5e3 "`.
pub(crate) fn numeric(text: &str) -> Option<Num> {
    let text = text.trim_matches([' ', '\t', '\n', '\r', '\u{b}', '\u{c}']);
    // Rust would also read `inf` and `nan`.
    let looks_right = |b: u8| b.is_ascii_digit() || b"+-.eE".contains(&b);
    if !text.bytes().all(looks_right) {
        return None;
    }
    let whole = text.parse().ok().map(Num::Int);
    whole.or_else(|| text.parse().ok().map(Num::Float))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    // The expected text is what PHP 8 prints.
    #[test]
    fn text_is_as_php_prints_it() {
        for (value, text) in [
            (json!(null), ""),
            (json!(false), ""),
            (json!(true), "1"),
            (json!("a"), "a"),
            (json!(-7), "-7"),
            (json!(1.0), "1"),
            (json!(-2.5), "-2.5"),
            (json!(0.1 + 0.2), "0.3"),
            (json!(1.0 / 3.0), "0.33333333333333"),
            (json!(123456.78901234567), "123456.78901235"),
            (json!(99999999999999.0), "99999999999999"),
            (json!(1e14), "1.0E+14"),
            (json!(999999999999999.9), "1.0E+15"),
            (json!(123456789012345678.0), "1.2345678901235E+17"),
            (json!(1e100), "1.0E+100"),
            (json!(0.0001), "0.0001"),
            (json!(0.00012345678901234567), "0.00012345678901235"),
            (json!(0.00001), "1.0E-5"),
            (json!(1.5e-7), "1.5E-7"),
            (json!(-0.0), "-0"),
            (json!(100000.0), "100000"),
        ] {
            assert_eq!(to_text(&value).as_deref(), Some(text), "{value}");
        }
        assert_eq!(to_text(&json!([1])), None);
        assert_eq!(to_text(&json!({})), None);
    }

    #[test]
    fn numbers_compare_by_value() {
        use Ordering::{Equal, Greater, Less};
        for (a, b, order) in [
            (json!("10"), json!("9"), Greater),
            (json!("1e1"), json!(10), Equal),
            (json!(" 5"), json!("5 "), Equal),
            (json!(".5"), json!(0.5), Equal),
            (json!(-0.0), json!(0), Equal),
            (json!(""), json!(-5), Less),
            (json!(5), json!("abc"), Less),
            (json!("inf"), json!("nan"), Less),
            (json!("0x1A"), json!("26"), Greater),
            (json!("B"), json!("a"), Less),
            (
                json!(9007199254740992_i64),
                json!(9007199254740993_i64),
                Less,
            ),
            (json!([1]), json!({"a": 1}), Equal),
            (json!([1, 2]), json!("z"), Greater),
        ] {
            assert_eq!(compare(&a, &b), order, "{a} {b}");
            assert_eq!(compare(&b, &a), order.reverse(), "{b} {a}");
        }
    }

    #[test]
    fn the_order_never_goes_in_a_circle() {
        let big = 9007199254740992_i64;
        let values = [
            json!(null),
            json!(false),
            json!(""),
            json!(0),
            json!("0"),
            json!(2),
            json!("10"),
            json!("1a"),
            json!("a"),
            json!(true),
            json!([]),
            json!([1]),
            json!(big),
            json!(big + 1),
            json!(big as f64),
            json!(1e300),
            json!("1e999"),
            json!(u64::MAX),
        ];
        for a in &values {
            for b in &values {
                for c in &values {
                    if compare(a, b).is_le() && compare(b, c).is_le() {
                        assert!(compare(a, c).is_le(), "{a} {b} {c}");
                    }
                }
            }
        }
    }
}
