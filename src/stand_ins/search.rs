//! What the plugin PicoSearch by Pontus Horn does: finds the pages with some words,
//! the best first, at addresses such as `search/words` and `blog/search/words`.

use memchr::memmem;
use percent_encoding::percent_decode_str;
use serde_json::Value;

use crate::content::Page;
use crate::php;

/// The setting with the ids of pages that are never found.
pub(crate) const EXCLUDES: &str = "search_excludes";

/// The name of the page that shows what was found.
const PAGE: &str = "search";

/// More than these don't count.
pub(crate) const MOST: usize = 3;

/// The plugin's settings.
#[derive(Debug)]
pub(crate) struct Search {
    excluded: Vec<String>,
    /// Words that say little, in lower case.
    low: Vec<String>,
}

/// What a visitor looks for.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Wanted {
    pub(crate) terms: String,
    /// The ids of the pages start with this: empty, or a folder with a `/`.
    pub(crate) area: String,
}

/// Whether the page with this address shows what was found.
pub(crate) fn is_page(address: &str) -> bool {
    address.rsplit('/').next() == Some(PAGE)
}

impl Wanted {
    /// From an address, still percent-encoded, for which there is no page. What
    /// follows the words doesn't count.
    pub(crate) fn of_path(path: &str) -> Option<Wanted> {
        let names: Vec<&str> = path.split('/').filter(|name| !name.is_empty()).collect();
        let at = names.iter().rposition(|name| *name == PAGE)?;
        // In `search/search`, the second one is the word.
        let at = match at + 1 == names.len() {
            true => names[..at].iter().rposition(|name| *name == PAGE)?,
            false => at,
        };
        let decoded = |text: &str| Some(percent_decode_str(text).decode_utf8().ok()?.into_owned());
        let folders = names[..at].iter().map(|name| format!("{name}/"));
        Some(Wanted {
            terms: decoded(&names[at + 1].replace('+', " "))?,
            area: decoded(&folders.collect::<String>())?,
        })
    }

    /// From a form on the page with this address.
    pub(crate) fn of_form(address: &str, words: &str) -> Option<Wanted> {
        let area = address.strip_suffix(PAGE).filter(|_| is_page(address))?;
        (!words.is_empty()).then(|| Wanted {
            terms: words.to_owned(),
            area: area.to_owned(),
        })
    }

    /// Nothing yet, but where the page with this address looks for it.
    pub(crate) fn in_area_of(address: &str) -> Wanted {
        Wanted {
            terms: String::new(),
            area: address.strip_suffix(PAGE).unwrap_or(address).to_owned(),
        }
    }

    /// The address of the page that shows it.
    pub(crate) fn page(&self) -> String {
        format!("{}{PAGE}", self.area)
    }
}

impl Search {
    pub(crate) fn new(settings: &Value, own: &Value) -> Search {
        let texts = |value: &Value| -> Vec<String> {
            let list = value.as_array().into_iter().flatten();
            list.filter_map(php::to_text).collect()
        };
        let low = texts(&own["low_value_words"]);
        Search {
            excluded: texts(&settings[EXCLUDES]),
            low: low.iter().map(|word| word.to_lowercase()).collect(),
        }
    }

    /// The words that say little.
    pub(crate) fn low(&self) -> &[String] {
        &self.low
    }

    pub(crate) fn may_find(&self, page: &Page, wanted: &Wanted) -> bool {
        page.id.starts_with(&wanted.area) && !self.excluded.contains(&page.id)
    }

    /// How well a page fits. 0 if it doesn't.
    pub(crate) fn rank(&self, page: &Page, wanted: &Wanted) -> f64 {
        let terms = wanted.terms.trim().to_lowercase();
        let title = page.title.to_lowercase();
        if terms.is_empty() {
            return 0.0;
        }
        if count(&title, &terms, true, true) > 0 {
            return 5.0;
        }
        let text = page.raw_content.to_lowercase();
        let is_low = |word: &&str| self.low.iter().any(|low| low == word);
        let has_others = terms.split_whitespace().any(|word| !is_low(&word));
        let words = terms.split_whitespace();
        let words = words.filter(|word| !has_others || !is_low(word));
        let rank = |word| {
            let value = if is_low(&word) { 0.2 } else { 1.0 };
            (rank_in(&title, word) + rank_in(&text, word) * 0.2) * value
        };
        words.map(rank).sum()
    }
}

/// Whole words count most, then the starts of words, and then what is inside.
fn rank_in(text: &str, word: &str) -> f64 {
    let kinds = [(true, true, 1.0), (true, false, 0.5), (false, false, 0.05)];
    let ranks = kinds.map(|(start, end, value)| (count(text, word, start, end), value));
    let found = ranks.into_iter().find(|(count, _)| *count > 0);
    found.map_or(0.0, |(count, value)| count as f64 * value)
}

/// How often `word` is in the text, up to `MOST`, where its start and its end are the
/// edges of a word or not.
fn count(text: &str, word: &str, start: bool, end: bool) -> usize {
    let found = memmem::find_iter(text.as_bytes(), word);
    let fits = |at: &usize| is_edge(text, *at) == start && is_edge(text, at + word.len()) == end;
    found.filter(fits).take(MOST).count()
}

fn is_edge(text: &str, at: usize) -> bool {
    let is_word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    is_word(text[..at].chars().next_back()) != is_word(text[at..].chars().next())
}
