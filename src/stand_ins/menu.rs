//! What the plugin PicoPagesList does: it lists pages as their folders are nested.

use std::collections::HashMap;
use std::sync::Arc;

use crate::content::Page;
use crate::php;

/// Pages and folders by their names, in the order of the site.
pub(crate) type List = Vec<(String, Node)>;

#[derive(Debug, Clone)]
pub(crate) struct Node {
    pub(crate) id: String,
    /// The place of the page. `None` for a folder without a page of its own.
    pub(crate) page: Option<usize>,
    pub(crate) below: Option<Arc<List>>,
}

/// The way to a page: its id, and for the page of a folder that of the folder.
pub(super) fn path(id: &str) -> &str {
    id.strip_suffix("/index").unwrap_or(id)
}

/// Those that `is_wanted` lets through.
pub(crate) fn nested(pages: &[Page], is_wanted: impl Fn(&Page) -> bool) -> List {
    #[derive(Default)]
    struct Draft {
        page: Option<usize>,
        below: Vec<usize>,
    }
    fn finish(drafts: &[Draft], ways: &[&str], at: usize, pages: &[Page]) -> List {
        let below = drafts[at].below.iter();
        let nodes = below.map(|&at| {
            let (way, draft) = (ways[at], &drafts[at]);
            let node = Node {
                id: draft.page.map_or(way, |page| &pages[page].id).to_owned(),
                page: draft.page,
                below: (!draft.below.is_empty()).then(|| Arc::new(finish(drafts, ways, at, pages))),
            };
            let name = way.rsplit_once('/').map_or(way, |(_, name)| name);
            (name.to_owned(), node)
        });
        nodes.collect()
    }
    // The first one is above all.
    let mut drafts = vec![Draft::default()];
    let mut ways = vec![""];
    let mut known = HashMap::new();
    for (place, page) in pages.iter().enumerate().filter(|(_, page)| is_wanted(page)) {
        let way = path(&page.id);
        let mut at = 0;
        let ends = way.match_indices('/').map(|(end, _)| end);
        for end in ends.chain([way.len()]) {
            let above = at;
            at = *known.entry(&way[..end]).or_insert_with(|| {
                drafts.push(Draft::default());
                ways.push(&way[..end]);
                let new = drafts.len() - 1;
                drafts[above].below.push(new);
                new
            });
        }
        drafts[at].page = Some(place);
    }
    finish(&drafts, &ways, 0, pages)
}

/// How many pages and folders there are in all.
pub(crate) fn count(list: &List) -> usize {
    let below = list.iter().filter_map(|(_, node)| node.below.as_ref());
    list.len() + below.map(|below| count(below)).sum::<usize>()
}

fn is_at(node: &Node, paths: &[&str]) -> bool {
    paths.iter().any(|start| path(&node.id).starts_with(start))
}

/// Without what starts with one of these paths.
pub(crate) fn exclude(list: &List, paths: &[&str]) -> List {
    let kept = list.iter().filter(|(_, node)| !is_at(node, paths));
    let kept = kept.map(|(name, node)| {
        let mut node = node.clone();
        node.below = node.below.map(|below| Arc::new(exclude(&below, paths)));
        (name.clone(), node)
    });
    kept.collect()
}

/// Only what starts with one of these paths. As with the plugin, all of it is at the
/// top then, and of two with the same name the last one counts.
pub(crate) fn only(list: &List, paths: &[&str]) -> List {
    fn add(list: &List, paths: &[&str], found: &mut List, known: &mut HashMap<String, usize>) {
        for (name, node) in list {
            if is_at(node, paths) {
                let at = *known.entry(name.clone()).or_insert(found.len());
                match found.get_mut(at) {
                    Some(same) => same.1 = node.clone(),
                    None => found.push((name.clone(), node.clone())),
                }
            } else if let Some(below) = &node.below {
                add(below, paths, found, known);
            }
        }
    }
    let mut found = List::new();
    add(list, paths, &mut found, &mut HashMap::new());
    found
}

/// What a list needs to know of the site and the page that shows it.
pub(crate) struct Shown<'a> {
    pub(crate) pages: &'a [Page],
    pub(crate) current: Option<usize>,
    pub(crate) url: &'a dyn Fn(&Page) -> String,
}

impl Shown<'_> {
    /// The HTML of the filter `navigation`. Titles go in as they are, as with the
    /// plugin.
    pub(crate) fn html(&self, list: &List) -> String {
        let mut out = String::from("<ul>");
        for (name, node) in list {
            let page = node.page.map(|at| &self.pages[at]);
            if page.is_some_and(|page| page.hidden) {
                continue;
            }
            let below = node.below.as_ref().map(|below| self.html(below));
            let kind = if page.is_some() { "page" } else { "directory" };
            out += &format!("<li class=\"{name} is-{kind}");
            if below.is_some() {
                out += " has-childs";
            }
            let current = self.current.map(|at| &*self.pages[at].id);
            if current == Some(&node.id) {
                out += " is-current is-active";
            } else if current.is_some_and(|current| is_above(path(&node.id), current)) {
                out += " is-active";
            }
            out += "\">";
            out += &match page {
                Some(page) => {
                    let title = page.meta.get("title").and_then(php::to_text);
                    let title = title.filter(|title| !title.is_empty() && title != "0");
                    let title = title.as_ref().unwrap_or(name);
                    format!("<a href=\"{}\">{title}</a>", (self.url)(page))
                }
                None => format!("<span>{name}</span>"),
            };
            out += &below.unwrap_or_default();
            out += "</li>";
        }
        out + "</ul>"
    }
}

fn is_above(folder: &str, id: &str) -> bool {
    id.strip_prefix(folder)
        .is_some_and(|rest| rest.starts_with('/'))
}
