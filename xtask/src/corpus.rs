//! Makes each page of the sample site with Pico and with Alola, theme by
//! theme, and compares them.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};

use alola::site::{PageRequest, Site};
use anyhow::{Context, Result, bail};
use minijinja::Value;

use crate::compare::{Difference, Kind, compare, is_empty};
use crate::known::Known;
use crate::pico::{HOST, PicoPages};
use crate::report::{PageResult, Report, ThemeResult};
use crate::site::{SamplePage, SampleSite, Staged, encode};

pub struct Corpus {
    pub site: SampleSite,
    /// The harness's own files. Each theme gets its copy of the site in the
    /// folder `stage` here, which the container sees.
    pub cache: PathBuf,
    pub known: Vec<Known>,
}

/// A theme that is ready to use.
#[derive(Debug, Clone)]
pub struct ThemeFiles {
    pub name: String,
    pub dir: PathBuf,
    pub commit: Option<String>,
    /// Whether it is ours. It is made for Alola, so it says nothing about the
    /// themes out there, and has no part in the score.
    pub is_own: bool,
    /// Whether the pages are in the order of their names, and not by date.
    pub by_name: bool,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// All pages are the same.
    Pass,
    /// All pages are the same, but no page used some of the templates.
    PartlyTested,
    /// Some pages differ, but only in ways that are meant to be.
    KnownDiff,
    Diff,
    /// Alola can't use the theme, or can't make one of the pages.
    TranslateError,
    /// Pico can't use the theme either, so there is nothing to compare.
    NotScored,
}

pub fn status_name(status: Status) -> &'static str {
    match status {
        Status::Pass => "pass",
        Status::PartlyTested => "partly_tested",
        Status::KnownDiff => "known_diff",
        Status::Diff => "diff",
        Status::TranslateError => "translate_error",
        Status::NotScored => "not_scored",
    }
}

/// How Alola answers.
struct AlolaPage {
    status: u16,
    body: String,
    error: Option<String>,
    /// The page's own text as HTML.
    content: Option<String>,
}

fn request(url: &str) -> PageRequest {
    let (path, query) = match url.split_once('?') {
        Some((path, query)) => (path, Some(query.to_owned())),
        None => (url, None),
    };
    PageRequest {
        path: path.into(),
        query,
        host: HOST.into(),
        https: false,
    }
}

fn alola_page(site: &Site, url: &str) -> AlolaPage {
    let request = request(url);
    let response = site.handle(&request);
    let content = site
        .context(&request)
        .and_then(|v| Ok(v.get_attr("content")?));
    AlolaPage {
        status: response.status,
        body: response.body,
        error: response.error,
        content: content.ok().map(|content| content.to_string()),
    }
}

/// An error, or another status, as a difference.
fn error(kind: Kind, pico: &str, alola: &str) -> Difference {
    let side = |text: &str| match text {
        "" => Vec::new(),
        text => vec![text.to_owned()],
    };
    Difference {
        kind,
        place: String::new(),
        pico: side(pico),
        alola: side(alola),
    }
}

impl Corpus {
    pub fn stage(&self) -> PathBuf {
        self.cache.join("stage")
    }

    /// The pages that a theme can show.
    fn pages(&self, theme: &str, staged: &Staged) -> Vec<SamplePage> {
        let is_for = |page: &&SamplePage| page.only.as_ref().is_none_or(|only| only == theme);
        let own = self.site.pages.iter().filter(is_for);
        own.chain(&staged.templates).cloned().collect()
    }

    /// Copies the site for each theme, so that the container can see it.
    pub fn prepare(&self, themes: &[ThemeFiles]) -> Result<Vec<Staged>> {
        // They would get the same folder. Some file systems don't tell `A`
        // from `a`.
        let mut names: HashMap<String, &str> = HashMap::new();
        for theme in themes {
            if let Some(other) = names.insert(theme.name.to_lowercase(), &theme.name) {
                bail!(
                    "the name of a theme is there twice: \"{other}\" and \"{}\". The names in \
                     themes.txt can be changed",
                    theme.name
                );
            }
        }
        let staged = themes
            .iter()
            .map(|theme| {
                let staged = self.site.stage(&self.stage(), theme)?;
                staged.check()?;
                Ok(staged)
            })
            .zip(themes)
            .map(|(staged, theme): (Result<Staged>, _)| {
                staged.with_context(|| {
                    format!("can't make the site for the theme \"{}\"", theme.name)
                })
            })
            .collect::<Result<_>>()?;
        // Sites of an earlier run may be there, but nothing else.
        for entry in fs::read_dir(self.stage())? {
            let name = entry?.file_name();
            let is_ours = |b: &u8| b.is_ascii_alphanumeric() || b"._-".contains(b);
            if !name.as_encoded_bytes().iter().all(is_ours) {
                bail!(
                    "{} is not from this harness; remove it and find out what made it",
                    self.stage().join(name).display()
                );
            }
        }
        Ok(staged)
    }

