//! The result of a run, as `corpus/report.json` and as a table.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use crate::compare::{Difference, Kind};
use crate::corpus::{Status, ThemeFiles, status_name};
use crate::known::Known;

/// How many differences of one theme the report writes out.
const WRITTEN_OUT: usize = 200;

/// How long the last column of the table may get, in characters.
const DETAIL: usize = 160;

#[derive(Debug)]
pub struct PageResult {
    pub url: String,
    /// Whether neither side should be able to make it.
    pub is_broken: bool,
    /// The first value is the place of a known difference in the list of them.
    pub differences: Vec<(Option<usize>, Difference)>,
}

impl PageResult {
    fn is_same(&self) -> bool {
        self.differences.is_empty()
    }

    fn new_differences(&self) -> impl Iterator<Item = &Difference> {
        let is_new = |(known, _): &&(Option<usize>, Difference)| known.is_none();
        self.differences.iter().filter(is_new).map(|(_, d)| d)
    }

    fn has(&self, kind: Kind) -> bool {
        self.differences.iter().any(|(_, d)| d.kind == kind)
    }
}

#[derive(Debug)]
pub struct ThemeResult {
    pub name: String,
    pub commit: Option<String>,
    pub is_own: bool,
    pub notes: Vec<String>,
    pub status: Status,
    /// The first difference that isn't known, or an empty text.
    pub detail: String,
    pub pages: Vec<PageResult>,
    /// Templates that no page used.
    pub unused: Vec<String>,
    /// Whether Alola can't use the theme at all.
    pub is_refused: bool,
}

