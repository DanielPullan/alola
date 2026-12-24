//! Site configuration, read the way Pico 2.1.4 reads it.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Map, Value};

use crate::date;
use crate::php;
use crate::real_path::{real_path, shown};
use crate::security::{self, Security};
use crate::stand_ins;
use crate::static_files::read_file;
use crate::yaml::{self, Count, Loaded};

/// The largest settings file read, in bytes.
const SIZE_LIMIT: usize = 256 * 1024;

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
    /// Whether the site says that its pages have addresses such as `?about`. An
    /// export changes the setting itself.
    pub(crate) has_query_urls: bool,
    pub theme: String,
    pub content_dir: PathBuf,
    pub content_ext: String,
    pub pages_order_by: String,
    pub pages_order_by_meta: Option<String>,
    pub pages_order: String,
    pub date_format: String,
    /// An IANA name, `UTC` if the site sets none.
    pub timezone: String,
    /// The setting `alola_plugins`. It isn't in `raw`, as Pico has none like it.
    pub(crate) alola_plugins: Value,
    /// The setting `alola_security`, which isn't in `raw` either.
    pub security: Security,
    /// For the YAML read after the settings.
    pub(crate) count: Count,
}

impl Config {
    /// Reads `config/*.yml` under `site_root`. The second value is warnings.
    pub fn load(site_root: &Path) -> Result<(Config, Vec<String>)> {
        Config::load_with(site_root, &Map::new())
    }

    /// The same as if the files had the settings `instead`.
    pub fn load_with(
        site_root: &Path,
        instead: &Map<String, Value>,
    ) -> Result<(Config, Vec<String>)> {
        let defaults = parse_defaults(DEFAULTS)?;
        let mut raw = Map::new();
        let mut warnings = Vec::new();
        let mut count = Count::default();

        // As in Pico, the first file to set a key wins. Maps are not merged.
        for file in config_files(site_root)? {
            let mut next = count;
            let settings = read_yaml_map(&file, &mut next, &mut warnings)?;
            // A file for Alola alone must not change how Pico's are read.
            let is_own = |key: &String| [stand_ins::SETTING, security::SETTING].contains(&&**key);
            if settings.is_empty() || !settings.keys().all(is_own) {
                count = next;
            }
            for (key, value) in settings {
                if raw.contains_key(&key) {
                    continue;
                }
                // Alola does what these say.
                let is_known = key == "PicoDeprecated.enabled"
                    || key == "PicoDeprecated" && !value["enabled"].is_null()
                    || is_own(&key)
                    || stand_ins::has_setting(&key);
                if !is_known && !defaults.contains_key(&key) {
                    warnings.push(format!(
                        "{}: unknown setting \"{key}\", kept for themes",
                        shown(&file)
                    ));
                }
                raw.insert(key, value);
            }
        }
        raw.extend(instead.clone());
        let alola_plugins = raw.shift_remove(stand_ins::SETTING).unwrap_or_default();
        let security = security::take(&mut raw)?;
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

        let date_format = string_or(&raw, "date_format", "%D %T")?;
        date::check_format(&date_format).map_err(|e| anyhow!("setting \"date_format\": {e}"))?;
        if raw.get("locale").is_some_and(is_truthy) && date::uses_names(&date_format) {
            warnings.push(
                "setting \"locale\" is not supported yet, so names in date_format are in English"
                    .into(),
            );
        }
        let timezone = optional_path(&raw, "timezone")?.unwrap_or_else(|| "UTC".into());
        date::time_zone(&timezone)
            .ok_or_else(|| anyhow!("setting \"timezone\": unknown timezone \"{timezone}\""))?;

        let config = Config {
            site_title: optional_string(&raw, "site_title")?.unwrap_or_default(),
            base_url,
            rewrite_url,
            has_query_urls: rewrite_url == Some(false),
            theme: string_or(&raw, "theme", "default")?,
            content_dir,
            content_ext,
            pages_order_by: string_or(&raw, "pages_order_by", "alpha")?,
            pages_order_by_meta: optional_string(&raw, "pages_order_by_meta")?,
            pages_order: string_or(&raw, "pages_order", "asc")?,
            date_format,
            timezone,
            alola_plugins,
            security,
            count,
            raw: raw.into(),
        };
        Ok((config, warnings))
    }
}

