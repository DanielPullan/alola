//! Site configuration, read the way Pico 2.1.4 reads it.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Map, Value};

/// Pico's defaults. The keys here are also the known settings.
const DEFAULTS: &str = r#"
site_title: Pico
base_url: ~
rewrite_url: ~
debug: ~
timezone: ~
locale: ~
theme: default
theme_config: ~
theme_meta: ~
themes_url: ~
twig_config: ~
date_format: "%D %T"
pages_order_by_meta: author
pages_order_by: alpha
pages_order: asc
content_dir: ~
content_ext: .md
content_config: ~
assets_dir: assets/
assets_url: ~
plugins_url: ~
"#;

const CONTENT_CONFIG_DEFAULTS: &str = r#"
extra: true
breaks: false
escape: false
auto_urls: true
"#;

/// A site's settings.
#[derive(Debug)]
pub struct Config {
    /// Every setting, defaults included. Themes see this as `config`.
    pub raw: Value,
    pub site_title: String,
    /// Ends with `/`. `None` means it must be worked out from the request.
    pub base_url: Option<String>,
    /// `None` means it must be worked out from the request.
    pub rewrite_url: Option<bool>,
    pub theme: String,
    pub content_dir: PathBuf,
    pub content_ext: String,
    pub pages_order_by: String,
    pub pages_order_by_meta: Option<String>,
    pub pages_order: String,
    pub date_format: String,
}

impl Config {
    /// Reads `config/*.yml` under `site_root`. The second value is warnings.
    pub fn load(site_root: &Path) -> Result<(Config, Vec<String>)> {
        let defaults = parse_defaults(DEFAULTS)?;
        let mut raw = Map::new();
        let mut warnings = Vec::new();

        // As in Pico, the first file to set a key wins. Maps are not merged.
        for file in config_files(&site_root.join("config"))? {
            for (key, value) in read_yaml_map(&file, &mut warnings)? {
                if raw.contains_key(&key) {
                    continue;
                }
                if !defaults.contains_key(&key) {
                    warnings.push(format!(
                        "{}: unknown setting \"{key}\", kept for themes",
                        file.display()
                    ));
                }
                raw.insert(key, value);
            }
        }
        for (key, value) in defaults {
            raw.entry(key).or_insert(value);
        }

        let base_url = optional_string(&raw, "base_url")?
            .filter(|url| is_truthy(&Value::from(url.as_str())))
            .map(|url| format!("{}/", url.trim_end_matches('/')));
        raw.insert("base_url".into(), base_url.clone().into());

        let rewrite_url = match &raw["rewrite_url"] {
            Value::Null => None,
            value => Some(is_truthy(value)),
        };

        let mut content_config = parse_defaults(CONTENT_CONFIG_DEFAULTS)?;
        if let Value::Object(own) = &raw["content_config"] {
            content_config.extend(own.clone());
        }
        raw.insert("content_config".into(), content_config.into());

        let content_ext = string_or(&raw, "content_ext", ".md")?;
        let content_dir = match optional_path(&raw, "content_dir")? {
            Some(dir) => site_root.join(dir),
            None => guess_content_dir(site_root, &content_ext),
        };
        let assets_dir =
            site_root.join(optional_path(&raw, "assets_dir")?.unwrap_or_else(|| "assets".into()));
        raw.insert("content_dir".into(), dir_value(&content_dir));
        raw.insert("assets_dir".into(), dir_value(&assets_dir));

        let config = Config {
            site_title: optional_string(&raw, "site_title")?.unwrap_or_default(),
            base_url,
            rewrite_url,
            theme: string_or(&raw, "theme", "default")?,
            content_dir,
            content_ext,
            pages_order_by: string_or(&raw, "pages_order_by", "alpha")?,
            pages_order_by_meta: optional_string(&raw, "pages_order_by_meta")?,
            pages_order: string_or(&raw, "pages_order", "asc")?,
            date_format: string_or(&raw, "date_format", "%D %T")?,
            raw: raw.into(),
        };
        Ok((config, warnings))
    }
}

