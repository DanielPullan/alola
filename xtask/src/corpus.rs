//! Makes each page of the sample site with Pico and with Alola, theme by
//! theme, and compares them.

use std::collections::HashMap;
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};

use alola::content::Resolution;
use alola::site::{PageRequest, Site};
use anyhow::{Context, Result, bail};

use crate::compare::{Difference, Kind, Words, compare, is_empty, shows};
use crate::files::{Files, Linked};
use crate::known::Known;
use crate::pico::{Answer, HOST, PicoPages};
use crate::report::{OnPurpose, PageResult, Report, ThemeResult};
use crate::site::{SamplePage, SampleSite, Staged};

pub struct Corpus {
    pub site: SampleSite,
    /// The harness's own files. Each theme gets its copy of the site in the
    /// folder `stage` here, which the container sees.
    pub cache: PathBuf,
    /// Where Alola differs on purpose. These pages are no part of the themes'.
    pub known: Vec<Known>,
}

/// The name of Pico's default theme.
pub const DEFAULT: &str = "default";

/// How often Pico is asked for a page whose theme uses `random`.
pub const TRIES: usize = 8;

/// The same if all these answers are equal. A theme with 48 pages that pick one of two
/// things often has one that gives eight equal answers by chance, and the score would
/// change from run to run.
pub const MOST_TRIES: usize = 24;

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
    /// All pages are the same, but no page used some of the templates, or some
    /// can't be compared, as they are random.
    PartlyTested,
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

