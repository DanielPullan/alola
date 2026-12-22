//! What Pico gives to themes: its pages, filters and functions.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use minijinja::value::{Enumerator, Object, ObjectRepr, Value};
use minijinja::{Error, State};
use serde_json::{Map, Value as Json};

use super::filter_var;
use super::page_tree::{base_name, folder_name};
use super::request::Request;
use super::twig_api::value::{
    Php, array, charge, check_length, entries as items, fail, is_array, item, key, note,
    null_if_missing, php, text, text_key, truth, whole,
};
use super::twig_api::{Args, Helper, filter, form_query, function};
use crate::config::is_truthy;
use crate::content::{
    MISSING_CELLS, MarkdownOptions, encoded_url, missing_cells, render_markdown_with,
};

/// The version of Pico whose behaviour this follows.
pub(crate) const PICO_VERSION: &str = "2.1.4";

/// The variable which holds the [`Request`]. Themes can't use such names.
pub(crate) const REQUEST: &str = "twig_request";

/// The least that `markdown` counts for.
const MARKDOWN_WORK: usize = 60;

/// What making a URL counts for, in bytes.
const URL_BYTES: usize = 10 * 64;

const PAGES_PARAMS: &[&str] = &["start", "depth", "depthOffset", "offset"];
const PARAM_PARAMS: &[&str] = &["name", "filter", "options", "flags"];

pub(crate) const HELPERS: &[Helper] = &[
    filter("content", &[], content),
    filter("link", &["queryData", "dropIndex"], link),
    filter("markdown", &["meta", "singleLine"], markdown),
    filter("url", &[], |state, args| {
        let url = text(args.get(0))?;
        charge(state, 20)?;
        Ok(request()?.fill_url(&url)?.into())
    }),
    function("pages", PAGES_PARAMS, |state, args| {
        pages(state, &request()?, args)
    }),
    function("url_param", PARAM_PARAMS, |state, args| {
        let request = request()?;
        let name = text(args.get(0))?;
        let value = request.query.get(&*name).and_then(Option::as_deref);
        charge(state, value.map_or(0, str::len) / 8)?;
        filter_var::param(value, args)
    }),
    function("twig_variable", &[""], |state, args| {
        variable(state, &text(args.get(0))?)
    }),
    function("twig_context", &["", ""], context),
    function("twig_has_others", &[], |state, _| {
        note(NAMES.with_borrow(Vec::len) * URL_BYTES);
        let given: HashSet<_> = NAMES.with_borrow(|names| names.iter().cloned().collect());
        for name in state.known_variables() {
            if !given.contains(&*name) && !variable(state, &name)?.is_undefined() {
                return Ok(true.into());
            }
        }
        Ok(false.into())
    }),
    // Alola takes no forms, so there never is such a parameter.
    function("form_param", PARAM_PARAMS, |_, args| {
        text(args.get(0))?;
        filter_var::param(None, args)
    }),
];

#[derive(Debug)]
pub(super) struct RequestObject(pub(super) Arc<Request>);

impl Object for RequestObject {
    fn repr(self: &Arc<Self>) -> ObjectRepr {
        ObjectRepr::Plain
    }
}

thread_local! {
    /// The request this thread renders for. Each render has its own thread.
    /// Macros can't see the template's variables, so it isn't looked up there.
    static CURRENT: RefCell<Option<Arc<Request>>> = const { RefCell::new(None) };
    /// The names of the variables it was given, in order.
    static NAMES: RefCell<Vec<Arc<str>>> = const { RefCell::new(Vec::new()) };
}

/// Makes the request in these variables the one of this thread.
pub(crate) fn enter(variables: &Value) {
    let request = variables.get_attr(REQUEST).ok();
    let request =
        request.and_then(|value| Some(value.downcast_object_ref::<RequestObject>()?.0.clone()));
    CURRENT.set(request);
    let names = variables.try_iter().into_iter().flatten();
    NAMES.set(
        names
            .filter_map(|name| name.as_str().map(Arc::from))
            .collect(),
    );
}

