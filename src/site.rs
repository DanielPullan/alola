//! A site: its settings, pages and theme, and how it answers a request.

use std::net::Ipv6Addr;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, anyhow, bail};
use minijinja::value::Value;
use percent_encoding::percent_decode_str;
use serde_json::{Map, Value as Json};

use crate::config::{Config, is_truthy, read_yaml_map};
use crate::content::{
    ContentError, ContentTree, MetaOptions, Page, PageFile, Resolution, build_pages, parse_page,
};
use crate::php;
use crate::theme::request::{Request, SiteData, meta_value};
use crate::theme::{Content, ThemeEnv, escape};

/// What a page is always sent as.
const HTML: &str = "text/html; charset=utf-8";

/// Pico's own page for a site without a `404.md`.
const NOT_FOUND: &str = "---\nTitle: Error 404\nRobots: noindex,nofollow\n---\n\n\
                         # Error 404\n\nWoops. Looks like this page doesn't exist.\n";

/// The version of Pico's themes that this knows.
const API_VERSION: i64 = 3;

/// A site, ready to answer requests from many threads at once.
#[derive(Debug)]
pub struct Site {
    pub cfg: Config,
    pub tree: ContentTree,
    /// Every page, in the order of the site. Their `url` is only right if the
    /// site sets `base_url`. Templates get one for each request.
    pub pages: Arc<Vec<Page>>,
    pub theme: ThemeEnv,
    pub root: PathBuf,
    /// Things that are wrong but don't stop the site.
    pub warnings: Vec<String>,
    data: Arc<SiteData>,
    /// The `404` files, which aren't in `pages`.
    error_pages: Vec<Page>,
    not_found: Page,
}

/// What a visitor asks for.
#[derive(Debug, Clone, Default)]
pub struct PageRequest {
    /// Still percent-encoded, such as `/sub/page`.
    pub path: String,
    /// Without the `?`.
    pub query: Option<String>,
    /// The `Host` header, such as `example.com:8080`. It can be anything.
    pub host: String,
    pub https: bool,
}

/// What the visitor gets.
#[derive(Debug, Clone)]
pub struct PageResponse {
    pub status: u16,
    pub content_type: &'static str,
    pub body: String,
    /// Things that are wrong but didn't stop the page, for the log.
    pub warnings: Vec<String>,
}

/// The page a request leads to.
struct Shown<'a> {
    page: &'a Page,
    /// Its place in `pages`. An error page has none.
    at: Option<usize>,
    status: u16,
}

impl Site {
    /// Reads the site in the folder `root`.
    pub fn load(root: &Path) -> Result<Site> {
        let (mut cfg, mut warnings) = Config::load(root)?;
        let theme_dir = theme_folder(root, &cfg.theme)?;
        if cfg.raw["debug"].is_null() {
            cfg.raw["debug"] = false.into();
        }
        let settings = ThemeSettings::load(&theme_dir, &mut cfg, &mut warnings)?;
        let theme = ThemeEnv::load_with(&theme_dir, settings.escapes).map_err(|errors| {
            let errors: Vec<String> = errors.iter().map(ToString::to_string).collect();
            anyhow!(
                "the theme \"{}\" can't be used:\n{}",
                cfg.theme,
                errors.join("\n")
            )
        })?;
        warnings.extend(theme.warnings.iter().cloned());

        // What Pico works out for itself.
        for (name, value) in [
            ("rewrite_url", Json::from(cfg.rewrite_url.unwrap_or(true))),
            ("timezone", cfg.timezone.as_str().into()),
        ] {
            cfg.raw[name] = value;
        }
        let mut opts = settings.meta;
        opts.date_format = cfg.date_format.clone();
        opts.timezone = cfg.timezone.clone();
        let tree = ContentTree::scan(&cfg.content_dir, &cfg.content_ext)?;
        let base_url = cfg.base_url.as_deref().unwrap_or("http://localhost/");
        let pages = build_pages(&tree, &cfg, base_url, &opts);
        let is_error_page = |file: &&PageFile| file.id.rsplit('/').next() == Some("404");
        let error_pages: Vec<Page> = tree
            .files
            .iter()
            .filter(is_error_page)
            .map(|file| Page::read(file, String::new(), &opts))
            .collect();
        for page in pages.iter().chain(&error_pages) {
            warnings.extend(page.warnings.iter().cloned());
            warnings.extend(page.error.as_ref().map(ContentError::to_string));
        }

        let pages = Arc::new(pages);
        let data = SiteData::new(
            &cfg,
            pages.clone(),
            folder_name(root, &cfg.content_dir),
            assets_folder(root, &cfg.raw),
        );
        Ok(Site {
            not_found: built_in_page(&opts)?,
            data: Arc::new(data),
            root: root.to_owned(),
            cfg,
            tree,
            pages,
            theme,
            warnings,
            error_pages,
        })
    }

