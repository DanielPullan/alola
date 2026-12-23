//! For each page, the others that share the most tags with it. This is Alola's own,
//! and no plugin of Pico.

use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap};

use serde_json::Value;

use super::tags::listed;
use crate::content::Page;
use crate::php;

/// How many there are if nothing is set.
const LIMIT: usize = 5;

#[derive(Debug)]
pub(crate) struct Related {
    /// The places of the pages that show each tag.
    with_tag: HashMap<String, Vec<usize>>,
    limit: usize,
}

impl Related {
    pub(crate) fn new(settings: &Value, pages: &[Page]) -> Related {
        let mut with_tag: HashMap<String, Vec<usize>> = HashMap::new();
        for (at, page) in pages.iter().enumerate().filter(|(_, page)| !page.hidden) {
            for tag in tags_of(page) {
                with_tag.entry(tag).or_default().push(at);
            }
        }
        let limit = php::to_text(&settings["limit"]);
        let limit = limit.and_then(|limit| limit.trim().parse().ok());
        Related {
            with_tag,
            limit: limit.unwrap_or(LIMIT),
        }
    }

    /// Those for the page with this place: with the most tags first, and of these the
    /// newest first.
    pub(crate) fn to(&self, at: usize, pages: &[Page]) -> Vec<usize> {
        let mut shared = vec![0_usize; pages.len()];
        for tag in tags_of(&pages[at]) {
            for other in self.with_tag.get(&tag).into_iter().flatten() {
                shared[*other] += 1;
            }
        }
        shared[at] = 0;
        let mut found: Vec<usize> = (0..pages.len()).filter(|at| shared[*at] > 0).collect();
        let key = |at: &usize| (Reverse(shared[*at]), Reverse(pages[*at].time), *at);
        // Only the first ones have to be in order.
        if self.limit < found.len() {
            found.select_nth_unstable_by_key(self.limit, key);
            found.truncate(self.limit);
        }
        found.sort_unstable_by_key(key);
        found
    }
}

/// Each tag once.
fn tags_of(page: &Page) -> BTreeSet<String> {
    let tags = listed(&page.meta, "tags").into_iter();
    tags.filter(|tag| !tag.is_empty()).collect()
}