/// `config.yml` first, then the other `*.yml` files in alphabetical order.
fn config_files(dir: &Path) -> Result<Vec<PathBuf>> {
    let cannot_read = || format!("cannot read {}", dir.display());
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e).with_context(cannot_read),
    };
    let mut files = Vec::new();
    for entry in entries {
        let path = entry.with_context(cannot_read)?.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        // Pico's glob skips hidden files.
        if name.ends_with(".yml") && !name.starts_with('.') && path.is_file() {
            files.push(path);
        }
    }
    files.sort_by_key(|path| (!path.ends_with("config.yml"), path.clone()));
    Ok(files)
}

fn read_yaml_map(file: &Path, warnings: &mut Vec<String>) -> Result<Map<String, Value>> {
    let text =
        fs::read_to_string(file).with_context(|| format!("cannot read {}", file.display()))?;
    let yaml = parse_yaml(text.strip_prefix('\u{feff}').unwrap_or(&text)).map_err(|e| {
        let line = e.location().map_or(1, |at| at.line());
        anyhow!("{}:{line}: invalid YAML: {e}", file.display())
    })?;
    let value = serde_json::to_value(yaml)
        .with_context(|| format!("{}: unsupported YAML", file.display()))?;
    match value {
        Value::Object(map) => Ok(map),
        Value::Null => Ok(Map::new()),
        _ => {
            warnings.push(format!(
                "{}: ignored, it does not hold a list of settings",
                file.display()
            ));
            Ok(Map::new())
        }
    }
}

/// Parses YAML, also accepting unquoted values that start with `%`.
///
/// Pico's YAML parser allows them, and Pico's own config template has one.
/// Only a value the strict parser rejects is quoted.
fn parse_yaml(text: &str) -> Result<serde_yaml_ng::Value, serde_yaml_ng::Error> {
    let mut text = text.to_owned();
    loop {
        match serde_yaml_ng::from_str(&text) {
            Ok(value) => return Ok(value),
            Err(e) => match e.location().and_then(|at| quote_percent_value(&text, at)) {
                Some(quoted) => text = quoted,
                None => return Err(e),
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

fn parse_defaults(yaml: &str) -> Result<Map<String, Value>> {
    serde_yaml_ng::from_str(yaml).context("built-in defaults are not valid")
}

/// PHP's idea of true, which Pico uses to test settings.
fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty() && s != "0",
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// A text setting. Numbers and booleans become text as they would in PHP.
fn optional_string(raw: &Map<String, Value>, key: &str) -> Result<Option<String>> {
    Ok(match raw.get(key) {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        Some(Value::Bool(b)) => Some(if *b { "1" } else { "" }.into()),
        Some(_) => bail!("setting \"{key}\" must be text, not a list or map"),
    })
}

fn string_or(raw: &Map<String, Value>, key: &str, default: &str) -> Result<String> {
    Ok(optional_string(raw, key)?.unwrap_or_else(|| default.into()))
}

/// A directory setting, or `None` if Pico would treat it as unset.
fn optional_path(raw: &Map<String, Value>, key: &str) -> Result<Option<String>> {
    Ok(optional_string(raw, key)?.filter(|s| !s.is_empty() && s != "0"))
}

fn guess_content_dir(site_root: &Path, ext: &str) -> PathBuf {
    let index = format!("index{ext}");
    let content = site_root.join("content");
    let sample = site_root.join("content-sample");
    if !content.join(&index).is_file() && sample.join(&index).is_file() {
        sample
    } else {
        content
    }
}

/// Pico gives themes directory paths with a trailing `/`.
fn dir_value(dir: &Path) -> Value {
    let dir = dir.display().to_string();
    format!("{}/", dir.trim_end_matches('/')).into()
}
