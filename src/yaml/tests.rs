//! Compares with what Symfony YAML gave, in `corpus/yaml/symfony.json`.

use std::slice;

use serde_json::Value;

use super::Count;

/// A PHP array knows no difference between a list and a map with the keys 0, 1
/// and so on, and none between two empty ones.
fn as_php(value: &Value) -> Value {
    match value {
        Value::Array(list) => list.iter().map(as_php).collect(),
        Value::Object(map) => {
            let is_list = map
                .keys()
                .enumerate()
                .all(|(at, key)| at.to_string() == *key);
            if is_list {
                map.values().map(as_php).collect()
            } else {
                let entries = map.iter().map(|(key, value)| (key.clone(), as_php(value)));
                Value::Object(entries.collect())
            }
        }
        // A whole float is written as a whole number here.
        Value::Number(number) => {
            let float = number.as_f64().unwrap();
            if float.fract() == 0.0 && float.abs() < 1e15 {
                (float as i64).into()
            } else {
                value.clone()
            }
        }
        other => other.clone(),
    }
}

/// Of a list of texts the last one counts, read after the others.
fn check(answers: &Value) -> Vec<String> {
    let mut wrong = Vec::new();
    for answer in answers.as_array().unwrap() {
        // `!str` can cut a character in two in Pico, which gives no text here.
        if answer["error"] == "Malformed UTF-8 characters, possibly incorrectly encoded" {
            continue;
        }
        let text = &answer["yaml"];
        let files = text.as_array().map_or(slice::from_ref(text), Vec::as_slice);
        let mut count = Count::default();
        let read = files
            .iter()
            .map(|file| super::parse(file.as_str().unwrap(), 1 << 20, &mut count));
        let found = read.last().unwrap().map(|loaded| as_php(&loaded.value));
        let is_same = match (&found, answer.get("value")) {
            // The order of the entries counts too.
            (Ok(found), Some(wanted)) => {
                let [found, wanted] = [found, &as_php(wanted)].map(Value::to_string);
                found == wanted
            }
            (Err(_), None) => true,
            _ => false,
        };
        if !is_same {
            let wanted = answer.get("value").unwrap_or(&answer["error"]);
            let found = found.map_err(|fault| format!("{}: {}", fault.line, fault.msg));
            wrong.push(format!("{text}\n  Pico  {wanted}\n  Alola {found:?}"));
        }
    }
    wrong
}

#[test]
fn values_are_those_of_symfony() {
    let answers = serde_json::from_str(include_str!("../../corpus/yaml/symfony.json")).unwrap();
    let wrong = check(&answers);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
#[ignore = "for trials: ALOLA_YAML names a file like symfony.json"]
fn other_values_are_those_of_symfony() {
    let file = std::env::var("ALOLA_YAML").unwrap();
    let answers = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    let wrong = check(&answers);
    assert!(wrong.is_empty(), "{}\n{}", wrong.join("\n"), wrong.len());
}

#[test]
fn only_the_first_warnings_are_named() {
    let read = |text: &str| {
        let loaded = super::parse(text, 1 << 20, &mut Count::default()).unwrap();
        let named = loaded.warnings.into_iter();
        named.map(|warning| warning.at(0)).collect::<Vec<_>>()
    };
    let twice = |name| format!("\"{name}\" is given twice, so only the first is used");
    let all: String = (0..1000).map(|n| format!("k{n}: 1\nk{n}: 1\n")).collect();
    let named = read(&all);
    assert_eq!(named.len(), 21);
    assert_eq!(named[19], format!("40: {}", twice("k19")));
    assert_eq!(named[20], "42: 980 more warnings from here on aren't shown");
    let few: String = (0..21).map(|n| format!("k{n}: 1\nk{n}: 1\n")).collect();
    assert_eq!(read(&few).last(), Some(&format!("42: {}", twice("k20"))));

    // The same one many times takes the room of one.
    let same = "a: 1\n".repeat(30) + "b: 1\nb: 2\n";
    assert_eq!(
        read(&same),
        [
            format!("2: {} (also on lines 3, 4 and 5, and 25 more)", twice("a")),
            format!("32: {}", twice("b")),
        ]
    );
    for (count, also) in [(3, "line 3"), (4, "lines 3 and 4"), (5, "lines 3, 4 and 5")] {
        let wanted = format!("2: {} (also on {also})", twice("a"));
        assert_eq!(read(&"a: 1\n".repeat(count)), [wanted]);
    }
}

/// The largest settings file has this size.
#[test]
fn no_text_takes_long() {
    const SIZE: usize = 256 * 1024;
    let deep = |line: &str| -> String {
        let lines = (0..120).map(|n| format!("{}{line}\n", " ".repeat(n)));
        let wide = format!("{}b: 1 # c\n", " ".repeat(120));
        lines.collect::<String>() + &wide.repeat(SIZE / wide.len() - 60)
    };
    let texts = [
        "|".repeat(SIZE),
        format!("a: {}", "|1 ".repeat(SIZE / 4)),
        "a: 1\n".repeat(SIZE / 5),
        "a:\n\n\n".repeat(SIZE / 5),
        "- a: |\n".repeat(SIZE / 7),
        "a:\n # c\n b: 1\n".repeat(SIZE / 14),
        "#\n".repeat(SIZE / 2),
        format!("a: [{}]", "x: y,".repeat(SIZE / 6)),
        format!("a: {{{}}}", "x y,".repeat(SIZE / 5)),
        format!("a: {}", "[]".repeat(SIZE / 3)),
        format!("a: \"{}\"", "\\u".repeat(SIZE / 3)),
        format!("a: '{}", "''".repeat(SIZE / 3)),
        format!("a: 1{}x", ",1".repeat(SIZE / 3)),
        format!("a: !!float {}", "1e".repeat(SIZE / 3)),
        format!("{}b", "a:".repeat(SIZE / 3)),
        format!("a: x{}", " #".repeat(SIZE / 3)),
        format!("a: x{}y", " ".repeat(SIZE / 2)),
        deep("a:"),
        deep("- a:"),
        // Each block asks which comments were left out before it.
        format!(
            "a:\n b: 1\n{}{}",
            " #\n".repeat(SIZE / 6),
            " c:\n  d: 1\n".repeat(SIZE / 24)
        ),
        "a:\n b: 1\n #\n c:\n  - d: |\n".repeat(SIZE / 28),
    ];
    for text in texts {
        let start = std::time::Instant::now();
        let _ = super::parse(&text, SIZE, &mut Count::default());
        let took = start.elapsed();
        println!("{took:?} {:?}", &text[..12.min(text.len())]);
        assert!(took.as_secs() < 3, "{took:?}: {:?}", &text[..20]);
    }
}

#[test]
fn values_come_back_as_they_were() {
    for given in [
        "a",
        "a: b",
        "a #b",
        "a#b",
        "\"",
        "\\n",
        "~",
        "null",
        "1e3",
        "0x1f",
        "on",
        "é",
        "it's",
        "'a'",
        "a, b",
        "a: ",
        "2026-01-01",
        "- a",
        "%a%",
        "=",
        "a:b",
        ".5",
        "1_000",
    ] {
        let line = format!("Title: {}", super::text(given));
        let loaded = super::parse(&line, usize::MAX, &mut Count::default());
        assert_eq!(loaded.unwrap().value["Title"], given, "{line}");
    }
}
