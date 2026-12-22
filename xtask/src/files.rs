//! The files that pages link to, such as style sheets, scripts and pictures:
//! whether visitors get them from Alola as they did from Pico.
//!
//! With Pico, a web server sends the files, by the rules of the `.htaccess` that
//! comes with Pico. The container has no such server. So the rules are followed
//! here, and real Pico is only asked for what they hand on to it.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::sync::Arc;

use alola::server::quiet_router;
use alola::site::Site;
use anyhow::{Context, Result};
use arc_swap::ArcSwap;
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::Request;
use percent_encoding::{AsciiSet, CONTROLS, percent_decode_str, utf8_percent_encode};
use scraper::Html;
use scraper::node::Element;
use tower::ServiceExt;

use crate::pico::{HOST, PicoPages};
use crate::site::Staged;

/// What a browser encodes in a path, if the page has it bare.
const BARE: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'<')
    .add(b'>')
    .add(b'\\')
    .add(b'^')
    .add(b'`')
    .add(b'{')
    .add(b'|')
    .add(b'}');

/// Elements that load what they name, and are no links to other pages.
const LOADS: &[&str] = &[
    "audio", "embed", "iframe", "img", "input", "object", "script", "source", "track", "video",
];

/// What a `<link>` can be that is a file.
const FILE_RELS: &[&str] = &[
    "apple-touch-icon",
    "apple-touch-icon-precomposed",
    "icon",
    "manifest",
    "mask-icon",
    "modulepreload",
    "preload",
    "stylesheet",
];

/// Where files are. Any address below these is one, whatever names it.
const FOLDERS: &[&str] = &["/assets/", "/plugins/", "/themes/"];

/// A file that isn't the same on both sides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDifference {
    /// The address, without the host.
    pub file: String,
    /// The first page or style sheet that names it.
    pub named_in: String,
    pub pico: String,
    pub alola: String,
}

/// What one theme's pages link to on the site.
#[derive(Debug, Default)]
pub struct Files {
    /// Files that both send, with the same bytes.
    pub there: usize,
    /// No files, but pages that both make, with the same status. The pages themselves
    /// aren't compared here.
    pub pages: usize,
    /// Neither has them. Mostly the theme wants something the sample site lacks.
    pub missing: BTreeSet<String>,
    /// Folders without an `index.html`. A web server refuses to list them, with 403,
    /// and Alola says 404.
    pub folders: BTreeSet<String>,
    /// All other differences.
    pub different: Vec<FileDifference>,
    /// Whether the theme picks some at random, so that the counts are up to chance.
    pub is_random: bool,
}

impl Files {
    pub fn linked(&self) -> usize {
        [
            self.there,
            self.pages,
            self.missing.len(),
            self.folders.len(),
            self.different.len(),
        ]
        .iter()
        .sum()
    }
}

/// What Pico's `.htaccess` makes of an address.
#[derive(Debug, PartialEq, Eq)]
enum Rule {
    /// The web server sends this file, named from the site's folder.
    File(String),
    /// It refuses to list a folder.
    Folder,
    /// Pico answers.
    Pico,
}

fn rule(staged: &Staged, path: &str) -> Rule {
    let path = percent_decode_str(path).decode_utf8_lossy();
    let path = path.trim_start_matches('/');
    let first = path.split('/').next().unwrap_or("");
    let is_internal = matches!(
        first,
        "config"
            | "content"
            | "vendor"
            | "CHANGELOG.md"
            | "composer.json"
            | "composer.lock"
            | "composer.phar"
    );
    let is_hidden = path
        .split('/')
        .any(|name| name.starts_with('.') && name != ".well-known");
    if is_internal || is_hidden {
        return Rule::Pico;
    }
    let name = path.trim_end_matches('/');
    // The names are compared to the letter, as on a server with Linux.
    if staged.has_file(name) {
        // A file has no `/` at its end.
        if name == path {
            return Rule::File(name.to_owned());
        }
    } else if staged.has_folder(name) {
        let index = format!("{name}/index.html");
        return if staged.has_file(&index) {
            Rule::File(index)
        } else {
            Rule::Folder
        };
    }
    Rule::Pico
}

/// Gathers the addresses of one theme's pages, and then compares.
#[derive(Default)]
pub struct Linked {
    /// Each with where it was seen first.
    all: BTreeMap<String, String>,
}

impl Linked {
    /// Takes the files that the page `url` names.
    pub fn add_page(&mut self, url: &str, html: &str) {
        let own = url.split('?').next().unwrap_or(url);
        for file in page_files(own, html) {
            self.all.entry(file).or_insert_with(|| url.to_owned());
        }
    }