/// Pico's variables, in the order of its `getTwigVariables`.
const VARIABLES: [&str; 14] = [
    "config",
    "base_url",
    "plugins_url",
    "themes_url",
    "assets_url",
    "theme_url",
    "site_title",
    "meta",
    "content",
    "pages",
    "previous_page",
    "current_page",
    "next_page",
    "version",
];

/// What Twig keeps in `_context` besides variables.
const TWIG_OWN: [&str; 7] = [
    "loop",
    "varargs",
    "_iterated",
    "_key",
    "_parent",
    "_self",
    "_seq",
];

/// A variable by its name. Undefined if there is none.
fn variable(state: &State, name: &str) -> Result<Value, Error> {
    if TWIG_OWN.contains(&name) {
        return Err(fail(format!(
            "`{name}` in `_context` is Twig's own variable, which is not supported"
        )));
    }
    if name.starts_with("twig_") {
        return Ok(Value::UNDEFINED);
    }
    let found = state.lookup(name).unwrap_or_default();
    // Functions are looked up in the same way.
    Ok(match php(&found) {
        Php::Other => Value::UNDEFINED,
        _ => found,
    })
}

/// All variables, in the order in which they were set. The argument has the
/// names of those which the file itself has set.
fn context(state: &State, args: &Args) -> Result<Value, Error> {
    let mut left: BTreeSet<String> = state
        .known_variables()
        .into_iter()
        .map(|name| name.into_owned())
        .collect();
    note(left.len() * URL_BYTES);
    // With `include … only` a file has other variables, in an order of its own.
    let is_whole = left.contains(REQUEST);
    let has_import = left
        .iter()
        .any(|name| name.starts_with("twig_file_") || name.starts_with("twig_import_"));
    if !is_whole || has_import || left.contains("loop") {
        return Err(fail(
            "all of `_context` is not supported here: with `import`, in a loop, or in a file \
             included with `only`; `_context[name]` works",
        ));
    }
    // Pico has it only for themes which also get `rewrite_url`.
    if !left.contains("rewrite_url") {
        left.remove("is_front_page");
    }
    let set = items(args.get(0));
    let set = set.iter().filter_map(|(_, name)| name.as_str());
    let given = NAMES.with_borrow(Clone::clone);
    let names = VARIABLES
        .into_iter()
        .chain(given.iter().map(|name| &**name))
        .chain(set);
    let mut all = Vec::new();
    for name in names {
        if left.remove(name) {
            let value = variable(state, name)?;
            if !value.is_undefined() {
                all.push((name.into(), value));
            }
        }
    }
    for name in &left {
        if !variable(state, name)?.is_undefined() {
            return Err(fail(format!(
                "all of `_context` is not supported here, as another file has set `{name}`; \
                 `_context[name]` works"
            )));
        }
    }
    if truth(args.get(1)) {
        return Err(fail(
            "all of `_context` is not supported here, as another file has set variables before \
             this one; `_context[name]` works",
        ));
    }
    Ok(array(all))
}

/// The request a template is rendered for.
pub(crate) fn request() -> Result<Arc<Request>, Error> {
    CURRENT
        .with_borrow(Clone::clone)
        .ok_or_else(|| fail("the template was not rendered by a site"))
}

/// Pages by their id: the variable `pages`, or what the function of this name
/// gives. It can be called as well, because templates have one name for both.
#[derive(Debug)]
pub(super) struct Pages {
    pub(super) request: Arc<Request>,
    /// The places of these pages, also in their order. `None` for the whole
    /// site.
    pub(super) some: Option<(HashSet<usize>, Vec<usize>)>,
}

impl Pages {
    fn places(&self) -> Vec<usize> {
        match &self.some {
            Some((_, places)) => places.clone(),
            None => (0..self.request.site.pages.len()).collect(),
        }
    }
}