    /// Makes the page a visitor asked for. It never fails: a page which
    /// can't be made gives an error page with the status 500.
    pub fn handle(&self, req: &PageRequest) -> PageResponse {
        let shown = self.find(req);
        let request = self.request(req, &shown);
        let (status, body) = match self.show(&shown, &request) {
            Ok(body) => (shown.status, body),
            Err(e) => (500, error_page(&format!("{e:#}"))),
        };
        PageResponse {
            status,
            content_type: HTML,
            body,
            warnings: request.take_warnings(),
        }
    }

    /// The variables that a template gets for this request.
    pub fn context(&self, req: &PageRequest) -> Result<Value> {
        let shown = self.find(req);
        self.variables(&shown, &self.request(req, &shown))
    }

    fn request(&self, req: &PageRequest, shown: &Shown) -> Arc<Request> {
        let base_url = match &self.cfg.base_url {
            Some(url) => url.clone(),
            None => base_url(&req.host, req.https),
        };
        let query = req.query.as_deref().unwrap_or("");
        Arc::new(Request::new(self.data.clone(), base_url, query, shown.at))
    }

    fn find(&self, req: &PageRequest) -> Shown<'_> {
        let error_page = match self.resolve(req) {
            Resolution::Page(file) => match self.data.find(&file.id) {
                Some(at) => {
                    return Shown {
                        page: &self.pages[at],
                        at: Some(at),
                        status: 200,
                    };
                }
                None => None,
            },
            Resolution::NotFound { error_page } => error_page,
        };
        let page =
            error_page.and_then(|file| self.error_pages.iter().find(|page| page.id == file.id));
        Shown {
            page: page.unwrap_or(&self.not_found),
            at: None,
            status: 404,
        }
    }

    /// Pico's `evaluateRequestUrl`. A page named in the query comes first,
    /// as in `/?sub/page`.
    fn resolve(&self, req: &PageRequest) -> Resolution {
        let nowhere = || Resolution::NotFound {
            error_page: match self.tree.resolve_decoded("404") {
                Resolution::NotFound { error_page } => error_page,
                Resolution::Page(_) => None,
            },
        };
        let query = req.query.as_deref().unwrap_or("");
        let first = match query.split_once('&') {
            // With nothing before the `&`, PHP takes it all.
            Some(("", _)) | None => query,
            Some((first, _)) => first,
        };
        if !first.is_empty() && first != "0" && query != "0" && !first.contains('=') {
            let Ok(name) = percent_decode_str(first).decode_utf8() else {
                return nowhere();
            };
            return self.resolve_name(&name);
        }

        let path = req.path.split(['?', '#']).next().unwrap_or("");
        let name = path.trim_matches('/');
        if name.is_empty() || name == "index.php" || name == "0" {
            return self.tree.resolve("/");
        }
        // Without rewriting, Pico only ever sees requests for `index.php`.
        if self.cfg.rewrite_url == Some(false) {
            return nowhere();
        }
        self.tree.resolve(path)
    }

    fn resolve_name(&self, name: &str) -> Resolution {
        match name.trim_matches('/') {
            // To PHP this is no name at all.
            "0" => self.tree.resolve("/"),
            name => self.tree.resolve_decoded(name),
        }
    }

    fn show(&self, shown: &Shown, request: &Arc<Request>) -> Result<String> {
        let page = shown.page;
        if let Some(error) = self.data.error_text(page) {
            bail!("{error}");
        }
        let file = self.data.file_name(&page.id);
        let template = match page.meta.get("template").filter(|name| is_truthy(name)) {
            Some(name) => php::to_text(name)
                .ok_or_else(|| anyhow!("{file}: the template must be a name, not a list"))?,
            None => "index".into(),
        };
        let template = format!("{template}.twig");
        if !self.theme.has(&template) {
            bail!("{file}: the theme has no template \"{template}\"");
        }
        let context = self.variables(shown, request)?;
        self.theme
            .render(&template, context)
            .map_err(|e| anyhow!("themes/{}/{e}", self.cfg.theme))
    }

    /// Pico's `getTwigVariables`, and `is_front_page`, which themes made for
    /// other versions ask for.
    fn variables(&self, shown: &Shown, request: &Arc<Request>) -> Result<Value> {
        let html = match shown.at {
            Some(at) => request.content(at).map_err(|e| anyhow!(e))?,
            None => request.html(shown.page.body(), shown.page),
        };
        let (previous, next) = shown.at.map_or((None, None), |at| self.data.siblings(at));
        let own = [
            (
                "meta",
                match shown.at {
                    Some(at) => self.data.meta(at),
                    None => meta_value(shown.page),
                },
            ),
            ("content", Value::from_object(Content(html))),
            ("previous_page", request.page(previous)),
            ("current_page", request.page(shown.at)),
            ("next_page", request.page(next)),
            (
                "is_front_page",
                (shown.at.is_some() && shown.page.id == "index").into(),
            ),
        ];
        Ok(Value::from_pairs(
            request.variables().into_iter().chain(own),
        ))
    }
}

