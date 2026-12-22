//! Long texts in front matter that Pico can end in another way in a list of pages.
//!
//! One YAML parser reads all files there, and counts their lines on and on: first
//! the settings, then the page that is shown, then all others. A text such as `|`
//! at the end of a block has a line end as long as the count is below the number of
//! lines in the first file. Comments and the like at the start of a page move the
//! count on. Alola reads each page as when it is shown itself.

use super::Page;
use super::front_matter::Counted;

/// The pages with such a text, each with its line in the file. `pages` are all in
/// Pico's list. One of `error_pages`, or Pico's `built_in` one, is read first if a
/// page isn't there.
///
/// Pico takes the files in the order in which the disk lists them. So any of the
/// other pages may come before a text, and this counts them all.
pub(crate) fn changing<'a>(
    pages: &'a [Page],
    error_pages: &[Page],
    built_in: &Page,
    has_settings: bool,
) -> Vec<(&'a Page, usize)> {
    // Pico has no page at all if the one to show is broken.
    let shown = error_pages.iter().filter(|page| page.error.is_none());
    let has_own = error_pages.iter().any(|page| page.id == "404");
    let shown = shown.chain((!has_own).then_some(built_in));
    let first: Vec<Counted> = shown.map(|page| page.counted).collect();
    let all: usize = pages.iter().map(|page| page.counted.left_out).sum();
    let totals = Totals::new(pages, &first);

    let changes = |page: &Page| {
        let ends = page.counted.ends;
        let others = all - page.counted.left_out;
        if has_settings {
            let first = first.iter().map(|first| first.left_out).max().unwrap_or(0);
            let ended = ends.ended?;
            let total = page.counted.total?;
            return (ended.at + others + first >= total).then_some(ended.line);
        }
        // Without settings another page can be the first file.
        let ended = ends.ended.filter(|text| {
            let is_past = |total: Option<usize>| total.is_some_and(|t| text.at + others >= t);
            is_past(totals.least_without(page)) || is_past(totals.least_of_first)
        });
        let bare = ends
            .bare
            .filter(|text| totals.most.is_some_and(|total| text.at < total));
        ended.or(bare).map(|text| text.line)
    };
    let found = pages.iter();
    found
        .filter_map(|page| Some((page, changes(page)?)))
        .collect()
}

/// How many lines the first file can have if it is a page, less those that it left
/// out itself where they come on top.
struct Totals {
    /// The two least of the pages in the list, whose left out lines are all in one
    /// sum.
    least: Vec<usize>,
    least_of_first: Option<usize>,
    /// The most, less its own left out lines.
    most: Option<usize>,
}

impl Totals {
    fn new(pages: &[Page], first: &[Counted]) -> Totals {
        // A broken page can only be the first to be read after a page that is shown
        // and has nothing to read.
        let shown = pages.iter().filter(|page| page.error.is_none());
        let mut shown = shown.map(|page| &page.counted).chain(first);
        let has_empty = shown.any(|counted| counted.total.is_none());
        let pages = pages
            .iter()
            .filter(|page| has_empty || page.error.is_none());
        let pages: Vec<&Counted> = pages.map(|page| &page.counted).collect();
        let mut least: Vec<usize> = pages.iter().filter_map(|counted| counted.total).collect();
        least.sort_unstable();
        least.truncate(2);
        let rest = |counted: &Counted| Some(counted.total?.saturating_sub(counted.left_out));
        // A text that has no line end on its own page has none by that page's own
        // total either, so that one does no harm here.
        let all = pages.into_iter().chain(first);
        Totals {
            least,
            least_of_first: first.iter().filter_map(rest).min(),
            most: all.filter_map(rest).max(),
        }
    }

    /// The least of all pages in the list but this one.
    fn least_without(&self, page: &Page) -> Option<usize> {
        let is_own = self.least.first() == page.counted.total.as_ref();
        self.least.get(usize::from(is_own)).copied()
    }
}
