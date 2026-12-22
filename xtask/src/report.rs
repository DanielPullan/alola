//! The result of a run, as `corpus/report.json` and as a table.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use crate::compare::{Difference, Kind};
use crate::corpus::{DEFAULT, Status, ThemeFiles, status_name};
use crate::files::Files;
use crate::known::Known;

/// See `Files`.
#[derive(Default)]
struct FileCounts {
    there: usize,
    pages: usize,
    missing: usize,
    folders: usize,
    different: usize,
}

/// How many differences of one theme the report writes out.
const WRITTEN_OUT: usize = 200;

/// The pages of the sample site that try out Markdown.
const MARKDOWN_PAGES: &str = "/markdown/";

/// How long the last column of the table may get, in characters.
const DETAIL: usize = 160;

#[derive(Debug)]
pub struct PageResult {
    pub url: String,
    /// Whether neither side should be able to make it.
    pub is_broken: bool,
    /// Whether the harness made it for one of the theme's templates.
    pub is_added: bool,
    /// Whether Pico gives another page each time, and what stays the same in it is
    /// the same here. Then it has no differences, and is not the same either.
    pub is_random: bool,
    /// Whether the theme shows all the words of the page's own text. `None` if there
    /// are none.
    pub shows_text: Option<bool>,
    pub differences: Vec<Difference>,
}

impl PageResult {
    fn is_same(&self) -> bool {
        self.differences.is_empty() && !self.is_random
    }

    fn is_different(&self) -> bool {
        !self.differences.is_empty()
    }

    pub fn has(&self, kind: Kind) -> bool {
        self.differences.iter().any(|d| d.kind == kind)
    }
}

#[derive(Debug)]
pub struct ThemeResult {
    pub name: String,
    pub commit: Option<String>,
    pub is_own: bool,
    /// What to know about the result, such as files that were left out.
    pub notes: Vec<String>,
    pub status: Status,
    /// The first difference, or an empty text.
    pub detail: String,
    pub pages: Vec<PageResult>,
    /// Templates that no page used.
    pub unused: Vec<String>,
    /// The files that its pages link to.
    pub files: Files,
    /// Whether Alola can't use the theme at all.
    pub is_refused: bool,
}