/// Whether a page shows all the words of its own text. `None` if it has none, or if
/// it can't be made.
fn shows_text(site: &Site, url: &str) -> Option<bool> {
    let page = alola_page(site, url);
    if page.error.is_some() {
        return None;
    }
    shows(&page.body, &page.content?)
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

/// Whether an error of Alola is about the text of the page itself, and not about
/// the theme.
fn is_about_page(reason: &str, site: &Site, url: &str) -> bool {
    match site.tree.resolve(url) {
        Resolution::Page(file) => reason.starts_with(&format!("content/{}.md:", file.id)),
        Resolution::NotFound { .. } => false,
    }
}

impl Corpus {
    pub fn stage(&self) -> PathBuf {
        self.cache.join("stage")
    }

    /// The pages that a theme can show.
    fn pages(&self, theme: &str, staged: &Staged) -> Vec<SamplePage> {
        let is_for = |page: &&SamplePage| {
            page.only.as_ref().is_none_or(|only| only == theme)
                && self.known.iter().all(|known| known.page != page.url)
        };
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
        let (mut results, mut on_purpose) = (Vec::new(), Vec::new());
        for (theme, staged) in themes.iter().zip(&staged) {
            results.push(self.run_theme(theme, staged, pico)?);
            if theme.name == DEFAULT {
                on_purpose = self.check_purpose(staged, pico)?;
            }
            // Both sides have to have seen the same all the time.
            staged.check()?;
        }
        Ok(Report::new(about, results, on_purpose))
    }

    fn run_theme(
        &self,
        theme: &ThemeFiles,
        staged: &Staged,
        pico: &dyn PicoPages,
    ) -> Result<ThemeResult> {
        // What it sees is what the container sees.
        let site = Site::load(&staged.root);
        let mut results = Vec::new();
        let mut asked = Vec::new();
        let mut linked = Linked::default();
        let words = self.words(&theme.name, &site, pico)?;
        // How many pages have other differences if these words count.
        let mut with_words = 0;
        let uses_random = staged.uses_random(&theme.name)?;
        for page in self.pages(&theme.name, staged) {
            let wanted = pico.page(&theme.name, &page.url)?;
            if wanted.status < 500 {
                linked.add_page(&page.url, &wanted.body);
            }
            let is_added = staged.templates.contains(&page);
            let differences = |words| self.differences(&page, &site, &wanted, &[], is_added, words);
            let all = words.is_some().then(|| differences(None));
            let mut differences = differences(words.as_ref());
            if all.is_some_and(|all| all != differences) {
                with_words += 1;
            }
            // A template with macros only, for example. This is no use of it.
            if is_added && differences.is_empty() && is_empty(&wanted.body) {
                continue;
            }
            // An error has nothing to do with the luck of the draw.
            let is_error = |found: &Difference| {
                matches!(
                    found.kind,
                    Kind::AlolaError | Kind::PicoError | Kind::Status
                )
            };
            let mut is_random = false;
            if uses_random && !differences.iter().any(is_error) {
                let others = self.other_answers(&theme.name, &page, &wanted, pico)?;
                for other in others.iter().filter(|other| other.status < 500) {
                    linked.add_page(&page.url, &other.body);
                }
                if !others.is_empty() {
                    let words = words.as_ref();
                    differences = self.differences(&page, &site, &wanted, &others, is_added, words);
                    is_random = differences.is_empty();
                }
            }
            let shows_text = match &site {
                Ok(site) if !is_added && page.status < 500 => shows_text(site, &page.url),
                _ => None,
            };
            results.push(PageResult {
                url: page.url.clone(),
                shows_text,
                is_broken: page.status >= 500,
                is_added,
                is_random,
                differences,
            });
            asked.push(page);
        }
        // If Alola can't use the theme, a page that is meant to fail says nothing.
        let mut shown = results
            .iter()
            .filter(|page| !page.is_broken && !page.has(Kind::PicoError))
            .peekable();
        if shown.peek().is_some() && shown.all(|page| page.has(Kind::AlolaError)) {
            for page in results.iter_mut().filter(|page| page.is_broken) {
                page.differences = vec![error(Kind::AlolaError, "", "as on all other pages")];
            }
        }
        let unused = match &site {
            Ok(site) => self.unused_templates(theme, staged, site, &asked)?,
            Err(_) => Vec::new(),
        };
        let mut files = match &site {
            Ok(_) => linked.compare(&theme.name, staged, pico)?,
            Err(_) => Files::default(),
        };
        files.is_random = uses_random;
        let mut result = ThemeResult::new(theme, results, unused, files, site.is_err());
        if with_words > 0 {
            let pages = match with_words {
                // How many is up to chance, and the report has to be the same each time.
                _ if uses_random => "some pages show".to_owned(),
                1 => "1 page shows".to_owned(),
                _ => format!("{with_words} pages show"),
            };
            result.notes.push(format!(
                "{pages} the error of the broken sample page, whose wording is not compared"
            ));
        }
        Ok(result)
    }

    /// The other pages that Pico gives if it is asked again. `first` is what it
    /// gave the first time.
    fn other_answers(
        &self,
        theme: &str,
        page: &SamplePage,
        first: &Answer,
        pico: &dyn PicoPages,
    ) -> Result<Vec<Answer>> {
        let mut others = Vec::new();
        for asked in 1..MOST_TRIES {
            if asked >= TRIES && !others.is_empty() {
                break;
            }
            let answer = pico.page(theme, &page.url)?;
            if answer != *first && !others.contains(&answer) {
                others.push(answer);
            }
        }
        Ok(others)
    }

    /// Looks whether Pico's default theme differs where it is meant to, and only
    /// in that way.
    fn check_purpose(&self, staged: &Staged, pico: &dyn PicoPages) -> Result<Vec<OnPurpose>> {
        let site = Site::load(&staged.root);
        let check = |known: &Known| {
            let mut pages = self.site.pages.iter();
            let page = pages.find(|page| page.url == known.page);
            let page = page.with_context(|| format!("pages.txt has no {}", known.page))?;
            let wanted = pico.page(DEFAULT, &page.url)?;
            Ok(OnPurpose {
                known: known.clone(),
                found: self.differences(page, &site, &wanted, &[], false, None),
            })
        };
        self.known.iter().map(check).collect()
    }

    /// What each side says about the page that can't be made. A theme can show
    /// it on any page, and it is not compared there either. `None` if one of
    /// them says nothing of the kind.
    fn words(
        &self,
        theme: &str,
        site: &Result<Site>,
        pico: &dyn PicoPages,
    ) -> Result<Option<Words>> {
        let broken = self.site.pages.iter().find(|page| page.status >= 500);
        let (Some(page), Ok(site)) = (broken, site) else {
            return Ok(None);
        };
        let wanted = pico.page(theme, &page.url)?;
        let Some(error) = alola_page(site, &page.url).error else {
            return Ok(None);
        };
        if wanted.status < 500 || !is_about_page(&error, site, &page.url) {
            return Ok(None);
        }
        // `Name\Of\ParseException: message`, and `content/broken.md:2: message`.
        let pico = wanted.body.split_once("ParseException: ");
        let alola = error.split_once(": ");
        Ok(pico.zip(alola).and_then(|((_, pico), (_, alola))| {
            let is_message = !pico.is_empty() && !alola.is_empty();
            is_message.then(|| Words {
                pico: pico.into(),
                alola: alola.into(),
            })
        }))
    }

    /// The differences of one page. `others` are Pico's other answers for a random
    /// one. If it `may_be_empty`, that is no error of Pico.
    fn differences(
        &self,
        page: &SamplePage,
        site: &Result<Site>,
        wanted: &Answer,
        others: &[Answer],
        may_be_empty: bool,
        words: Option<&Words>,
    ) -> Vec<Difference> {
        let got = match site {
            Ok(site) => Ok(alola_page(site, &page.url)),
            Err(e) => Err(format!("{e:#}")),
        };
        let reason = match &got {
            Ok(got) => got.error.as_ref(),
            Err(reason) => Some(reason),
        };
        if wanted.status >= 500 {
            if page.status >= 500
                && let Some(reason) = reason
            {
                // Neither can make it, and that is right.
                let site = site.as_ref();
                if site.is_ok_and(|site| is_about_page(reason, site, &page.url)) {
                    return Vec::new();
                }
                return vec![error(Kind::AlolaError, "", reason)];
            }
            let reason = format!("error {}: {}", wanted.status, wanted.body);
            return vec![error(Kind::PicoError, &reason, "")];
        }
        let got = match (&got, reason) {
            (Ok(got), None) => got,
            (_, reason) => {
                let reason = reason.map_or("", String::as_str);
                return vec![error(Kind::AlolaError, "", reason)];
            }
        };
        if is_empty(&wanted.body) && !may_be_empty {
            return vec![error(Kind::PicoError, "empty page", "")];
        }
        let mut all = Vec::new();
        if wanted.status != got.status {
            all.push(error(
                Kind::Status,
                &format!("status {}", wanted.status),
                &format!("status {}", got.status),
            ));
        }
        if let Some(other) = others.iter().find(|other| other.status != wanted.status) {
            let statuses = format!(
                "status {}, and {} at other times",
                wanted.status, other.status
            );
            let got = format!("status {}", got.status);
            all.push(error(Kind::Status, &statuses, &got));
        }
        let others: Vec<&str> = others.iter().map(|other| other.body.as_str()).collect();
        all.extend(compare(
            &wanted.body,
            &others,
            &got.body,
            got.content.as_deref(),
            words,
        ));
        all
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
        if pages.is_empty() {
            return Ok(Vec::new());
        }
        let probe = self.probe(theme, &staged.root)?;
        let folder = probe.0.join("themes").join(&theme.name);
        let mut failed = None;
        unused.retain(|name| {
            let is_used = || -> Result<bool> {
                let file = folder.join(name);
                let text = fs::read(&file)?;
                // Pico prints a list as `Array`, but a filter for text can't take one.
                fs::write(&file, "{{ [1]|upper }}")?;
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
