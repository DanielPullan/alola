//! YAML as Pico reads it, for settings and front matter.

const PERCENT_LIMIT: usize = 100;

/// Parses YAML, also accepting unquoted values that start with `%`.
///
/// Pico's YAML parser allows them, and Pico's own config template has one.
/// Only a value the strict parser rejects is quoted. Each one costs another
/// parse, so there is a limit.
pub(crate) fn parse_yaml(text: &str) -> Result<serde_yaml_ng::Value, serde_yaml_ng::Error> {
    let mut text = text.to_owned();
    let mut fixes = 0;
    loop {
        match serde_yaml_ng::from_str(&text) {
            Ok(value) => return Ok(value),
            Err(e) => match e.location().and_then(|at| quote_percent_value(&text, at)) {
                Some(quoted) if fixes < PERCENT_LIMIT => {
                    text = quoted;
                    fixes += 1;
                }
                _ => return Err(e),
            },
        }
    }
}

/// Quotes the `%` value at `at`, or returns `None` if there is no such value.
fn quote_percent_value(text: &str, at: serde_yaml_ng::Location) -> Option<String> {
    let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    let line = lines.get_mut(at.line().checked_sub(1)?)?;
    let (start, _) = line.char_indices().nth(at.column().checked_sub(1)?)?;
    let (before, rest) = line.split_at(start);
    let marker = before.trim_end_matches([' ', '\t']);
    if !rest.starts_with('%') || marker == before || !marker.ends_with([':', '-']) {
        return None;
    }
    // A comment starts at a `#` that follows a space or a tab.
    let end = rest
        .match_indices('#')
        .map(|(hash, _)| &rest[..hash])
        .find(|head| head.ends_with([' ', '\t']))
        .map_or(rest.len(), |head| head.trim_end().len());
    let (value, comment) = rest.split_at(end);
    let value = value.trim_end().replace('\'', "''");
    *line = format!("{before}'{value}'{comment}");
    Some(lines.join("\n"))
}