    pub fn run(&self, themes: &[ThemeFiles], pico: &dyn PicoPages) -> Result<Report> {
        let staged = self.prepare(themes)?;
        let about = pico.about()?;
        let mut results = Vec::new();
        for (theme, staged) in themes.iter().zip(&staged) {
            results.push(self.run_theme(theme, staged, pico)?);
            // Both sides have to have seen the same all the time.
            staged.check()?;
        }
        Ok(Report::new(about, results, &self.known))
    }

    fn run_theme(
        &self,
        theme: &ThemeFiles,
        staged: &Staged,
        pico: &dyn PicoPages,
    ) -> Result<ThemeResult> {
        // What it sees is what the container sees.
        let site = Site::load(&staged.root);
        let pages = self.pages(&theme.name, staged);
        let mut results = Vec::new();
        for page in &pages {
            let differences = self.differences(theme, page, &site, pico)?;
            results.push(PageResult {
                url: page.url.clone(),
                is_broken: page.status >= 500,
                differences,
            });
        }
        let unused = match &site {
            Ok(site) => self.unused_templates(theme, staged, site, &pages)?,
            Err(_) => Vec::new(),
        };
        Ok(ThemeResult::new(theme, results, unused, site.is_err()))
    }

    /// The differences of one page, each with its place in the list of known
    /// ones.
    fn differences(
        &self,
        theme: &ThemeFiles,
        page: &SamplePage,
        site: &Result<Site>,
        pico: &dyn PicoPages,
    ) -> Result<Vec<(Option<usize>, Difference)>> {
        let url = &page.url;
        let wanted = pico.page(&theme.name, url)?;
        let got = site.as_ref().map(|site| (site, alola_page(site, url)));
        let mut by_hidden_page = Vec::new();
        let differences = if wanted.status >= 500 {
            match &got {
                // Neither can make it, and that is right.
                Ok((_, got)) if page.status >= 500 && got.error.is_some() => Vec::new(),
                _ => {
                    let reason = format!("error {}: {}", wanted.status, wanted.body);
                    vec![error(Kind::PicoError, &reason, "")]
                }
            }
        } else if is_empty(&wanted.body) {
            vec![error(Kind::PicoError, "empty page", "")]
        } else {
            match &got {
                Err(e) => vec![error(Kind::AlolaError, "", &format!("{e:#}"))],
                Ok((site, got)) => {
                    if let Some(reason) = &got.error {
                        vec![error(Kind::AlolaError, "", reason)]
                    } else {
                        let mut all = Vec::new();
                        if wanted.status != got.status {
                            all.push(error(
                                Kind::Status,
                                &format!("status {}", wanted.status),
                                &format!("status {}", got.status),
                            ));
                        }
                        let content = got.content.as_deref();
                        all.extend(compare(&wanted.body, &got.body, content));
                        if !all.is_empty()
                            && got.status == 404
                            && let Some(html) = self.with_hidden_page(theme, site, url)?
                        {
                            by_hidden_page = compare(&html, &got.body, content);
                        }
                        all
                    }
                }
            }
        };
        let known = |difference: &Difference| {
            let by_hidden_page = by_hidden_page.contains(difference);
            let covers = |known: &Known| known.covers(&theme.name, url, difference, by_hidden_page);
            self.known.iter().position(covers)
        };
        Ok(differences
            .into_iter()
            .map(|difference| (known(&difference), difference))
            .collect())
    }

    /// Alola's 404 page for a hidden page, with that page as `current_page`, as
    /// Pico has it. `None` if the address is not that of a hidden page. What
    /// differs from Alola's real page has this one cause.
    fn with_hidden_page(
        &self,
        theme: &ThemeFiles,
        site: &Site,
        url: &str,
    ) -> Result<Option<String>> {
        let id = url.trim_matches('/');
        let file = site.root.join("content").join(format!("{id}.md"));
        if !id.split('/').any(|part| part.starts_with('_')) || !file.is_file() {
            return Ok(None);
        }
        // Alola never gives a hidden page to templates. So it is taken from a
        // copy of the site, in which it can be seen.
        let probe = self.probe(theme, &site.root)?;
        fs::copy(&file, probe.0.join("content/corpus-hidden.md"))?;
        let twin = Site::load(&probe.0)?.context(&request("/corpus-hidden"))?;
        let twin = twin.get_attr("current_page")?;
        let request = request(url);
        let mut page: BTreeMap<&str, Value> = BTreeMap::new();
        for name in [
            "title",
            "description",
            "author",
            "time",
            "date",
            "date_formatted",
            "raw_content",
            "meta",
        ] {
            page.insert(name, twin.get_attr(name)?);
        }
        let address = format!("http://{HOST}/{}", encode(id));
        page.insert("id", id.into());
        page.insert("url", address.into());
        page.insert("hidden", true.into());
        page.insert("previous_page", ().into());
        page.insert("next_page", ().into());

        let context = site.context(&request)?;
        let template = context.get_attr("meta")?.get_attr("template")?;
        let template = match template.as_str() {
            Some(name) if !name.is_empty() => format!("{name}.twig"),
            _ => "index.twig".into(),
        };
        let mut variables: BTreeMap<String, Value> = BTreeMap::new();
        for name in context.try_iter()? {
            variables.insert(name.to_string(), context.get_item(&name)?);
        }
        variables.insert("current_page".into(), Value::from_pairs(page));
        // If this fails, nothing is known.
        let html = site.theme.render(&template, Value::from_pairs(variables));
        Ok(html.ok())
    }