impl ThemeResult {
    pub fn new(
        theme: &ThemeFiles,
        pages: Vec<PageResult>,
        unused: Vec<String>,
        is_refused: bool,
    ) -> ThemeResult {
        let is_new = |page: &&PageResult| page.new_differences().next().is_some();
        let mut whole = pages.iter().filter(|page| !page.is_broken);
        let status = if whole.all(|page| page.has(Kind::PicoError)) {
            Status::NotScored
        } else if pages.iter().any(|page| page.has(Kind::AlolaError)) {
            Status::TranslateError
        } else if pages.iter().any(|page| is_new(&page)) {
            Status::Diff
        } else if pages.iter().any(|page| !page.is_same()) {
            Status::KnownDiff
        } else if !unused.is_empty() {
            Status::PartlyTested
        } else {
            Status::Pass
        };
        let all = || {
            let new = |page: &'_ PageResult| {
                let url = page.url.clone();
                let new: Vec<Difference> = page.new_differences().cloned().collect();
                new.into_iter().map(move |d| (url.clone(), d))
            };
            pages.iter().flat_map(new)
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
            is_refused,
        }
    }

    /// Whether the differences in the Markdown are all that is new.
    fn is_markdown_only(&self) -> bool {
        self.status != Status::NotScored && self.kinds().keys().eq([&Kind::Markdown])
    }

    /// How many differences of each kind there are, without the known ones.
    fn kinds(&self) -> BTreeMap<Kind, usize> {
        let mut kinds = BTreeMap::new();
        for difference in self.pages.iter().flat_map(PageResult::new_differences) {
            *kinds.entry(difference.kind).or_default() += 1;
        }
        kinds
    }

    /// Pages that are the same, that differ in known ways only, and others.
    fn counts(&self) -> (usize, usize, usize) {
        let same = self.pages.iter().filter(|page| page.is_same()).count();
        let is_different = |page: &&PageResult| page.new_differences().next().is_some();
        let different = self.pages.iter().filter(is_different).count();
        (same, self.pages.len() - same - different, different)
    }

    fn json(&self, known: &[(Known, usize)]) -> Value {
        let kinds: Map<String, Value> = self
            .kinds()
            .into_iter()
            .map(|(kind, count)| (kind.name().to_owned(), count.into()))
            .collect();
        let (same, known_pages, different) = self.counts();
        let all: Vec<Value> = self
            .pages
            .iter()
            .flat_map(|page| page.differences.iter().map(move |found| (page, found)))
            .map(|(page, (at, difference))| {
                json!({
                    "page": page.url,
                    "kind": difference.kind.name(),
                    "known": at.map(|at| known[at].0.id.as_str()),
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
                "same": same,
                "known": known_pages,
                "different": different,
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
    /// With how often each was seen.
    known: Vec<(Known, usize)>,
    /// If the run was about one theme, which is not the score.
    pub only_theme: Option<String>,
}

impl Report {
    pub fn new(pico: Value, themes: Vec<ThemeResult>, known: &[Known]) -> Report {
        let seen = |at: usize| {
            let pages = themes.iter().flat_map(|theme| &theme.pages);
            let found = pages.flat_map(|page| &page.differences);
            found.filter(|(known, _)| *known == Some(at)).count()
        };
        let known = known.iter().cloned().enumerate();
        Report {
            known: known.map(|(at, known)| (known, seen(at))).collect(),
            pico,
            themes,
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

    /// The pages of these themes that are the same, and all of them.
    fn pages(&self) -> (usize, usize) {
        let same = self.scored().map(|theme| theme.counts().0).sum();
        (same, self.scored().map(|theme| theme.pages.len()).sum())
    }

    fn markdown_only(&self) -> usize {
        self.scored().filter(|t| t.is_markdown_only()).count()
    }

    fn refused(&self) -> Vec<&str> {
        let refused = self.scored().filter(|theme| theme.is_refused);
        refused.map(|theme| theme.name.as_str()).collect()
    }

    /// Why this run says nothing about Alola, if so. Then something is wrong
    /// with the harness or the container.
    pub fn fault(&self) -> Option<String> {
        let default = self
            .themes
            .iter()
            .find(|t| t.name == "default" && !t.is_own);
        let errors = default.iter().flat_map(|theme| &theme.pages);
        let mut errors = errors.filter(|page| page.has(Kind::PicoError));
        if let Some(page) = errors.next() {
            let reason = page.differences.iter().map(|(_, d)| d.pico.join(" "));
            let reason: String = reason.collect::<Vec<_>>().join(" ");
            return Some(format!(
                "Pico can't show its own default theme at {}: {}",
                page.url,
                reason.replace(char::is_control, " ")
            ));
        }
        let is_own_alone = self.only_theme.is_some() && self.themes.iter().all(|t| t.is_own);
        if self.total() == 0 && !is_own_alone {
            return Some("no theme has a score, as Pico can show none that counts".into());
        }
        None
    }

    pub fn json(&self) -> Value {
        let themes: Vec<Value> = self.themes.iter().map(|t| t.json(&self.known)).collect();
        let known: Vec<Value> = self
            .known
            .iter()
            .map(|(known, seen)| json!({"id": known.id, "reason": known.reason, "seen": seen}))
            .collect();
        let (pages_same, pages_total) = self.pages();
        json!({
            "only_theme": self.only_theme,
            "core": {
                "pass": self.count(Status::Pass),
                "total": self.total(),
                "partly_tested": self.count(Status::PartlyTested),
                "known": self.count(Status::KnownDiff),
                "not_scored": self.count(Status::NotScored),
                "pages_same": pages_same,
                "pages_total": pages_total,
                "markdown_only": self.markdown_only(),
                "refused": self.refused(),
            },
            "pico": self.pico,
            "themes": themes,
            "known": known,
        })
    }

    pub fn table(&self) -> String {
        let mut rows = vec![
            [
                "theme",
                "result",
                "pages",
                "same",
                "known",
                "differ",
                "first difference",
            ]
            .map(str::to_owned),
        ];
        for theme in &self.themes {
            let (same, known, different) = theme.counts();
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
                same.to_string(),
                known.to_string(),
                different.to_string(),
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
        if !self.known.is_empty() {
            out += "\nKnown differences:\n";
            for (known, seen) in &self.known {
                let seen = match seen {
                    0 => "not seen in this run".into(),
                    seen => format!("seen {seen} times"),
                };
                out += &format!("  {}, {seen}: {}\n", known.id, known.reason);
            }
        }
        if self.themes.iter().any(|theme| !theme.unused.is_empty()) {
            out += "\nTemplates that no page used:\n";
            for theme in self.themes.iter().filter(|theme| !theme.unused.is_empty()) {
                let names = theme.unused.join(", ").replace(char::is_control, " ");
                out += &format!("  {}: {names}\n", theme.name);
            }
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
        let (pages_same, pages_total) = self.pages();
        let markdown = match self.markdown_only() {
            1 => "1 theme differs only in Markdown".to_owned(),
            count => format!("{count} themes differ only in Markdown"),
        };
        out += &format!(
            "\nCore score: {} of {} themes are the same as in Pico. {} more are the same, but have \
             templates that no page used. {} more differ only in known ways. {} have no score, as \
             Pico can't show them. {pages_same} of {pages_total} pages are the same. {markdown}.\n",
            self.count(Status::Pass),
            self.total(),
            self.count(Status::PartlyTested),
            self.count(Status::KnownDiff),
            self.count(Status::NotScored),
        );
        out
    }
}
