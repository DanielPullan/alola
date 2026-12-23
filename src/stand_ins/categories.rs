//! What the plugin pico_categories_page does: it lists the pages by their category.

use serde_json::Value;

use crate::config::is_truthy;
use crate::content::Page;
use crate::php;

pub(crate) const HEADERS: [(&str, &str); 2] = [("Purpose", "purpose"), ("Category", "category")];

/// Each category, with the titles and places of its pages.
pub(crate) type Categories = Vec<(String, Vec<(String, usize)>)>;

/// In the order of their names, as are the pages. The plugin has hidden pages and
/// drafts too, but its lists have nothing by which a theme could leave them out.
pub(crate) fn of_pages(pages: &[Page]) -> Categories {
    let text = |page: &Page, key: &str| page.meta.get(key).and_then(php::to_text);
    let mut all: Vec<(Value, Value, usize)> = Vec::new();
    for (at, page) in pages.iter().enumerate().filter(|(_, page)| !page.hidden) {
        if page.meta.get("category").is_some_and(is_truthy)
            && let Some(category) = text(page, "category")
        {
            let title = text(page, "title").unwrap_or_default();
            all.push((category.into(), title.into(), at));
        }
    }
    all.sort_by(|a, b| php::compare(&a.0, &b.0).then_with(|| php::compare(&a.1, &b.1)));
    let mut found = Categories::new();
    for (category, title, at) in all {
        let (Value::String(category), Value::String(title)) = (category, title) else {
            continue;
        };
        if found.last().is_none_or(|(last, _)| *last != category) {
            found.push((category, Vec::new()));
        }
        let (_, titles) = found.last_mut().expect("one was just added");
        // Of two with the same title, the plugin has the last.
        titles.pop_if(|(last, _)| *last == title);
        titles.push((title, at));
    }
    found
}
