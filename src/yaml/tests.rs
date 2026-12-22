//! Compares with what Symfony YAML gave, in `corpus/yaml/symfony.json`.

use serde_json::Value;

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

/// `is_loose` is for texts at random. Whether a long text at the very end has a
/// line end depends on how Symfony counts comments, and Pico counts on from one
/// file to the next, so that doesn't have to be the same.
fn check(answers: &Value, is_loose: bool) -> Vec<String> {
    let written = |value: &Value| {
        let mut text = value.to_string();
        while is_loose && text.contains("\\n\"") {
            text = text.replace("\\n\"", "\"");
        }
        text
    };
    let mut wrong = Vec::new();
    for answer in answers.as_array().unwrap() {
        let text = answer["yaml"].as_str().unwrap();
        let found = super::parse(text, 1 << 20).map(|loaded| as_php(&loaded.value));
        let is_same = match (&found, answer.get("value")) {
            // The order of the entries counts too.
            (Ok(found), Some(wanted)) => written(found) == written(&as_php(wanted)),
            (Err(_), None) => true,
            _ => false,
        };
        if !is_same {
            let wanted = answer.get("value").unwrap_or(&answer["error"]);
            let found = found.map_err(|fault| format!("{}: {}", fault.line, fault.msg));
            wrong.push(format!("{text:?}\n  Pico  {wanted}\n  Alola {found:?}"));
        }
    }
    wrong
}

#[test]
fn values_are_those_of_symfony() {
    let answers = serde_json::from_str(include_str!("../../corpus/yaml/symfony.json")).unwrap();
    let wrong = check(&answers, false);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
#[ignore = "for trials: ALOLA_YAML names a file like symfony.json"]
fn other_values_are_those_of_symfony() {
    let file = std::env::var("ALOLA_YAML").unwrap();
    let answers = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    let wrong = check(&answers, true);
    assert!(wrong.is_empty(), "{}\n{}", wrong.join("\n"), wrong.len());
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
    ];
    for text in texts {
        let start = std::time::Instant::now();
        let _ = super::parse(&text, SIZE);
        let took = start.elapsed();
        println!("{took:?} {:?}", &text[..12.min(text.len())]);
        assert!(took.as_secs() < 3, "{took:?}: {:?}", &text[..20]);
    }
}