/// What `pico-theme.yml` says, with the site's own settings on top.
struct ThemeSettings {
    escapes: bool,
    meta: MetaOptions,
}

impl ThemeSettings {
    /// Pico's `loadTheme`. Puts the result into `cfg.raw` for themes.
    fn load(dir: &Path, cfg: &mut Config, warnings: &mut Vec<String>) -> Result<ThemeSettings> {
        let file = dir.join("pico-theme.yml");
        let mut theme = if file.is_file() {
            read_yaml_map(&file, warnings)?
        } else {
            Map::new()
        };

        let version = theme.shift_remove("api_version");
        let version = version
            .as_ref()
            .and_then(php::to_text)
            .and_then(|v| v.parse::<i64>().ok());
        if version.is_none_or(|version| version < API_VERSION) {
            warnings.push(format!(
                "{}: the theme is not made for version {API_VERSION} of Pico's themes; Pico \
                 itself would need the plugin PicoDeprecated for it",
                file.display()
            ));
        }

        let own_twig = theme.shift_remove("twig_config");
        let mut twig = Map::from_iter([
            ("debug".to_owned(), cfg.raw["debug"].clone()),
            ("cache".to_owned(), false.into()),
            ("auto_reload".to_owned(), Json::Null),
            ("autoescape".to_owned(), "html".into()),
            ("strict_variables".to_owned(), false.into()),
            ("charset".to_owned(), "utf-8".into()),
        ]);
        for name in ["autoescape", "strict_variables", "charset"] {
            if let Some(value) = own_twig.as_ref().and_then(|own| own.get(name))
                && !value.is_null()
            {
                twig[name] = value.clone();
            }
        }
        if let Json::Object(site) = &cfg.raw["twig_config"] {
            for (name, value) in site {
                if !twig.contains_key(name) {
                    warnings.push(format!(
                        "setting \"twig_config\": unknown option \"{name}\""
                    ));
                }
                twig.insert(name.clone(), value.clone());
            }
        }
        let escapes = check_twig_options(&mut twig, warnings)?;
        cfg.raw["twig_config"] = twig.into();

        let mut meta = MetaOptions::default();
        if let Some(Json::Object(headers)) = theme.shift_remove("meta") {
            for (name, key) in headers {
                let key = php::to_text(&key).ok_or_else(|| {
                    anyhow!(
                        "{}: the meta header \"{name}\" must have a name, not a list",
                        file.display()
                    )
                })?;
                if !meta.headers.iter().any(|(known, _)| *known == name) {
                    meta.headers.push((name, key));
                }
            }
        }

        // The site's own settings win.
        let mut merged = match cfg.raw["theme_config"].take() {
            Json::Object(site) => site,
            _ => Map::new(),
        };
        for (name, value) in theme {
            merged.entry(name).or_insert(value);
        }
        cfg.raw["theme_config"] = merged.into();
        Ok(ThemeSettings { escapes, meta })
    }
}

/// Refuses options which would change the page in a way that isn't here.
/// Returns whether templates escape.
fn check_twig_options(twig: &mut Map<String, Json>, warnings: &mut Vec<String>) -> Result<bool> {
    let escapes = match &twig["autoescape"] {
        Json::Bool(false) => false,
        Json::Bool(true) => true,
        Json::String(strategy) if strategy == "html" => true,
        other => bail!(
            "twig_config: autoescape {other} is not supported; it can be \"html\", true or false"
        ),
    };
    if escapes {
        twig["autoescape"] = "html".into();
    }
    if is_truthy(&twig["strict_variables"]) {
        warnings.push(
            "twig_config: strict_variables is not supported, so missing variables are empty \
             instead of an error"
                .into(),
        );
    }
    let is_utf8 = twig["charset"]
        .as_str()
        .is_some_and(|name| ["utf-8", "utf8"].contains(&name.to_ascii_lowercase().as_str()));
    if !is_utf8 {
        bail!(
            "twig_config: charset {} is not supported; it can only be utf-8",
            twig["charset"]
        );
    }
    Ok(escapes)
}