impl Object for Pages {
    fn get_value(self: &Arc<Self>, key: &Value) -> Option<Value> {
        let site = &self.request.site;
        let at = match key.as_str() {
            Some(id) => site.find(id),
            None if key.is_integer() => site.find(&key.to_string()),
            None => None,
        }?;
        let is_here = self
            .some
            .as_ref()
            .is_none_or(|(some, _)| some.contains(&at));
        is_here.then(|| self.request.page(Some(at)))
    }

    /// The pages and not their ids, as `for page in pages` is translated to
    /// itself.
    fn enumerate(self: &Arc<Self>) -> Enumerator {
        let places = self.places().into_iter();
        Enumerator::Values(places.map(|at| self.request.page(Some(at))).collect())
    }

    fn enumerator_len(self: &Arc<Self>) -> Option<usize> {
        Some(match &self.some {
            Some((_, places)) => places.len(),
            None => self.request.site.pages.len(),
        })
    }

    fn call(self: &Arc<Self>, state: &mut State, args: &[Value]) -> Result<Value, Error> {
        let args = Args::new(PAGES_PARAMS, 0, args.to_vec())?;
        pages(state, &self.request, &args)
    }
}

/// One page, with the names from Pico's `readPages`. The next page leads to
/// this one again, so values are made when they are asked for.
#[derive(Debug)]
pub(super) struct PageObject {
    pub(super) request: Arc<Request>,
    pub(super) at: usize,
}

const PAGE_KEYS: [&str; 15] = [
    "id",
    "url",
    "title",
    "description",
    "author",
    "time",
    "date",
    "date_formatted",
    "hidden",
    "raw_content",
    "meta",
    "content",
    "previous_page",
    "next_page",
    "tree_node",
];

impl PageObject {
    fn get(&self, key: &str) -> Option<Value> {
        let site = &self.request.site;
        let page = &site.pages[self.at];
        let meta = |key: &str| null_if_missing(item(&site.metas[self.at], &key.into()));
        let is_shown = self.request.current == Some(self.at);
        Some(match key {
            "id" => page.id.as_str().into(),
            "url" => {
                note(URL_BYTES + page.id.len());
                self.request.page_url(&page.id).into()
            }
            "title" | "description" | "author" | "time" | "date" | "date_formatted" => {
                if !is_shown && page.is_filled(key) {
                    "".into()
                } else {
                    meta(key)
                }
            }
            "hidden" => {
                let own = || page.meta.get(key).is_some_and(is_truthy);
                (page.hidden || is_shown && own()).into()
            }
            "raw_content" => site.raw_contents[self.at]
                .get_or_init(|| page.raw_content.as_str().into())
                .clone(),
            "meta" => site.metas[self.at].clone(),
            // Pico only has it for the page being shown, and for those which
            // the `content` filter was used on.
            "content" if is_shown => match self.request.content(self.at) {
                Ok(html) => html.into(),
                // Using this value stops the page with the reason.
                Err(reason) => fail(reason).into(),
            },
            "content" => self.request.contents[self.at].get()?.into(),
            "previous_page" => self.request.page(site.siblings(self.at).0),
            "next_page" => self.request.page(site.siblings(self.at).1),
            "tree_node" => tree_node(&self.request, site.tree.node_of(self.at)),
            _ => return None,
        })
    }

    fn entries(&self) -> Vec<(Value, Value)> {
        PAGE_KEYS
            .iter()
            .filter_map(|key| Some(((*key).into(), self.get(key)?)))
            .collect()
    }
}

impl Object for PageObject {
    fn get_value(self: &Arc<Self>, key: &Value) -> Option<Value> {
        self.get(key.as_str()?)
    }

    fn enumerate(self: &Arc<Self>) -> Enumerator {
        Enumerator::Values(self.entries().into_iter().map(|(key, _)| key).collect())
    }
}

/// A place in Pico's page tree.
#[derive(Debug)]
struct TreeNode {
    request: Arc<Request>,
    at: usize,
}

const NODE_KEYS: [&str; 3] = ["id", "page", "children"];

