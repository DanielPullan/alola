//! What the plugin PicoTags by Pontus Horn does: the headers `Tags` and `Filter`.

use std::collections::HashSet;

use serde_json::{Map, Value};

use crate::content::Page;
use crate::php;

/// The headers, and what templates call them.
pub(crate) const HEADERS: [(&str, &str); 2] = [("Tags", "tags"), ("Filter", "filter")];

#[derive(Debug)]
pub(crate) struct Tags {
    /// Those of each page.
    of_page: Vec<Vec<String>>,
    /// All of them, each once, but for those that only hidden pages have.
    pub(crate) all: Vec<String>,
}

impl Tags {
    pub(crate) fn new(pages: &[Page]) -> Tags {
        let of_page: Vec<_> = pages
            .iter()
            .map(|page| listed(&page.meta, "tags"))
            .collect();
        let mut seen = HashSet::new();
        // The plugin has those of hidden pages too, which shows what they are about.
        let visible = pages.iter().zip(&of_page).filter(|(page, _)| !page.hidden);
        let all = visible.flat_map(|(_, tags)| tags);
        let all = all.filter(|tag| seen.insert(*tag));
        Tags {
            all: all.cloned().collect(),
            of_page,
        }
    }

    /// Those of `places` whose pages have a tag that is in the `Filter` of the page
    /// `current`, or all if it has none.
    pub(crate) fn listed(&self, current: &Page, mut places: Vec<usize>) -> Vec<usize> {
        let wanted = listed(&current.meta, "filter");
        if !wanted.is_empty() {
            places.retain(|at| self.of_page[*at].iter().any(|tag| wanted.contains(tag)));
        }
        places
    }
}

/// The front matter of the page being shown, for which the plugin makes lists of
/// the two. Other pages keep the text.
pub(crate) fn shown(meta: &Map<String, Value>) -> Map<String, Value> {
    let mut meta = meta.clone();
    for (_, key) in HEADERS {
        if !meta.get(key).is_some_and(Value::is_array) {
            let list = listed(&meta, key);
            meta.insert(key.into(), list.into());
        }
    }
    meta
}

pub(super) fn listed(meta: &Map<String, Value>, key: &str) -> Vec<String> {
    match meta.get(key) {
        Some(Value::Array(list)) => list.iter().filter_map(php::to_text).collect(),
        Some(Value::String(text)) if !text.is_empty() => {
            text.split(',').map(|tag| tag.trim().to_owned()).collect()
        }
        _ => Vec::new(),
    }
}
