//! Makes each page of the sample site with Pico and with Alola, theme by
//! theme, and compares them.

use std::fmt::Write;
use std::path::PathBuf;

use alola::site::{PageRequest, Site};
use anyhow::{Context, Result};

use crate::compare::{Difference, Kind, compare};
use crate::known::Known;
use crate::pico::{HOST, PicoPages};
use crate::report::{PageResult, Report, ThemeResult};
use crate::site::{SamplePage, SampleSite};

pub struct Corpus {
    pub site: SampleSite,
    /// Where each theme gets its copy of the site. The container sees this
    /// folder.
    pub stage: PathBuf,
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
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// All pages are the same.
    Pass,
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

fn alola_page(site: &Site, url: &str) -> AlolaPage {
    let (path, query) = match url.split_once('?') {
        Some((path, query)) => (path, Some(query.to_owned())),
        None => (url, None),
    };
    let request = PageRequest {
        path: path.into(),
        query,
        host: HOST.into(),
        https: false,
    };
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

impl Corpus {
    /// The pages that a theme can show.
    fn pages(&self, theme: &str) -> impl Iterator<Item = &SamplePage> {
        let is_for = move |page: &&SamplePage| page.only.as_ref().is_none_or(|only| only == theme);
        self.site.pages.iter().filter(is_for)
    }

    /// Copies the site for each theme, so that the container can see it.
    pub fn prepare(&self, themes: &[ThemeFiles]) -> Result<()> {
        for theme in themes {
            self.stage(theme)?;
        }
        Ok(())
    }

    fn stage(&self, theme: &ThemeFiles) -> Result<PathBuf> {
        self.site
            .stage(&self.stage, &theme.name, &theme.dir)
            .with_context(|| format!("can't make the site for the theme \"{}\"", theme.name))
    }

    pub fn run(&self, themes: &[ThemeFiles], pico: &dyn PicoPages) -> Result<Report> {
        self.prepare(themes)?;
        let about = pico.about()?;
        let themes = themes
            .iter()
            .map(|theme| self.run_theme(theme, pico))
            .collect::<Result<_>>()?;
        Ok(Report::new(about, themes, &self.known))
    }

    fn run_theme(&self, theme: &ThemeFiles, pico: &dyn PicoPages) -> Result<ThemeResult> {
        // What it sees is what the container sees.
        let site = Site::load(&self.stage.join(&theme.name));
        let mut pages = Vec::new();
        for page in self.pages(&theme.name) {
            let url = &page.url;
            let wanted = pico.page(&theme.name, url)?;
            let error = |kind, pico: &str, alola: &str| {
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
            };
            let differences = if wanted.status >= 500 {
                let reason = format!("error {}: {}", wanted.status, wanted.body);
                vec![error(Kind::PicoError, &reason, "")]
            } else {
                match &site {
                    Err(e) => vec![error(Kind::AlolaError, "", &format!("{e:#}"))],
                    Ok(site) => {
                        let got = alola_page(site, url);
                        if let Some(reason) = got.error {
                            vec![error(Kind::AlolaError, "", &reason)]
                        } else {
                            let mut all = Vec::new();
                            if wanted.status != got.status {
                                all.push(error(
                                    Kind::Status,
                                    &format!("status {}", wanted.status),
                                    &format!("status {}", got.status),
                                ));
                            }
                            all.extend(compare(&wanted.body, &got.body, got.content.as_deref()));
                            all
                        }
                    }
                }
            };
            let known = |difference: &Difference| {
                let covers = |known: &Known| known.covers(&theme.name, url, difference);
                self.known.iter().position(covers)
            };
            pages.push(PageResult {
                url: url.clone(),
                differences: differences
                    .into_iter()
                    .map(|difference| (known(&difference), difference))
                    .collect(),
            });
        }
        Ok(ThemeResult::new(theme, pages))
    }

    /// Makes the pages with Alola alone. The second value is whether each has
    /// the status that `pages.txt` says.
    pub fn alola_only(&self, themes: &[ThemeFiles]) -> Result<(String, bool)> {
        let mut out = String::from(
            "Pages made by Alola alone. This checks the sample site. It is not a compatibility \
             score, as nothing was compared with Pico.\n",
        );
        let mut is_fine = true;
        for theme in themes {
            writeln!(out, "\nTheme {}", theme.name)?;
            let site = match Site::load(&self.stage(theme)?) {
                Ok(site) => site,
                Err(e) => {
                    writeln!(out, "  can't be used: {e:#}")?;
                    is_fine = false;
                    continue;
                }
            };
            let stage = format!("{}/", self.stage.display());
            for warning in &site.warnings {
                writeln!(out, "  warning: {}", warning.replace(&stage, ""))?;
            }
            let (mut count, mut wrong) = (0, 0);
            for page in &self.site.pages {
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
            is_fine &= wrong == 0;
        }
        Ok((out, is_fine))
    }
}