    pub fn compare(self, theme: &str, staged: &Staged, pico: &dyn PicoPages) -> Result<Files> {
        let alola = AlolaFiles::new(Site::load(&staged.root)?)?;
        let mut files = Files::default();
        let mut seen: BTreeSet<String> = self.all.keys().cloned().collect();
        let mut waiting: Vec<(String, String)> = self.all.into_iter().collect();
        while let Some((file, named_in)) = waiting.pop() {
            let (status, body) = alola.get(&file)?;
            let mut differs = |pico: String, alola: String| {
                files.different.push(FileDifference {
                    file: file.clone(),
                    named_in: named_in.clone(),
                    pico,
                    alola,
                });
            };
            let got = format!("status {status}");
            match rule(staged, &file) {
                Rule::File(name) => {
                    let wanted = fs::read(staged.root.join(&name))?;
                    if status != 200 {
                        differs("status 200".into(), got);
                    } else if body != wanted {
                        differs("the file".into(), "something else".into());
                    } else {
                        files.there += 1;
                    }
                    if name.ends_with(".css") {
                        let style = String::from_utf8_lossy(&wanted);
                        for other in style_files(&file, &style) {
                            if seen.insert(other.clone()) {
                                waiting.push((other, file.clone()));
                            }
                        }
                    }
                }
                Rule::Folder if status == 404 => {
                    files.folders.insert(file);
                }
                Rule::Folder if status == 403 => {
                    files.missing.insert(file);
                }
                Rule::Folder => differs("status 403".into(), got),
                Rule::Pico => {
                    let wanted = pico.page(theme, &file)?.status;
                    if wanted != status {
                        differs(format!("status {wanted}"), got);
                    } else if status == 200 {
                        files.pages += 1;
                    } else {
                        files.missing.insert(file);
                    }
                }
            }
        }
        files.different.sort_by(|a, b| a.file.cmp(&b.file));
        Ok(files)
    }
}

/// `alola serve` without the network.
struct AlolaFiles {
    router: Router,
    runtime: tokio::runtime::Runtime,
}

impl AlolaFiles {
    fn new(site: Site) -> Result<AlolaFiles> {
        Ok(AlolaFiles {
            router: quiet_router(Arc::new(ArcSwap::from_pointee(site))),
            runtime: tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?,
        })
    }

    fn get(&self, path: &str) -> Result<(u16, Vec<u8>)> {
        let request = Request::get(path).header("Host", HOST).body(Body::empty());
        let request = request.with_context(|| format!("can't ask Alola for {path}"))?;
        self.runtime.block_on(async {
            let response = self.router.clone().oneshot(request).await?;
            let status = response.status().as_u16();
            let body = to_bytes(response.into_body(), usize::MAX).await?;
            Ok((status, body.to_vec()))
        })
    }
}

/// The addresses of files on this site which a page names. `own` is the page's
/// path.
fn page_files(own: &str, html: &str) -> BTreeSet<String> {
    let document = Html::parse_document(html);
    let elements = || document.tree.values().filter_map(|node| node.as_element());
    // All addresses start there if a page says so.
    let base = elements()
        .find(|element| element.name() == "base")
        .and_then(|element| resolve(own, element.attr("href")?));
    let base = base.as_deref().unwrap_or(own);

    let mut found = BTreeSet::new();
    for element in elements() {
        for (link, is_file) in links(element) {
            found.extend(resolve(base, &link).filter(|path| is_file || is_in_folder(path)));
        }
        if let Some(style) = element.attr("style") {
            found.extend(style_files(base, style));
        }
    }
    for node in document.tree.nodes() {
        let is_style = |node: &scraper::Node| {
            node.as_element()
                .is_some_and(|element| element.name() == "style")
        };
        if let Some(text) = node.value().as_text()
            && node.parent().is_some_and(|parent| is_style(parent.value()))
        {
            found.extend(style_files(base, text));
        }
    }
    found
}

fn is_in_folder(path: &str) -> bool {
    FOLDERS
        .iter()
        .any(|folder| path.starts_with(folder) && path != *folder)
}

/// What an element names, and whether that has to be a file.
fn links(element: &Element) -> Vec<(String, bool)> {
    let name = element.name();
    let loads = LOADS.contains(&name)
        || name == "link"
            && element.attr("rel").is_some_and(|rel| {
                rel.split_ascii_whitespace()
                    .any(|rel| FILE_RELS.contains(&&*rel.to_ascii_lowercase()))
            });
    let mut links = Vec::new();
    for (attr, value) in element.attrs() {
        match attr {
            "src" | "poster" | "data" | "href" | "background" => {
                links.push((value.to_owned(), loads || attr == "background"));
            }
            "srcset" => {
                let each = value.split(',');
                let each = each.filter_map(|part| part.split_ascii_whitespace().next());
                links.extend(each.map(|link| (link.to_owned(), true)));
            }
            // Pictures for previews of links, and those that scripts load.
            "content" | "data-src" | "data-background" => links.push((value.to_owned(), false)),
            _ => {}
        }
    }
    links
}