/// The folder of the theme, which must be inside `themes`.
fn theme_folder(root: &Path, name: &str) -> Result<PathBuf> {
    let themes = root.join("themes");
    let is_plain = !name.is_empty()
        && !name.contains(['\\', '\0'])
        && Path::new(name)
            .components()
            .all(|part| matches!(part, Component::Normal(_)));
    if !is_plain {
        bail!("setting \"theme\": \"{name}\" is not the name of a theme");
    }
    let dir = themes.join(name);
    let real = dir
        .canonicalize()
        .with_context(|| format!("setting \"theme\": there is no folder {}", dir.display()))?;
    let real_themes = themes
        .canonicalize()
        .with_context(|| format!("cannot read {}", themes.display()))?;
    if real == real_themes || !real.starts_with(&real_themes) {
        bail!("setting \"theme\": \"{name}\" leads to outside the folder themes");
    }
    Ok(dir)
}

/// `dir` as messages name it: from the site's folder if it is inside.
fn folder_name(root: &Path, dir: &Path) -> String {
    let dir = dir.strip_prefix(root).unwrap_or(dir).display().to_string();
    format!("{}/", dir.trim_end_matches('/'))
}

/// Pico's `getUrlFromPath` for the folder with assets.
fn assets_folder(root: &Path, config: &Json) -> String {
    let dir = Path::new(config["assets_dir"].as_str().unwrap_or("assets"));
    let names = |dir: &Path| -> Option<String> {
        let names: Option<Vec<&str>> = dir
            .components()
            .filter(|part| *part != Component::CurDir)
            .map(|part| match part {
                Component::Normal(name) => name.to_str(),
                _ => None,
            })
            .collect();
        names.map(|names| names.join("/"))
    };
    match dir.strip_prefix(root).ok().and_then(names) {
        Some(folder) if folder.is_empty() => String::new(),
        Some(folder) => format!("{folder}/"),
        None => {
            let name = dir.file_name().unwrap_or_default().to_string_lossy();
            format!("{name}/")
        }
    }
}

/// Pico's `getBaseUrl` for a site that sets none.
fn base_url(host: &str, https: bool) -> String {
    let (host, port) = split_host(host).unwrap_or(("localhost", None));
    let https = https || port == Some(443);
    let (scheme, usual) = if https { ("https", 443) } else { ("http", 80) };
    match port {
        Some(port) if port != usual => format!("{scheme}://{host}:{port}/"),
        _ => format!("{scheme}://{host}/"),
    }
}

/// The name and port of a `Host` header, if it is one.
fn split_host(host: &str) -> Option<(&str, Option<u16>)> {
    if host.len() > 255 {
        return None;
    }
    let (name, port) = match host.rfind(':') {
        Some(at) if !host[at..].contains(']') => (&host[..at], Some(&host[at + 1..])),
        _ => (host, None),
    };
    let port = match port {
        Some(port) if port.bytes().all(|b| b.is_ascii_digit()) => {
            Some(port.parse().ok().filter(|port| *port != 0)?)
        }
        Some(_) => return None,
        None => None,
    };
    let is_address = name
        .strip_prefix('[')
        .and_then(|name| name.strip_suffix(']'))
        .is_some_and(|address| address.parse::<Ipv6Addr>().is_ok());
    let is_name = name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b));
    (is_address || is_name).then_some((name, port))
}

fn built_in_page(opts: &MetaOptions) -> Result<Page> {
    let parsed = parse_page(NOT_FOUND, Path::new("404"), opts)?;
    Ok(Page::from_parts("404", NOT_FOUND, parsed))
}

/// A plain page which says what is wrong.
fn error_page(msg: &str) -> String {
    // It only fails for a very long text, which an error isn't.
    let escaped = escape(msg).unwrap_or_default();
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n    <meta charset=\"utf-8\">\n    \
         <title>Error 500</title>\n</head>\n<body>\n    <h1>Error 500</h1>\n    \
         <p>This page can't be shown.</p>\n    <pre>{escaped}</pre>\n</body>\n</html>\n"
    )
}
