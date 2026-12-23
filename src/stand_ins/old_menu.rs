//! What the old plugin at_navigation does: it prints a nested menu for old themes.

use std::sync::Arc;

use serde_json::Value;

use super::menu::{List, Node, Shown, nested, path};
use crate::content::Page;
use crate::php;

#[derive(Debug)]
pub(crate) struct OldMenu {
    list: List,
    id: String,
    class: String,
    class_li: String,
    class_a: String,
    active: String,
}

impl OldMenu {
    pub(crate) fn new(settings: &Value, pages: &[Page]) -> OldMenu {
        let get = |name: &str, usual: &str| {
            let own = php::to_text(&settings[name]).filter(|_| !settings[name].is_null());
            own.unwrap_or_else(|| usual.to_owned())
        };
        let left_out = |kind: &str| -> Vec<String> {
            let texts = match &settings["exclude"][kind] {
                Value::Null => Vec::new(),
                Value::Array(paths) => paths.iter().filter_map(php::to_text).collect(),
                path => php::to_text(path).into_iter().collect(),
            };
            let folder = |path: String| match path.trim_end_matches('/') {
                "" | "index" => String::new(),
                path => format!("{}/", path.strip_suffix("/index").unwrap_or(path)),
            };
            texts.into_iter().map(folder).collect()
        };
        let (single, folders) = (left_out("single"), left_out("folder"));
        let is_shown = |page: &Page| {
            let way = match path(&page.id) {
                "index" => String::new(),
                way => format!("{way}/"),
            };
            !page.hidden
                && !single.contains(&way)
                && !folders.iter().any(|folder| way.starts_with(folder))
        };
        let mut list = nested(pages, is_shown);
        sort(&mut list, pages);
        OldMenu {
            list,
            id: get("id", "at-navigation"),
            class: get("class", "at-navigation"),
            class_li: get("class_li", "li-item"),
            class_a: get("class_a", "a-item"),
            active: get("activeClass", "is-active"),
        }
    }

    /// The menu for the page that is shown. Titles go in as they are, as with the
    /// plugin.
    pub(crate) fn html(&self, shown: &Shown) -> String {
        if self.list.is_empty() {
            return String::new();
        }
        let items = self.items(&self.list, shown);
        format!(
            "<ul id=\"{}\" class=\"{}\">{items}</ul>",
            self.id, self.class
        )
    }

    fn items(&self, list: &List, shown: &Shown) -> String {
        let mut out = String::new();
        for (_, node) in list {
            let below = node.below.as_ref();
            let below = below.map(|below| format!("<ul>{}</ul>", self.items(below, shown)));
            let below = below.unwrap_or_default();
            let Some(at) = node.page else {
                out += &below;
                continue;
            };
            let page = &shown.pages[at];
            let active = if shown.current == Some(at) {
                &*self.active
            } else {
                ""
            };
            let (url, title) = ((shown.url)(page), title(page));
            let (li, a) = (&self.class_li, &self.class_a);
            out += &format!(
                "<li class=\"{active} {li}\"><a href=\"{url}\" class=\"{active} {a}\" \
                 title=\"{title}\">{title}</a>{below}</li>"
            );
        }
        out
    }
}

fn title(page: &Page) -> String {
    let title = page.meta.get("title").and_then(php::to_text);
    title.unwrap_or_default()
}

/// As PHP sorts what the plugin has: first folders without a page, then pages, then
/// those with others below, and each by title.
fn sort(list: &mut List, pages: &[Page]) {
    for (_, node) in list.iter_mut() {
        if let Some(below) = &mut node.below {
            sort(Arc::make_mut(below), pages);
        }
    }
    let title = |node: &Node| Value::from(node.page.map(|at| title(&pages[at])));
    let rank = |node: &Node| (node.page.is_some(), node.below.is_some());
    list.sort_by(|(_, a), (_, b)| {
        let ranks = rank(a).cmp(&rank(b));
        ranks.then_with(|| php::compare(&title(a), &title(b)))
    });
}