/// The files that a style sheet at `own` names.
fn style_files(own: &str, style: &str) -> BTreeSet<String> {
    let mut parts = style.split("/*");
    let mut bare = parts.next().unwrap_or("").to_owned();
    for part in parts {
        bare.push(' ');
        bare.push_str(part.split_once("*/").map_or("", |(_, after)| after));
    }
    // It has the same length, so places in it are the same.
    let lower = bare.to_ascii_lowercase();
    let mut found = BTreeSet::new();
    for (at, mark) in lower.match_indices("url(") {
        let rest = bare[at + mark.len()..].trim_start();
        let link = match rest.chars().next() {
            Some(quote @ ('"' | '\'')) => rest[1..].split(quote).next(),
            _ => rest.split(')').next(),
        };
        found.extend(link.and_then(|link| resolve(own, link)));
    }
    for (at, mark) in lower.match_indices("@import") {
        let rest = bare[at + mark.len()..].trim_start();
        if let Some(quote @ ('"' | '\'')) = rest.chars().next() {
            let link = rest[1..].split(quote).next();
            found.extend(link.and_then(|link| resolve(own, link)));
        }
    }
    found
}

/// The path that `link` means on a page with the path `own`, without what
/// follows `?` or `#`. `None` if it leads elsewhere, or nowhere else.
fn resolve(own: &str, link: &str) -> Option<String> {
    let link = link.trim();
    let link = link.split(['?', '#']).next()?;
    let own_host = |link: &'_ str| {
        let rest = link.strip_prefix("http:").unwrap_or(link);
        let rest = rest.strip_prefix("//")?.strip_prefix(HOST)?;
        (rest.is_empty() || rest.starts_with('/')).then(|| rest.to_owned())
    };
    let path = if let Some(path) = own_host(link) {
        path
    } else if link.starts_with("//") || has_scheme(link) || link.is_empty() {
        return None;
    } else if link.starts_with('/') {
        link.to_owned()
    } else {
        let folder = own.rsplit_once('/').map_or("", |(folder, _)| folder);
        format!("{folder}/{link}")
    };
    let mut names: Vec<&str> = Vec::new();
    let mut parts = path.split('/').skip(1).peekable();
    while let Some(part) = parts.next() {
        let is_last = parts.peek().is_none();
        match part {
            "." | ".." => {
                if part == ".." {
                    names.pop();
                }
                if is_last {
                    names.push("");
                }
            }
            part => names.push(part),
        }
    }
    let path = format!("/{}", names.join("/"));
    Some(utf8_percent_encode(&path, BARE).to_string())
}

fn has_scheme(link: &str) -> bool {
    link.split_once(':').is_some_and(|(scheme, _)| {
        scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_files_of_a_page() {
        let html = r#"<head><link rel="canonical" href="http://127.0.0.1:8421/a">
            <link rel="Shortcut icon" href="favicon.ico"><link rel=stylesheet href="//other.example/x.css">
            <style>/* url(no.png) */ body { background: URL( 'bg one.png' ) } @import "more.css";</style></head>
            <a href="/about">a</a><a href="/assets/a.pdf#page=2">b</a>
            <img src="../c.jpg?v=1" srcset="d.jpg 1x, /e.jpg 2x"><img src=""><img src="data:image/png;base64,AA">
            <p style="background: url(http://127.0.0.1:8421/themes/t/f.png)"></p>"#;
        let found: Vec<String> = page_files("/guides/first", html).into_iter().collect();
        assert_eq!(
            found,
            [
                "/assets/a.pdf",
                "/c.jpg",
                "/e.jpg",
                "/guides/bg%20one.png",
                "/guides/d.jpg",
                "/guides/favicon.ico",
                "/guides/more.css",
                "/themes/t/f.png",
            ]
        );
        let html = r#"<base href="http://127.0.0.1:8421/"><script src="x.js"></script>"#;
        assert!(page_files("/guides/first", html).contains("/x.js"));
    }

    #[test]
    fn follows_the_rules_of_picos_htaccess() {
        let root = tempfile::tempdir().unwrap();
        let theme = root.path().join("theme");
        fs::create_dir_all(theme.join("img")).unwrap();
        for name in ["a.css", ".b.css", "img/c.png"] {
            fs::write(theme.join(name), "").unwrap();
        }
        let site = crate::site::SampleSite {
            dir: root.path().join("site"),
            pages: Vec::new(),
        };
        let theme = crate::corpus::ThemeFiles {
            name: "t".into(),
            dir: theme,
            commit: None,
            is_own: false,
            by_name: false,
            notes: Vec::new(),
        };
        let staged = site.stage(&root.path().join("stage"), &theme).unwrap();
        let file = |name: &str| Rule::File(name.into());
        for (path, wanted) in [
            ("/themes/t/a.css", file("themes/t/a.css")),
            ("/themes/t/%61.css", file("themes/t/a.css")),
            ("/themes/t/A.css", Rule::Pico),
            ("/themes/t/a.css/", Rule::Pico),
            ("/themes/t/.b.css", Rule::Pico),
            ("/themes/t/img/", Rule::Folder),
            ("/themes/t/img", Rule::Folder),
            ("/themes/t/none.css", Rule::Pico),
            ("/config/zz-corpus.yml", Rule::Pico),
        ] {
            assert_eq!(rule(&staged, path), wanted, "{path}");
        }
    }
}