impl TreeNode {
    fn get(&self, key: &str) -> Option<Value> {
        let tree = &self.request.site.tree;
        let node = tree.node(self.at);
        Some(match key {
            "id" => node.id.as_str().into(),
            "page" => self.request.page(Some(node.page?)),
            "children" => {
                tree.children(self.at)?;
                Value::from_object(Children {
                    request: self.request.clone(),
                    of: self.at,
                })
            }
            _ => return None,
        })
    }
}

impl Object for TreeNode {
    fn get_value(self: &Arc<Self>, key: &Value) -> Option<Value> {
        self.get(key.as_str()?)
    }

    fn enumerate(self: &Arc<Self>) -> Enumerator {
        let keys = NODE_KEYS.iter().filter(|key| self.get(key).is_some());
        Enumerator::Values(keys.map(|key| Value::from(*key)).collect())
    }
}

/// The nodes below one, by their ids.
#[derive(Debug)]
struct Children {
    request: Arc<Request>,
    of: usize,
}

impl Children {
    fn entries(&self) -> Vec<(Value, Value)> {
        let tree = &self.request.site.tree;
        let children = tree.children(self.of).unwrap_or_default().iter();
        children
            .map(|&at| (text_key(&tree.node(at).id), tree_node(&self.request, at)))
            .collect()
    }
}

impl Object for Children {
    fn get_value(self: &Arc<Self>, key: &Value) -> Option<Value> {
        let id = text(key).ok()?;
        let at = self.request.site.tree.child(self.of, &id)?;
        Some(tree_node(&self.request, at))
    }

    fn enumerate(self: &Arc<Self>) -> Enumerator {
        Enumerator::Values(self.entries().into_iter().map(|(key, _)| key).collect())
    }

    fn enumerator_len(self: &Arc<Self>) -> Option<usize> {
        Some(self.request.site.tree.children(self.of)?.len())
    }
}

fn tree_node(request: &Arc<Request>, at: usize) -> Value {
    Value::from_object(TreeNode {
        request: request.clone(),
        at,
    })
}

/// The keys and values of one of the objects above. `None` for all else.
pub(crate) fn entries(value: &Value) -> Option<Vec<(Value, Value)>> {
    if let Some(pages) = value.downcast_object_ref::<Pages>() {
        let entry = |at: usize| {
            let request = &pages.request;
            (text_key(&request.site.pages[at].id), request.page(Some(at)))
        };
        return Some(pages.places().into_iter().map(entry).collect());
    }
    if let Some(page) = value.downcast_object_ref::<PageObject>() {
        return Some(page.entries());
    }
    if let Some(children) = value.downcast_object_ref::<Children>() {
        return Some(children.entries());
    }
    let node = value.downcast_object_ref::<TreeNode>()?;
    let items = NODE_KEYS.iter();
    Some(
        items
            .filter_map(|key| Some(((*key).into(), node.get(key)?)))
            .collect(),
    )
}

/// Whether `value` leads to other pages, and those to it again.
pub(crate) fn is_opaque(value: &Value) -> bool {
    value.downcast_object_ref::<PageObject>().is_some()
        || value.downcast_object_ref::<TreeNode>().is_some()
}

/// Whether `value` holds pages, and can be called like `pages`.
pub(crate) fn is_pages(value: &Value) -> bool {
    value.downcast_object_ref::<Pages>().is_some()
}

/// Whether `value` is one of the objects above. None of them is deep.
pub(crate) fn is_pico(value: &Value) -> bool {
    is_opaque(value) || is_pages(value) || value.downcast_object_ref::<Children>().is_some()
}

/// Whether both are the same page or the same place in the tree.
pub(crate) fn is_same(a: &Value, b: &Value) -> bool {
    match (
        a.downcast_object_ref::<PageObject>(),
        b.downcast_object_ref::<PageObject>(),
    ) {
        (Some(a), Some(b)) => a.at == b.at,
        (None, None) => match (
            a.downcast_object_ref::<TreeNode>(),
            b.downcast_object_ref::<TreeNode>(),
        ) {
            (Some(a), Some(b)) => a.at == b.at,
            _ => false,
        },
        _ => false,
    }
}

