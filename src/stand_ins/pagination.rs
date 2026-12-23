//! What the plugin Pagination by Andrew Meyer does: the dated pages in parts, the
//! newest first, with an address such as `page/2` for each part.

use std::cmp::Reverse;

use serde_json::Value;

use crate::config::is_truthy;
use crate::content::Page;
use crate::php;

/// The settings start with this.
pub(crate) const PREFIX: &str = "pagination_";

#[derive(Debug)]
pub(crate) struct Pagination {
    /// The word in the addresses.
    pub(crate) indicator: String,
    /// Whether the page with this name is the one with the list.
    has_own_page: bool,
    limit: usize,
    /// The places of all pages in the list.
    pages: Vec<usize>,
    next_text: String,
    prev_text: String,
    is_flipped: bool,
    is_list: bool,
}

impl Pagination {
    pub(crate) fn new(settings: &Value, pages: &[Page]) -> Pagination {
        let setting = |name: &str| &settings[format!("{PREFIX}{name}")];
        let text = |name, default: &str| match php::to_text(setting(name)) {
            Some(text) if !setting(name).is_null() => text,
            _ => default.to_owned(),
        };
        let is_all = !setting("filter_date").is_null() && !is_truthy(setting("filter_date"));
        let has_date =
            |page: &Page| !page.is_filled("date") && page.meta.get("date").is_some_and(is_truthy);
        let mut listed: Vec<usize> = (0..pages.len())
            .filter(|at| (is_all || has_date(&pages[*at])) && !pages[*at].is_draft())
            .collect();
        listed.sort_by_key(|at| (Reverse(pages[*at].time.unwrap_or(0)), &pages[*at].id));
        let limit = text("limit", "5").trim().parse().ok();
        Pagination {
            indicator: text("page_indicator", "page").trim_matches('/').to_owned(),
            has_own_page: is_truthy(setting("sub_page")),
            limit: limit.filter(|limit| *limit > 0).unwrap_or(5),
            pages: listed,
            next_text: text("next_text", "Next &gt;"),
            prev_text: text("prev_text", "&lt; Previous"),
            is_flipped: is_truthy(setting("flip_links")),
            is_list: text("output_format", "links") == "list",
        }
    }

    pub(crate) fn total(&self) -> usize {
        self.pages.len().div_ceil(self.limit)
    }

    /// The places of the pages in this part, which counts from 1.
    pub(crate) fn part(&self, number: usize) -> Vec<usize> {
        let parts = self.pages.chunks(self.limit);
        parts.skip(number - 1).take(1).flatten().copied().collect()
    }

    /// The address of a part of the list on the page with the address `page`.
    pub(crate) fn address(&self, page: &str, part: usize) -> String {
        match page {
            page if !page.is_empty() && !self.has_own_page => {
                format!("{page}/{}/{part}", self.indicator)
            }
            _ => format!("{}/{part}", self.indicator),
        }
    }

    /// The address of the page that has the list, and the number of the part.
    pub(crate) fn split<'a>(&'a self, address: &'a str) -> Option<(&'a str, usize)> {
        let (rest, number) = address.rsplit_once('/')?;
        let page = match rest.strip_suffix(&*self.indicator)? {
            _ if self.has_own_page => Some(rest).filter(|rest| *rest == self.indicator),
            "" => Some(""),
            page => page.strip_suffix('/'),
        }?;
        let number: usize = number
            .parse()
            .ok()
            .filter(|n: &usize| n.to_string() == number)?;
        (1..=self.total().max(1))
            .contains(&number)
            .then_some((page, number))
    }

    /// The links with their HTML: both, that to the next part, and that to the one
    /// before. The addresses are empty if there is no such part.
    pub(crate) fn links(&self, next: &str, prev: &str) -> [String; 3] {
        let link = |url: &str, id: &str, text: &str| match url {
            "" => String::new(),
            url => format!("<a href=\"{url}\" id=\"{id}\">{text}</a>"),
        };
        let next = link(next, "next_page_link", &self.next_text);
        let prev = link(prev, "prev_page_link", &self.prev_text);
        let mut both = vec![&*prev, &*next];
        both.retain(|link| !link.is_empty());
        if self.is_flipped {
            both.reverse();
        }
        let both = match self.is_list {
            true => format!(
                "<ul id=\"pagination\"><li>{}</li></ul>",
                both.join("</li><li>")
            ),
            false => both.join(" "),
        };
        [both, next, prev]
    }
}