impl ThemeResult {
    pub fn new(
        theme: &ThemeFiles,
        pages: Vec<PageResult>,
        unused: Vec<String>,
        files: Files,
        is_refused: bool,
    ) -> ThemeResult {
        // A theme that only shows a page made for a template, such as its feed,
        // can't show a site.
        let mut own = pages.iter().filter(|p| !p.is_broken && !p.is_added);
        let status = if own.all(|page| page.has(Kind::PicoError)) {
            Status::NotScored
        } else if pages.iter().any(|page| page.has(Kind::AlolaError)) {
            Status::TranslateError
        } else if pages.iter().any(PageResult::is_different) {
            Status::Diff
        } else if !unused.is_empty() || pages.iter().any(|page| page.is_random) {
            Status::PartlyTested
        } else {
            Status::Pass
        };
        let all = || {
            let of_page = |page: &'_ PageResult| {
                let url = page.url.clone();
                let all = page.differences.clone();
                all.into_iter().map(move |d| (url.clone(), d))
            };
            pages.iter().flat_map(of_page)
        };
        // What stops a theme comes before what only looks different.
        let first = all()
            .find(|(_, d)| status == Status::TranslateError && d.kind == Kind::AlolaError)
            .or_else(|| all().next());
        let detail = first.map_or(String::new(), |(url, difference)| match difference.kind {
            Kind::AlolaError => format!("{url}: {}", difference.alola.join(" ")),
            Kind::PicoError => format!("{url}: Pico has an {}", difference.pico.join(" ")),
            kind => format!("{url} ({}): {difference}", kind.name()),
        });
        ThemeResult {
            name: theme.name.clone(),
            commit: theme.commit.clone(),
            is_own: theme.is_own,
            notes: theme.notes.clone(),
            status,
            detail,
            pages,
            unused,
            files,
            is_refused,
        }
    }

    /// Whether only the Markdown differs.
    fn is_markdown_only(&self) -> bool {
        self.status != Status::NotScored && self.kinds().keys().eq([&Kind::Markdown])
    }

    /// How many differences of each kind there are.
    fn kinds(&self) -> BTreeMap<Kind, usize> {
        let mut kinds = BTreeMap::new();
        for difference in self.pages.iter().flat_map(|page| &page.differences) {
            *kinds.entry(difference.kind).or_default() += 1;
        }
        kinds
    }

    fn same(&self) -> usize {
        self.pages.iter().filter(|page| page.is_same()).count()
    }

    fn different(&self) -> usize {
        self.pages.iter().filter(|page| page.is_different()).count()
    }

    /// The pages that can't be compared.
    fn random(&self) -> usize {
        self.pages.iter().filter(|page| page.is_random).count()
    }

    /// How many pages show all the words of their own text, of how many that have any.
    fn text(&self) -> (usize, usize) {
        let all = self.pages.iter().filter_map(|page| page.shows_text);
        (all.clone().filter(|shown| *shown).count(), all.count())
    }

    fn json(&self) -> Value {
        let (text_shown, text_total) = self.text();
        let is_markdown = |page: &&PageResult| page.url.starts_with(MARKDOWN_PAGES);
        let markdown = self.pages.iter().filter(is_markdown);
        let files: Vec<Value> = self
            .files
            .different
            .iter()
            .map(|found| {
                json!({
                    "file": found.file,
                    "named_in": found.named_in,
                    "pico": found.pico,
                    "alola": found.alola,
                })
            })
            .collect();
        let kinds: Map<String, Value> = self
            .kinds()
            .into_iter()
            .map(|(kind, count)| (kind.name().to_owned(), count.into()))
            .collect();
        let all: Vec<Value> = self
            .pages
            .iter()
            .flat_map(|page| page.differences.iter().map(move |found| (page, found)))
            .map(|(page, difference)| {
                json!({
                    "page": page.url,
                    "kind": difference.kind.name(),
                    "place": difference.place,
                    "pico": difference.pico,
                    "alola": difference.alola,
                })
            })
            .collect();
        json!({
            "name": self.name,
            "status": status_name(self.status),
            "detail": self.detail,
            "commit": self.commit,
            "own": self.is_own,
            "notes": self.notes,
            "unused_templates": self.unused,
            "pages": {
                "total": self.pages.len(),
                "same": self.same(),
                "different": self.different(),
                "random": self.random(),
            },
            "own_text": {
                "pages": text_total,
                "shown": text_shown,
                "markdown_shown": markdown.filter(|page| page.shows_text == Some(true)).count(),
            },
            // The report has to be the same each time.
            "files": if self.files.is_random {
                json!({
                    "random": true,
                    "folders": self.files.folders,
                    "different": files,
                })
            } else {
                json!({
                    "linked": self.files.linked(),
                    "there": self.files.there,
                    "pages": self.files.pages,
                    "missing_in_both": self.files.missing,
                    "folders": self.files.folders,
                    "different": files,
                })
            },
            "kinds": kinds,
            "differences_not_listed": all.len().saturating_sub(WRITTEN_OUT),
            "differences": all.into_iter().take(WRITTEN_OUT).collect::<Vec<_>>(),
        })
    }
}

#[derive(Debug)]
pub struct Report {
    /// What Pico runs on.
    pub pico: Value,
    pub themes: Vec<ThemeResult>,
    /// Only checked if Pico's default theme was in the run.
    on_purpose: Vec<OnPurpose>,
    /// If the run was about one theme, which is not the score.
    pub only_theme: Option<String>,
}

/// A page where Alola differs on purpose.
#[derive(Debug)]
pub struct OnPurpose {
    pub known: Known,
    pub found: Vec<Difference>,
}

impl OnPurpose {
    /// What is wrong, or nothing if only the known difference is there.
    fn unexpected(&self) -> Option<String> {
        let found: Vec<String> = self.found.iter().map(Difference::to_string).collect();
        (!self.known.is_all_of(&self.found)).then(|| match &*found.join("; ") {
            "" => "there is no difference".into(),
            found => found.replace(char::is_control, " "),
        })
    }
}

impl Report {
    pub fn new(pico: Value, themes: Vec<ThemeResult>, on_purpose: Vec<OnPurpose>) -> Report {
        Report {
            pico,
            themes,
            on_purpose,
            only_theme: None,
        }
    }

    /// Public themes with this result.
    fn count(&self, status: Status) -> usize {
        let public = self.themes.iter().filter(|theme| !theme.is_own);
        public.filter(|theme| theme.status == status).count()
    }

    fn total(&self) -> usize {
        self.scored().count()
    }

    /// Public themes that Pico can show.
    fn scored(&self) -> impl Iterator<Item = &ThemeResult> {
        let is_scored = |theme: &&ThemeResult| !theme.is_own && theme.status != Status::NotScored;
        self.themes.iter().filter(is_scored)
    }

    /// The pages of these themes that are the same, and all that were compared.
    fn pages(&self) -> (usize, usize) {
        let same: usize = self.scored().map(ThemeResult::same).sum();
        let different: usize = self.scored().map(ThemeResult::different).sum();
        (same, same + different)
    }

