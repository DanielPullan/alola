//! Pico's page tree, which the `pages` function goes through.

use std::collections::HashMap;

/// Pages by the folder they are in. A folder's index is the folder itself.
#[derive(Debug, Default)]
pub(crate) struct PageTree {
    nodes: Vec<Node>,
    /// The nodes in each folder. The root is `/`, and is itself in ``.
    branches: Vec<Branch>,
    by_name: HashMap<String, usize>,
    /// The node of each page.
    of_page: Vec<usize>,
}

#[derive(Debug, Default)]
struct Branch {
    nodes: Vec<usize>,
    by_id: HashMap<String, usize>,
}

#[derive(Debug)]
pub(crate) struct Node {
    pub(crate) id: String,
    pub(crate) page: Option<usize>,
    branch: Option<usize>,
}

impl PageTree {
    /// Pico's `buildPageTree`. The ids are in the order of the pages.
    pub(crate) fn new<'a>(ids: impl Iterator<Item = &'a str>) -> PageTree {
        let mut tree = PageTree::default();
        for (page, id) in ids.enumerate() {
            let place = id.strip_suffix("/index").unwrap_or(id);
            let (mut branch, name) = match id {
                "index" => ("", "/"),
                _ => (branch_name(folder_name(place)), place),
            };
            let mut is_new = !tree.by_name.contains_key(branch);
            let node = tree.node_in(branch, name);
            tree.nodes[node].page = Some(page);
            tree.of_page.push(node);

            // Add the folders above it. Like PHP, stop at one called `0`.
            while is_new && !branch.is_empty() && branch != "0" {
                let parent = match branch {
                    "/" => "",
                    _ => branch_name(folder_name(branch)),
                };
                is_new = !tree.by_name.contains_key(parent);
                let children = tree.by_name[branch];
                let node = tree.node_in(parent, branch);
                tree.nodes[node].branch = Some(children);
                branch = parent;
            }
        }
        tree
    }

    /// The node `id` in `branch`, made if there is none.
    fn node_in(&mut self, branch: &str, id: &str) -> usize {
        let at = *self.by_name.entry(branch.to_owned()).or_insert_with(|| {
            self.branches.push(Branch::default());
            self.branches.len() - 1
        });
        if let Some(node) = self.find(branch, id) {
            return node;
        }
        self.nodes.push(Node {
            id: id.to_owned(),
            page: None,
            branch: None,
        });
        let node = self.nodes.len() - 1;
        self.branches[at].nodes.push(node);
        self.branches[at].by_id.insert(id.to_owned(), node);
        node
    }

    pub(crate) fn find(&self, branch: &str, id: &str) -> Option<usize> {
        let branch = &self.branches[*self.by_name.get(branch)?];
        branch.by_id.get(id).copied()
    }

    pub(crate) fn node(&self, at: usize) -> &Node {
        &self.nodes[at]
    }

    pub(crate) fn node_of(&self, page: usize) -> usize {
        self.of_page[page]
    }

    pub(crate) fn children(&self, node: usize) -> Option<&[usize]> {
        Some(&self.branches[self.nodes[node].branch?].nodes)
    }

    /// The node `id` right below `node`.
    pub(crate) fn child(&self, node: usize, id: &str) -> Option<usize> {
        let branch = &self.branches[self.nodes[node].branch?];
        branch.by_id.get(id).copied()
    }

    /// The pages from `node` down to `depth`, without those nearer than
    /// `depth_offset`. No depth means all. Also how many nodes it went
    /// through.
    pub(crate) fn pages_from(
        &self,
        node: usize,
        depth: Option<i64>,
        depth_offset: i64,
    ) -> (Vec<usize>, usize) {
        let mut visited = 0;
        let mut found = Vec::new();
        // The next ones are at the end. No recursion, as folders can be deep.
        let mut open = vec![(node, 0)];
        while let Some((node, level)) = open.pop() {
            visited += 1;
            if level >= depth_offset {
                found.extend(self.nodes[node].page);
            }
            if depth.is_none_or(|depth| level < depth) {
                let children = self.children(node).unwrap_or_default();
                open.extend(children.iter().rev().map(|&child| (child, level + 1)));
            }
        }
        (found, visited)
    }
}

fn branch_name(folder: &str) -> &str {
    if folder == "." { "/" } else { folder }
}

/// PHP's `dirname`.
pub(crate) fn folder_name(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return if path.is_empty() { "" } else { "/" };
    }
    match trimmed.rfind('/') {
        None => ".",
        Some(at) => match trimmed[..at].trim_end_matches('/') {
            "" => "/",
            folder => folder,
        },
    }
}

/// PHP's `basename`.
pub(crate) fn base_name(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    trimmed.rsplit('/').next().unwrap_or(trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_cut_as_in_php() {
        for (path, folder, name) in [
            ("", "", ""),
            (".", ".", "."),
            ("/", "/", ""),
            ("a", ".", "a"),
            ("a/", ".", "a"),
            ("/a", "/", "a"),
            ("a/b", "a", "b"),
            ("a/b/", "a", "b"),
            ("a//b", "a", "b"),
            ("a/b/c", "a/b", "c"),
        ] {
            assert_eq!(
                (folder_name(path), base_name(path)),
                (folder, name),
                "{path}"
            );
        }
    }

    #[test]
    fn folders_without_an_index_have_a_node() {
        let tree = PageTree::new(["a/b/c", "index", "z", "a/b/d/index"].into_iter());
        let root = tree.find("", "/").unwrap();
        assert_eq!(tree.pages_from(root, None, 0), (vec![1, 0, 3, 2], 6));
        assert_eq!(tree.pages_from(root, Some(1), 1), (vec![2], 3));
        let folder = tree.find("/", "a").unwrap();
        assert_eq!(tree.node(folder).page, None);
        assert_eq!(tree.pages_from(folder, Some(2), 2), (vec![0, 3], 4));
    }
}