    /// Templates that none of the pages used. An `include` can depend on
    /// anything, so this puts an error into one after the other, and looks
    /// whether a page has it.
    fn unused_templates(
        &self,
        theme: &ThemeFiles,
        staged: &Staged,
        site: &Site,
        pages: &[SamplePage],
    ) -> Result<Vec<String>> {
        let mut unused = staged.theme_templates(&theme.name);
        let works = |page: &&SamplePage| site.handle(&request(&page.url)).error.is_none();
        let pages: Vec<&SamplePage> = pages.iter().filter(works).collect();
        let probe = self.probe(theme, &staged.root)?;
        let folder = probe.0.join("themes").join(&theme.name);
        let mut failed = None;
        unused.retain(|name| {
            let is_used = || -> Result<bool> {
                let file = folder.join(name);
                let text = fs::read(&file)?;
                // A list can't be printed.
                fs::write(&file, "{{ [1] }}")?;
                let site = Site::load(&probe.0)?;
                fs::write(&file, text)?;
                let fails = |page: &&SamplePage| site.handle(&request(&page.url)).error.is_some();
                Ok(pages.iter().any(fails))
            };
            match is_used() {
                Ok(is_used) => !is_used,
                Err(e) => {
                    failed.get_or_insert(e.context(format!("looking for uses of {name}")));
                    true
                }
            }
        });
        match failed {
            Some(e) => Err(e),
            None => Ok(unused),
        }
    }

    /// A copy of a staged site that can be changed. It is outside of the folder
    /// that the container sees.
    fn probe(&self, theme: &ThemeFiles, root: &Path) -> Result<Probe> {
        let probe = Probe(self.cache.join("probe"));
        if probe.0.exists() {
            fs::remove_dir_all(&probe.0)?;
        }
        copy_folder(root, &probe.0)
            .with_context(|| format!("can't copy the site for the theme \"{}\"", theme.name))?;
        Ok(probe)
    }

    /// Makes the pages with Alola alone. The second value is whether each has
    /// the status that `pages.txt` says.
    pub fn alola_only(&self, themes: &[ThemeFiles]) -> Result<(String, bool)> {
        let mut out = String::from(
            "Pages made by Alola alone. This checks the sample site. It is not a compatibility \
             score, as nothing was compared with Pico.\n",
        );
        let mut is_fine = true;
        let all = self.prepare(themes)?;
        for (theme, staged) in themes.iter().zip(&all) {
            writeln!(out, "\nTheme {}", theme.name)?;
            let site = match Site::load(&staged.root) {
                Ok(site) => site,
                Err(e) => {
                    writeln!(out, "  can't be used: {e:#}")?;
                    is_fine = false;
                    continue;
                }
            };
            let stage = format!("{}/", self.stage().display());
            for warning in &site.warnings {
                writeln!(out, "  warning: {}", warning.replace(&stage, ""))?;
            }
            let (mut count, mut wrong) = (0, 0);
            for page in self.site.pages.iter().chain(&staged.templates) {
                if let Some(only) = page.only.as_ref().filter(|only| **only != theme.name) {
                    writeln!(
                        out,
                        "  ---  {}  left out, only for the theme {only}",
                        page.url
                    )?;
                    continue;
                }
                let got = alola_page(&site, &page.url);
                count += 1;
                write!(out, "  {}  {}", got.status, page.url)?;
                if got.status != page.status {
                    wrong += 1;
                    write!(out, "  expected {}", page.status)?;
                }
                if let Some(error) = got.error {
                    write!(out, "  {error}")?;
                }
                out.push('\n');
            }
            writeln!(out, "  {count} pages, {wrong} with an unexpected status")?;
            let pages = self.pages(&theme.name, staged);
            let unused = self.unused_templates(theme, staged, &site, &pages)?;
            if !unused.is_empty() {
                writeln!(out, "  no page uses {}", unused.join(", "))?;
            }
            is_fine &= wrong == 0;
        }
        Ok((out, is_fine))
    }
}

/// A folder that is gone afterwards.
struct Probe(PathBuf);

impl Drop for Probe {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Only for staged sites, which hold nothing but plain files and folders.
fn copy_folder(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let to = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_folder(&entry.path(), &to)?;
        } else {
            fs::copy(entry.path(), to)?;
        }
    }
    Ok(())
}