    /// The pages of these themes that can't be compared.
    fn random(&self) -> usize {
        self.scored().map(ThemeResult::random).sum()
    }

    fn markdown_only(&self) -> usize {
        self.scored().filter(|t| t.is_markdown_only()).count()
    }

    /// What the pages of these themes link to, by what comes of it. Themes that pick
    /// some at random only count for what differs, which has to be told in any case.
    fn files(&self) -> FileCounts {
        let mut counts = FileCounts::default();
        for files in self.scored().map(|theme| &theme.files) {
            if !files.is_random {
                counts.there += files.there;
                counts.pages += files.pages;
                counts.missing += files.missing.len();
            }
            counts.folders += files.folders.len();
            counts.different += files.different.len();
        }
        counts
    }

    /// Themes that work, but show the whole text of no page.
    fn without_text(&self) -> Vec<&str> {
        let is_it = |theme: &&ThemeResult| theme.text().1 > 0 && theme.text().0 == 0;
        let themes = self.scored().filter(is_it);
        themes.map(|theme| theme.name.as_str()).collect()
    }

    fn refused(&self) -> Vec<&str> {
        let refused = self.scored().filter(|theme| theme.is_refused);
        refused.map(|theme| theme.name.as_str()).collect()
    }

    /// Why this run says nothing about Alola, if so. Then something is wrong
    /// with the harness or the container.
    pub fn fault(&self) -> Option<String> {
        let default = self.themes.iter().find(|t| t.name == DEFAULT && !t.is_own);
        let errors = default.iter().flat_map(|theme| &theme.pages);
        let mut errors = errors.filter(|page| page.has(Kind::PicoError));
        if let Some(page) = errors.next() {
            let reason = page.differences.iter().map(|d| d.pico.join(" "));
            let reason: String = reason.collect::<Vec<_>>().join(" ");
            return Some(format!(
                "Pico can't show its own default theme at {}: {}",
                page.url,
                reason.replace(char::is_control, " ")
            ));
        }
        let wrong = self.on_purpose.iter().filter(|p| p.unexpected().is_some());
        let wrong: Vec<&str> = wrong.map(|p| p.known.page.as_str()).collect();
        if !wrong.is_empty() {
            return Some(format!(
                "where Alola differs on purpose, the result is not as expected: {}",
                wrong.join(", ")
            ));
        }
        let is_own_alone = self.only_theme.is_some() && self.themes.iter().all(|t| t.is_own);
        if self.total() == 0 && !is_own_alone {
            return Some("no theme has a score, as Pico can show none that counts".into());
        }
        None
    }

    pub fn json(&self) -> Value {
        let themes: Vec<Value> = self.themes.iter().map(ThemeResult::json).collect();
        let on_purpose = self.on_purpose.iter().map(|p| {
            json!({
                "page": p.known.page,
                "reason": p.known.reason,
                "as_expected": p.unexpected().is_none(),
                "found": p.unexpected(),
            })
        });
        let (pages_same, pages_total) = self.pages();
        let files = self.files();
        json!({
            "only_theme": self.only_theme,
            "core": {
                "pass": self.count(Status::Pass),
                "total": self.total(),
                "partly_tested": self.count(Status::PartlyTested),
                "not_scored": self.count(Status::NotScored),
                "pages_same": pages_same,
                "pages_total": pages_total,
                "pages_random": self.random(),
                "markdown_only": self.markdown_only(),
                "refused": self.refused(),
                "without_own_text": self.without_text(),
                "files_there": files.there,
                "files_pages": files.pages,
                "files_missing_in_both": files.missing,
                "files_folders": files.folders,
                "files_different": files.different,
            },
            "pico": self.pico,
            "themes": themes,
            "on_purpose": on_purpose.collect::<Vec<_>>(),
        })
    }