/// What making HTML of `text` counts for, measured with the slowest texts
/// found. Signs which can mean something and new lines take the most time. Each
/// line also takes longer if lists and quotes are nested deep.
fn markdown_work(text: &str) -> usize {
    let mut work = MARKDOWN_WORK + text.len() / 16;
    let (mut lines, mut deepest) = (1, 0);
    for line in text.split(['\n', '\r']) {
        let start = line.bytes();
        let start = start.take_while(|b| b" \t-+*>.)0123456789".contains(b));
        deepest = start.count().max(deepest);
        lines += 1;
    }
    for byte in text.bytes() {
        work += match byte {
            b'*' | b'~' => 4,
            b'%' | b')' | b',' | b';' | b'=' | b'?' | b'@' | b'{' | b'}' | b'/' => 0,
            _ if byte.is_ascii_punctuation() => 2,
            _ => 0,
        };
    }
    // The cells which are added count before they are there.
    let cells = missing_cells(text).min(MISSING_CELLS);
    work + 4 * cells + lines * (4 + deepest.min(400) / 50)
}

/// Replaces the placeholders in `body` and makes HTML of it. All of it counts
/// before it is done, with `count`.
fn html_of(
    count: impl Fn(usize) -> Result<(), Error>,
    request: &Request,
    body: &str,
    meta: &Map<String, Json>,
    name: &str,
    options: &MarkdownOptions,
) -> Result<String, Error> {
    // Each name is looked for in the whole text, and values can make that
    // much longer.
    let names = request.names_in(body, meta);
    let work = |length: usize| names.saturating_mul(1 + length / 64);
    count(body.len() / 64 + work(body.len()))?;
    let filled = request.fill(body, meta, name);
    let longer = filled.len().saturating_sub(body.len());
    count(work(longer) + markdown_work(&filled))?;
    let html = render_markdown_with(&filled, options)
        .map_err(|reason| fail(format!("{name}: {reason}")))?;
    count(html.len().saturating_sub(filled.len()) / 8)?;
    Ok(html)
}

/// What the `content` filter may use before it counts towards the page's limit.
/// It makes the HTML of each page only once, so no loop can repeat this work.
const CONTENT_WORK: usize = 15_000_000;

thread_local! {
    /// How much of `CONTENT_WORK` is left. Each render has its own thread.
    static CONTENT_LEFT: Cell<usize> = const { Cell::new(CONTENT_WORK) };
}

fn count_content(state: &State, work: usize) -> Result<(), Error> {
    let left = CONTENT_LEFT.get();
    CONTENT_LEFT.set(left.saturating_sub(work));
    charge(state, work.saturating_sub(left))
}

/// Pico's `content` filter: the HTML of the page with this id.
fn content(state: &State, args: &Args) -> Result<Value, Error> {
    let request = request()?;
    let site = &request.site;
    let id = key(args.get(0))?;
    let Some(at) = site.find(&text(&id)?) else {
        return Ok(Value::from(()));
    };
    let page = &site.pages[at];
    let html = match (request.contents[at].get(), page.text()) {
        (Some(html), _) => html.clone(),
        // Gives the reason.
        (None, None) => request.content(at).map_err(fail)?,
        (None, Some(body)) => {
            let name = site.file_name(&page.id);
            let count = |work| count_content(state, work);
            let html = html_of(count, &request, body, &page.meta, &name, &site.markdown)?;
            request.keep_content(at, html.into())
        }
    };
    note(html.len());
    Ok(html.into())
}