impl Config {
    /// Makes the settings fit for an export, whose pages have the address
    /// `address`, and which has no server. Returns the site's own `base_url`.
    pub(crate) fn set_for_export(&mut self, address: &str) -> Option<String> {
        let own = self.base_url.replace(address.to_owned());
        let path = own.as_deref().map_or("/", url_path).to_owned();
        for name in ["themes_url", "assets_url", "plugins_url"] {
            // Where the site says in full that a folder is under its address,
            // it has to be under the new one.
            let Some(url) = self.raw[name].as_str() else {
                continue;
            };
            let inside = own
                .as_deref()
                .and_then(|own| url.strip_prefix(own))
                .or_else(|| url.strip_prefix(&*path).filter(|_| !url.starts_with("//")));
            if let Some(inside) = inside.filter(|inside| !inside.trim_matches('/').is_empty()) {
                self.raw[name] = inside.to_owned().into();
            }
        }
        self.rewrite_url = Some(true);
        self.raw["base_url"] = address.into();
        self.raw["rewrite_url"] = true.into();
        self.raw["debug"] = false.into();
        own
    }
}

/// The path of a `base_url`, which ends with `/`.
pub(crate) fn url_path(url: &str) -> &str {
    let after = url.split_once("//").map_or(url, |(_, after)| after);
    if after.len() == url.len() {
        return if url.starts_with('/') { url } else { "/" };
    }
    after.find('/').map_or("/", |at| &after[at..])
}

/// `config.yml` first, then the other `*.yml` files in alphabetical order.
pub fn config_files(site_root: &Path) -> Result<Vec<PathBuf>> {
    let dir = &site_root.join("config");
    let cannot_read = || format!("cannot read {}", shown(dir));
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound && !dir.is_symlink() => return Ok(Vec::new()),
        Err(e) => return Err(e).with_context(cannot_read),
    };
    refuse_link_out(dir, site_root)?;
    let mut files = Vec::new();
    for entry in entries {
        let path = entry.with_context(cannot_read)?.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        // Pico's glob skips hidden files.
        if name.ends_with(".yml") && !name.starts_with('.') {
            refuse_link_out(&path, dir)?;
            if path.is_file() {
                files.push(path);
            }
        }
    }
    files.sort_by_key(|path| (!path.ends_with("config.yml"), path.clone()));
    Ok(files)
}

/// Whether `path` is a link to a place outside the folder `dir`. It fails if
/// there is nothing at `path`.
pub(crate) fn leads_out(path: &Path, dir: &Path) -> std::io::Result<bool> {
    Ok(!real_path(path)?.starts_with(real_path(dir)?))
}

/// Settings reach the pages, so they may only come from the site itself.
pub(crate) fn refuse_link_out(path: &Path, dir: &Path) -> Result<()> {
    if leads_out(path, dir).with_context(|| format!("cannot read {}", shown(path)))? {
        bail!(
            "{}: this is a link to outside {}, which is not allowed; put the file itself there",
            shown(path),
            shown(dir)
        );
    }
    Ok(())
}

pub(crate) fn read_yaml_map(
    file: &Path,
    count: &mut Count,
    warnings: &mut Vec<String>,
) -> Result<Map<String, Value>> {
    let text = read_file(file)
        .and_then(|text| String::from_utf8(text).map_err(io::Error::other))
        .with_context(|| format!("cannot read {}", shown(file)))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let place = |line| format!("{}:{line}", shown(file));
    let mut loaded = yaml::parse(text, SIZE_LIMIT, count)
        .map_err(|fault| anyhow!("{}: invalid YAML: {}", place(fault.line), fault.msg))?;
    for warning in loaded.warnings {
        warnings.push(format!("{}:{}", shown(file), warning.at(0)));
    }
    yaml::join_floats(&mut loaded.value);
    match loaded.value {
        Value::Object(map) => Ok(map),
        Value::Null => Ok(Map::new()),
        _ => {
            warnings.push(format!(
                "{}: ignored, it does not hold a list of settings",
                shown(file)
            ));
            Ok(Map::new())
        }
    }
}

fn parse_defaults(yaml: &str) -> Result<Map<String, Value>> {
    match yaml::parse(yaml, SIZE_LIMIT, &mut Count::default()) {
        Ok(Loaded {
            value: Value::Object(map),
            ..
        }) => Ok(map),
        other => bail!("built-in defaults are not valid: {other:?}"),
    }
}

/// PHP's idea of true, which Pico uses to test settings.
pub(crate) fn is_truthy(value: &Value) -> bool {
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
    match raw.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => match php::to_text(value) {
            Some(text) => Ok(Some(text)),
            None => bail!("setting \"{key}\" must be text, not a list or map"),
        },
    }
}

fn string_or(raw: &Map<String, Value>, key: &str, default: &str) -> Result<String> {
    Ok(optional_string(raw, key)?.unwrap_or_else(|| default.into()))
}

/// A directory or name setting, or `None` if Pico would treat it as unset.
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
    let dir = shown(dir);
    format!("{}/", dir.trim_end_matches('/')).into()
}
