//! What an export says about itself.

use serde_json::{Value, json};

use crate::left_out::listed;

/// A page that was made.
#[derive(Debug)]
pub struct MadePage {
    /// Its address in Pico, not encoded. Empty for the front page.
    pub url: String,
    pub file: String,
}

/// Something that isn't in the export.
#[derive(Debug)]
pub struct Skipped {
    pub what: String,
    /// `error`, `hidden-name`, `error-page`, `no-address`, `closed` or
    /// `clash`.
    pub why: &'static str,
    pub text: String,
    pub file: Option<String>,
    pub line: Option<usize>,
    /// The page, for the notes about links to it.
    pub(super) id: Option<String>,
}

impl Skipped {
    /// The text with its place.
    pub(super) fn message(&self) -> String {
        match (&self.file, self.line) {
            (Some(file), Some(line)) => format!("{file}:{line}: {}", self.text),
            (Some(file), None) => format!("{file}: {}", self.text),
            _ => self.text.clone(),
        }
    }
}

/// Something that the owner should know.
#[derive(Debug)]
pub struct Note {
    /// `plugin`, `form`, `query`, `php`, `left-out`, `markdown` or `other`.
    pub kind: &'static str,
    pub text: String,
    pub file: Option<String>,
    pub line: Option<usize>,
    pub(super) rank: Rank,
}

/// Which notes come first. Those that the owner has to act on do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Rank {
    /// The site's own `.htaccess` closes the front page.
    Closed,
    /// Something private may be in the export, as a rule wasn't clear.
    Doubt,
    /// About the front page.
    Front,
    /// Files that couldn't be read.
    Unread,
    /// Links to pages that aren't there.
    Dead,
    /// Files that are left out, but linked.
    Linked,
    /// The site's own `.htaccess`.
    Rules,
    /// What comes from the site's own folder, and what doesn't.
    Own,
    Rest,
}

/// What came of an export.
#[derive(Debug, Default)]
pub struct Report {
    pub title: Option<String>,
    pub theme: Option<String>,
    pub pages: Vec<MadePage>,
    /// How many other files there are.
    pub assets: usize,
    /// Those of them that nobody has written: robots.txt, the sitemap and the feed.
    pub made: Vec<String>,
    pub skipped: Vec<Skipped>,
    pub notes: Vec<Note>,
    /// Why there is no export.
    pub error: Option<String>,
}

impl Report {
    pub fn to_json(&self) -> String {
        let pages = self.pages.iter();
        let skipped = self.skipped.iter();
        let notes = self.notes.iter();
        let report: Value = json!({
            "alola": env!("CARGO_PKG_VERSION"),
            "title": self.title,
            "theme": self.theme,
            "pages": pages
                .map(|page| json!({ "url": page.url, "file": page.file }))
                .collect::<Vec<_>>(),
            "assets": self.assets,
            "made": self.made,
            "skipped": skipped
                .map(|page| json!({
                    "what": page.what, "why": page.why, "text": page.text,
                    "file": page.file, "line": page.line,
                }))
                .collect::<Vec<_>>(),
            "notes": notes
                .map(|note| json!({
                    "kind": note.kind, "text": note.text, "file": note.file, "line": note.line,
                }))
                .collect::<Vec<_>>(),
            "error": self.error,
        });
        format!("{report:#}\n")
    }

    pub(super) fn note(&mut self, kind: &'static str, text: impl Into<String>) {
        self.note_early(Rank::Rest, kind, text);
    }

    pub(super) fn note_early(&mut self, rank: Rank, kind: &'static str, text: impl Into<String>) {
        self.notes.push(Note {
            kind,
            text: text.into(),
            file: None,
            line: None,
            rank,
        });
    }

    /// Puts the notes in order, and those with the same text into one.
    pub(super) fn order_notes(&mut self) {
        self.notes.sort_by_key(|note| note.rank);
        let mut joined: Vec<(Note, Vec<String>)> = Vec::new();
        for note in self.notes.drain(..) {
            let file = note.file.clone();
            let same = joined
                .iter_mut()
                .find(|(other, _)| other.kind == note.kind && other.text == note.text);
            match same {
                Some((_, files)) => files.extend(file),
                None => joined.push((note, file.into_iter().collect())),
            }
        }
        self.notes
            .extend(joined.into_iter().map(|(mut note, mut files)| {
                files.dedup();
                if files.len() > 1 {
                    note.text = format!(
                        "{} (in {} files: {})",
                        note.text,
                        files.len(),
                        listed(&files)
                    );
                    note.file = None;
                    note.line = None;
                }
                note
            }));
    }

    /// A note for a message that starts with a file, and perhaps a line.
    pub(super) fn note_at(&mut self, kind: &'static str, message: &str) {
        let (file, line, text) = place_of(message);
        self.notes.push(Note {
            kind,
            text,
            file,
            line,
            rank: Rank::Rest,
        });
    }

    pub(super) fn skip(&mut self, what: &str, why: &'static str, message: &str) {
        let (file, line, text) = place_of(message);
        self.skipped.push(Skipped {
            what: what.to_owned(),
            why,
            text,
            file,
            line,
            id: None,
        });
    }
}

/// Takes `content/a.md:3: ` off the front of a message.
fn place_of(message: &str) -> (Option<String>, Option<usize>, String) {
    let nothing = || (None, None, message.to_owned());
    let Some((place, text)) = message.split_once(": ") else {
        return nothing();
    };
    let (file, line) = match place.rsplit_once(':') {
        Some((file, line)) => match line.parse() {
            Ok(line) => (file, Some(line)),
            Err(_) => return nothing(),
        },
        None => (place, None),
    };
    let is_file = file.contains('/') && !file.contains(['"', '\n']) && !file.contains("://");
    if line.is_none() && !is_file {
        return nothing();
    }
    (Some(file.to_owned()), line, text.to_owned())
}

/// `page a, b and 3 more` or `pages …`, for notes.
pub(super) fn pages(names: &[String]) -> String {
    let word = if names.len() == 1 { "page" } else { "pages" };
    format!("{word} {}", listed(names))
}
