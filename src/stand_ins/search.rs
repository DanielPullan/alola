//! What the plugin PicoSearch by Pontus Horn does: finds the pages with some words,
//! the best first, at addresses such as `search/words` and `blog/search/words`.

use memchr::memmem;
use percent_encoding::percent_decode_str;
use serde_json::Value;

use crate::config::is_truthy;
use crate::content::Page;
use crate::php;

/// The setting with the ids of pages that are never found.
pub(crate) const EXCLUDES: &str = "search_excludes";

/// The name of the page that shows what was found.
const PAGE: &str = "search";

/// More than these don't count.
pub(crate) const MOST: usize = 3;

/// How many words of a question count, and how many letters.
const MOST_WORDS: usize = 10;
const MOST_LETTERS: usize = 200;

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

    /// The plugin finds hidden pages too. But whoever hides one doesn't expect that a
    /// search gives its words away.
    pub(crate) fn may_find(&self, page: &Page, wanted: &Wanted) -> bool {
        // With an old theme, `HIDDEN` is only in the front matter.
        let is_hidden = page.hidden || page.meta.get("hidden").is_some_and(is_truthy);
        page.id.starts_with(&wanted.area) && !is_hidden && !self.excluded.contains(&page.id)
    }

    /// How well a page fits. 0 if it doesn't. Each word counts once, and only so many
    /// of them, as anyone can ask.
    pub(crate) fn rank(&self, page: &Page, wanted: &Wanted) -> f64 {
        let terms = wanted.terms.trim();
        let end = terms.char_indices().nth(MOST_LETTERS);
        let terms = terms[..end.map_or(terms.len(), |(at, _)| at)].to_lowercase();
        if terms.is_empty() {
            return 0.0;
        }
        let title = page.title.to_lowercase();
        if count(&title, &terms)[0] > 0 {
            return 5.0;
        }
        let text = page.raw_content.to_lowercase();
        let mut words: Vec<&str> = Vec::new();
        for word in terms.split_whitespace() {
            if words.len() < MOST_WORDS && !words.contains(&word) {
                words.push(word);
            }
        }
        let is_low = |word: &str| self.low.iter().any(|low| low == word);
        let has_others = words.iter().any(|word| !is_low(word));
        let words = words.iter().filter(|word| !has_others || !is_low(word));
        let rank = |word: &&str| {
            let value = if is_low(word) { 0.2 } else { 1.0 };
            (rank_in(&title, word) + rank_in(&text, word) * 0.2) * value
        };
        words.map(rank).sum()
    }

    /// How many bytes have to be read for that at most.
    pub(crate) fn work(page: &Page, wanted: &Wanted) -> usize {
        let words = wanted.terms.split_whitespace().take(MOST_WORDS).count();
        (1 + words) * page.raw_content.len()
    }
}

/// Whole words count most, then the starts of words, and then what is inside.
fn rank_in(text: &str, word: &str) -> f64 {
    let ranks = count(text, word).into_iter().zip([1.0, 0.5, 0.05]);
    let found = ranks.into_iter().find(|(count, _)| *count > 0);
    found.map_or(0.0, |(count, value)| count as f64 * value)
}

/// How often `word` is in the text as a whole word, as the start of one and inside
/// one, each up to `MOST`.
fn count(text: &str, word: &str) -> [usize; 3] {
    let mut counts = [0; 3];
    for at in memmem::find_iter(text.as_bytes(), word) {
        let kind = match (is_edge(text, at), is_edge(text, at + word.len())) {
            (true, true) => 0,
            (true, false) => 1,
            (false, false) => 2,
            (false, true) => continue,
        };
        counts[kind] = MOST.min(counts[kind] + 1);
        if counts[0] == MOST {
            break;
        }
    }
    counts
}

fn is_edge(text: &str, at: usize) -> bool {
    let is_word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    is_word(text[..at].chars().next_back()) != is_word(text[at..].chars().next())
}