    pub fn table(&self) -> String {
        let mut rows = vec![
            [
                "theme",
                "result",
                "pages",
                "same",
                "differ",
                "random",
                "first difference",
            ]
            .map(str::to_owned),
        ];
        for theme in &self.themes {
            let own = if theme.is_own { " (ours)" } else { "" };
            // A theme can put anything here, and a terminal obeys some of it.
            let mut detail: String = theme.detail.replace(char::is_control, " ");
            if let Some((end, _)) = detail.char_indices().nth(DETAIL) {
                detail.truncate(end);
                detail.push('…');
            }
            rows.push([
                format!("{}{own}", theme.name),
                status_name(theme.status).into(),
                theme.pages.len().to_string(),
                theme.same().to_string(),
                theme.different().to_string(),
                theme.random().to_string(),
                detail,
            ]);
        }
        let width = |at: usize| rows.iter().map(|row| row[at].chars().count()).max();
        let widths: Vec<usize> = (0..7).map(|at| width(at).unwrap_or(0)).collect();
        let mut out = String::new();
        for row in &rows {
            let cells = row.iter().zip(&widths);
            let line: Vec<String> = cells.map(|(cell, &w)| format!("{cell:w$}")).collect();
            out += line.join("  ").trim_end();
            out.push('\n');
        }

        let mut kinds: BTreeMap<Kind, usize> = BTreeMap::new();
        for (kind, count) in self.themes.iter().flat_map(ThemeResult::kinds) {
            *kinds.entry(kind).or_default() += count;
        }
        if !kinds.is_empty() {
            let mut kinds: Vec<(Kind, usize)> = kinds.into_iter().collect();
            kinds.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
            let kinds: Vec<String> = kinds
                .iter()
                .map(|(kind, count)| format!("{} {count}", kind.name()))
                .collect();
            out += &format!("\nDifferences by kind: {}\n", kinds.join(", "));
        }
        if self.themes.iter().any(|theme| !theme.unused.is_empty()) {
            out += "\nTemplates that no page used:\n";
            for theme in self.themes.iter().filter(|theme| !theme.unused.is_empty()) {
                let names = theme.unused.join(", ").replace(char::is_control, " ");
                out += &format!("  {}: {names}\n", theme.name);
            }
        }
        if self.themes.iter().any(|theme| !theme.notes.is_empty()) {
            out += "\nNotes:\n";
            for theme in self.themes.iter().filter(|theme| !theme.notes.is_empty()) {
                let notes = theme.notes.join("; ").replace(char::is_control, " ");
                out += &format!("  {}: {notes}\n", theme.name);
            }
        }
        let different = |theme: &&ThemeResult| !theme.files.different.is_empty();
        if self.themes.iter().any(|theme| different(&theme)) {
            out += "\nFiles that differ:\n";
            for theme in self.themes.iter().filter(different) {
                for found in &theme.files.different {
                    let line = format!(
                        "  {}: {}, named in {}: Pico {}, Alola {}",
                        theme.name, found.file, found.named_in, found.pico, found.alola
                    );
                    out += &line.replace(char::is_control, " ");
                    out.push('\n');
                }
            }
        }
        let without_text = self.without_text();
        if !without_text.is_empty() {
            out += &format!(
                "\nNo page of the sample site shows the whole of its own text in: {}\n",
                without_text.join(", ")
            );
        }
        let refused = self.refused();
        if !refused.is_empty() {
            out += &format!(
                "\nAlola can't use: {}. They count as failures.\n",
                refused.join(", ")
            );
        }
        if let Some(theme) = &self.only_theme {
            out += &format!("\nThis run had only the theme {theme}. It is not the score.\n");
        }
        let files = self.files();
        let are = |count: usize, what: &str| match count {
            1 => format!("1 is a {what}"),
            count => format!("{count} are {what}s"),
        };
        out += &format!(
            "\nOf the addresses on the site that these pages name as files, both send {} with the \
             same bytes, {} that both make, and neither has {}. {}, which is 403 by a web \
             server's rules and 404 in Alola. {} more differ.\n",
            files.there,
            are(files.pages, "page"),
            files.missing,
            are(files.folders, "folder"),
            files.different,
        );
        let (pages_same, pages_total) = self.pages();
        let markdown = match self.markdown_only() {
            1 => "1 theme differs only in Markdown".to_owned(),
            count => format!("{count} themes differ only in Markdown"),
        };
        out += &format!(
            "\nCore score: {} of {} themes are the same as in Pico. {} more are the same, but have \
             templates that no page used, or pages that are random. {} have no score, as Pico can't show them. {pages_same} of {pages_total} pages are the same. {markdown}.\n",
            self.count(Status::Pass),
            self.total(),
            self.count(Status::PartlyTested),
            self.count(Status::NotScored),
        );
        let random = self.random();
        if random > 0 {
            let pages = if random == 1 { "page" } else { "pages" };
            out += &format!(
                "{random} more {pages} can't be compared, as Pico itself gives another page each \
                 time: their themes use `random`.\n"
            );
        }
        if !self.on_purpose.is_empty() {
            out +=
                "\nDifferent on purpose, checked with Pico's default theme and not in the score:\n";
            for page in &self.on_purpose {
                let result = match page.unexpected() {
                    None => "as expected".into(),
                    Some(found) => format!("UNEXPECTED, {found}"),
                };
                out += &format!("  {}: {result}. {}\n", page.known.page, page.known.reason);
            }
        }
        out
    }
}