/// Pico's `getPageUrl`.
fn link(state: &State, args: &Args) -> Result<Value, Error> {
    let request = request()?;
    charge(state, 5)?;
    let page = args.get(0);
    let query = match args.not_null(1) {
        None => String::new(),
        Some(data) if is_array(data) => form_query(state, data)?,
        Some(data) => match php(data) {
            Php::Text(data) => data.to_owned(),
            _ => return Err(fail("the first argument of `link` must be a map or text")),
        },
    };
    let id = text(page)?;
    let is_object = matches!(php(page), Php::Safe(_));
    let id = match id.strip_suffix("index") {
        _ if !args.given(2).is_none_or(truth) => &*id,
        // PHP compares an object with `===` here.
        Some("") if !is_object => "",
        Some(folder) if folder.ends_with('/') => &folder[..folder.len() - 1],
        _ => &*id,
    };
    // An object is always true to PHP, unless its text was cut.
    let was_cut = id.len() < text(page)?.len();
    let is_home = (id.is_empty() || id == "0") && (!is_object || was_cut);
    let rewrite = request.site.rewrite;
    let url = if is_home {
        request.base_url.clone()
    } else {
        encoded_url(id, &request.base_url, rewrite)
    };
    // PHP takes the text `0` as no query.
    if query.is_empty() || query == "0" {
        return Ok(url.into());
    }
    let sign = if rewrite || is_home { '?' } else { '&' };
    Ok(format!("{url}{sign}{query}").into())
}

/// Pico's `markdownFilter`.
fn markdown(state: &State, args: &Args) -> Result<Value, Error> {
    let request = request()?;
    let body = text(args.get(0))?;
    let mut meta = Map::new();
    let mut length = 0;
    if let Some(given) = args.given(1) {
        if !is_array(given) {
            return Err(fail("the first argument of `markdown` must be a map"));
        }
        for (name, value) in items(given) {
            let value = match php(&value) {
                Php::Null => Json::Null,
                // PHP only takes scalars here, and safe text is an object.
                Php::Array | Php::Other | Php::Safe(_) => continue,
                _ => text(&value)?.into(),
            };
            // These are copies.
            length += name.as_str().map_or(0, str::len) + value.as_str().map_or(0, str::len);
            check_length(length)?;
            meta.insert(text(&name)?.into_owned(), value);
        }
    }
    let options = MarkdownOptions {
        single_line: truth(args.get(2)),
        ..request.site.markdown.clone()
    };
    let html = html_of(
        |work| charge(state, work),
        &request,
        &body,
        &meta,
        "the `markdown` filter",
        &options,
    )?;
    Ok(html.into())
}

/// Pico's `pagesFunction`.
fn pages(state: &State, request: &Arc<Request>, args: &Args) -> Result<Value, Error> {
    let site = &request.site;
    let start = text(args.get(0))?;
    charge(state, 10 + start.len() / 8)?;
    let mut start: &str = &start;
    if base_name(start) == "index" {
        start = folder_name(start);
    }
    let is_root = |name: &str| ["", ".", "/"].contains(&name);
    let mut offset = args.given(3).map_or(Ok(1), whole)?;
    while offset < 0 {
        if is_root(start) {
            offset = 0;
            break;
        }
        start = folder_name(start);
        offset += 1;
    }
    let too_large = || fail("the numbers for `pages` are too large");
    let sum = |a: i64| a.checked_add(offset).ok_or_else(too_large);
    let depth = match args.given(1) {
        Some(depth) if matches!(php(depth), Php::Null) => None,
        Some(depth) => Some(sum(whole(depth)?)?),
        None => Some(offset),
    };
    let depth_offset = sum(whole(args.get(2))?)?;
    if depth.is_some_and(|depth| depth < 0) {
        return Err(fail("the `pages` function doesn't support negative depths"));
    }

    let node = if is_root(start) {
        if depth.is_none() && depth_offset <= 0 {
            return Ok(request.pages(None));
        }
        site.tree.find("", "/")
    } else {
        let folder = folder_name(start);
        if folder == "." {
            site.tree.find("/", base_name(start))
        } else {
            let prefix = if folder == "/" { "" } else { folder };
            let slash = if prefix.is_empty() { "" } else { "/" };
            let id = format!("{prefix}{slash}{}", base_name(start));
            site.tree.find(folder, &id)
        }
    };
    let (found, visited) = node.map_or_else(Default::default, |node| {
        site.tree.pages_from(node, depth, depth_offset)
    });
    charge(state, visited)?;
    Ok(request.pages(Some(found)))
}
