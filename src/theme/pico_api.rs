//! What Pico gives to themes: its pages, filters and functions.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::sync::{Arc, OnceLock};

use minijinja::value::{Enumerator, Object, ObjectRepr, Value};
use minijinja::{Error, State};
use serde_json::{Map, Value as Json};

use super::filter_var;
use super::page_tree::{base_name, folder_name};
use super::request::{Request, Source};
use super::twig_api::value::{
    Php, array, charge, check_length, entries as items, fail, is_array, item, key, list, note,
    null_if_missing, php, text, text_key, truth, whole,
};
use super::twig_api::{Args, Helper, filter, form_query, function, strip_tags};
use crate::config::is_truthy;
use crate::content::encoded_url;
use crate::stand_ins::{self, menu, search::Search};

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

/// Any number of them, as for `max`.
const PATHS: &[&str] = &[""; 64];

pub(crate) const HELPERS: &[Helper] = &[
    filter("apply_search", &[], apply_search),
    filter("apply_tag_filter", &[], apply_tag_filter),
    filter("content", &[], content),
    filter("exclude", PATHS, |state, args| {
        by_path(state, args, "exclude", menu::exclude)
    }),
    filter("link", &["queryData", "dropIndex"], link),
    filter("markdown", &["meta", "singleLine"], markdown),
    filter("navigation", &[], navigation),
    filter("only", PATHS, |state, args| {
        by_path(state, args, "only", menu::only)
    }),
    filter("url", &[], |state, args| {
        let url = text(args.get(0))?;
        charge(state, 20)?;
        Ok(request()?.fill_url(&url)?.into())
    }),
    function("twig_all_tags", &[], |_, _| {
        let request = request()?;
        let tags = needed(&request.site.extras.tags, "get_all_tags", stand_ins::TAGS)?;
        Ok(list(
            tags.all.iter().map(|tag| tag.as_str().into()).collect(),
        ))
    }),
    function("pages", PAGES_PARAMS, |state, args| {
        pages(state, &request()?, args)
    }),
    // It is new in Pico 3.
    function("twig_page", &["id"], |state, args| {
        let id = text(args.get(0))?;
        charge(state, 10 + id.len() / 8)?;
        let request = request()?;
        Ok(request.page(request.site.find(&id)))
    }),
    function("url_param", PARAM_PARAMS, |state, args| {
        let request = request()?;
        let name = text(args.get(0))?;
        request.note_query();
        let value = request.query.get(&*name).and_then(Option::as_deref);
        charge(state, value.map_or(0, str::len) / 8)?;
        filter_var::param(value, args)
    }),
    function("twig_variable", &[""], |state, args| {
        variable(state, &text(args.get(0))?)
    }),
    function("twig_import", &[""], |_, args| {
        Ok(Value::from_object(Import(text(args.get(0))?.into_owned())))
    }),
    // The file, if the variable still holds the import.
    function("twig_imported", &["", ""], |_, args| {
        let held = args.get(0).downcast_object_ref::<Import>();
        Ok(held.map_or(Value::UNDEFINED, |_| args.get(1).clone()))
    }),
    // Alola takes no forms, so there never is such a parameter.
    function("form_param", PARAM_PARAMS, |_, args| {
        text(args.get(0))?;
        request()?.note_query();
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
}

/// Makes the request in these variables the one of this thread.
pub(crate) fn enter(variables: &Value) {
    let request = variables.get_attr(REQUEST).ok();
    let request =
        request.and_then(|value| Some(value.downcast_object_ref::<RequestObject>()?.0.clone()));
    CURRENT.set(request);
    CONTENT_LEFT.set(CONTENT_WORK);
}

/// What the variable of an `import` tag holds. To Twig it is a file, which can
/// be printed and has macros.
#[derive(Debug)]
struct Import(String);

impl Import {
    fn error(&self) -> Error {
        let name = &self.0;
        fail(format!(
            "`{name}` is an import, which only works in the file with the `import` tag"
        ))
    }
}

impl Object for Import {
    fn repr(self: &Arc<Self>) -> ObjectRepr {
        ObjectRepr::Plain
    }

    fn get_value(self: &Arc<Self>, _: &Value) -> Option<Value> {
        Some(self.error().into())
    }
}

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
    if let Some(import) = found.downcast_object_ref::<Import>() {
        return Err(import.error());
    }
    // Functions are looked up in the same way.
    Ok(match php(&found) {
        Php::Other => Value::UNDEFINED,
        _ => found,
    })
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

const PAGE_KEYS: [&str; 17] = [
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
    "excerpt",
    "reading_time",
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
                self.request.page_url(&page.address).into()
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
            "meta" if is_shown => site.shown_meta(self.at),
            "meta" => site.metas[self.at].clone(),
            // Pico only has it for the page being shown, and for those which
            // the `content` filter was used on.
            "content" if is_shown => match self.request.content(self.at) {
                Ok(html) => html.into(),
                // Using this value stops the page with the reason.
                Err(reason) => fail(reason).into(),
            },
            // With a plugin, every page has it.
            "content" if site.extras.has_contents => match self.html() {
                Ok(html) => html.into(),
                Err(error) => error.into(),
            },
            "content" => self.request.contents[self.at].get()?.into(),
            "excerpt" => {
                let length = site.extras.excerpt?;
                match self.html() {
                    Ok(html) => excerpt(&strip_tags(&html, false), length).into(),
                    Err(error) => error.into(),
                }
            }
            // Not among the keys either.
            "category" => {
                site.extras.categories.as_ref()?;
                meta(key)
            }
            "reading_time" => site.extras.minutes.as_ref()?[self.at].into(),
            "previous_page" => self.request.page(site.siblings(self.at).0),
            "next_page" => self.request.page(site.siblings(self.at).1),
            "tree_node" => tree_node(&self.request, site.tree.node_of(self.at)),
            // Not among the keys, as only pages that were found have it.
            "search_rank" => {
                let (search, wanted) =
                    (site.extras.search.as_ref()?, self.request.wanted.as_ref()?);
                note(Search::work(page, wanted) / 8);
                search.rank(page, wanted).into()
            }
            _ => return None,
        })
    }

    /// The HTML of this page, also if it isn't the one being shown.
    fn html(&self) -> Result<Arc<str>, Error> {
        let count = |work: usize| {
            let left = CONTENT_LEFT.get();
            CONTENT_LEFT.set(left.saturating_sub(work));
            // The next helper counts it.
            note(work.saturating_sub(left).saturating_mul(64));
            Ok(())
        };
        let html = page_html(count, &self.request, self.at)?;
        note(html.len());
        Ok(html)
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

/// A map that takes long to make, for all or most pages of a site. So it is made
/// when a template asks for it.
struct Later {
    make: Box<dyn Fn() -> Vec<(Value, Value)> + Send + Sync>,
    made: OnceLock<Vec<(Value, Value)>>,
}

impl Later {
    fn value(make: impl Fn() -> Vec<(Value, Value)> + Send + Sync + 'static) -> Value {
        Value::from_object(Later {
            make: Box::new(make),
            made: OnceLock::new(),
        })
    }

    fn entries(&self) -> &[(Value, Value)] {
        self.made.get_or_init(&self.make)
    }
}

impl std::fmt::Debug for Later {
    fn fmt(&self, out: &mut std::fmt::Formatter) -> std::fmt::Result {
        out.write_str("Later")
    }
}

impl Object for Later {
    fn get_value(self: &Arc<Self>, key: &Value) -> Option<Value> {
        let key = text_key(&text(key).ok()?);
        let entries = self.entries();
        note(entries.len());
        let found = entries.iter().find(|(name, _)| *name == key)?;
        Some(found.1.clone())
    }

    fn enumerate(self: &Arc<Self>) -> Enumerator {
        Enumerator::Values(self.entries().iter().map(|(key, _)| key.clone()).collect())
    }

    fn enumerator_len(self: &Arc<Self>) -> Option<usize> {
        Some(self.entries().len())
    }
}

/// The variable of the plugin pico_categories_page: the addresses of pages by their
/// titles, and those by their categories.
pub(crate) fn categories(request: &Arc<Request>) -> Option<Value> {
    request.site.extras.categories.as_ref()?;
    let request = request.clone();
    Some(Later::value(move || {
        let site = &request.site;
        let all = site.extras.categories.iter().flatten();
        let links = |pages: &[(String, usize)]| {
            let link = |(title, at): &(String, usize)| {
                let url = request.page_url(&site.pages[*at].address);
                (text_key(title), url.into())
            };
            array(pages.iter().map(link).collect())
        };
        all.map(|(name, pages)| (text_key(name), links(pages)))
            .collect()
    }))
}

/// The variable `nested_pages` of the plugin PicoPagesList.
pub(crate) fn nested_pages(request: &Arc<Request>) -> Option<Value> {
    let nested = request.site.extras.nested.as_ref()?;
    Some(list_of(request, nested.clone()))
}

fn list_of(request: &Arc<Request>, list: Arc<menu::List>) -> Value {
    let request = request.clone();
    Later::value(move || {
        let node = |(name, node): &(String, menu::Node)| {
            let value = match node.below {
                None => request.page(node.page),
                Some(_) => Value::from_object(ListNode {
                    request: request.clone(),
                    node: node.clone(),
                }),
            };
            (text_key(name), value)
        };
        list.iter().map(node).collect()
    })
}

/// A page or folder of `nested_pages` with others below it.
#[derive(Debug)]
struct ListNode {
    request: Arc<Request>,
    node: menu::Node,
}

impl ListNode {
    fn get(&self, key: &str) -> Option<Value> {
        match (key, self.node.page) {
            ("_childs", _) => Some(list_of(&self.request, self.node.below.clone()?)),
            (key, Some(at)) => {
                let request = self.request.clone();
                PageObject { request, at }.get(key)
            }
            ("id", None) => Some(self.node.id.as_str().into()),
            _ => None,
        }
    }
}

impl Object for ListNode {
    fn get_value(self: &Arc<Self>, key: &Value) -> Option<Value> {
        self.get(key.as_str()?)
    }

    fn enumerate(self: &Arc<Self>) -> Enumerator {
        let keys = PAGE_KEYS.iter().chain(&["_childs"]);
        let keys = keys.filter(|key| self.get(key).is_some());
        Enumerator::Values(keys.map(|key| Value::from(*key)).collect())
    }
}

/// The pages that one of the plugin's filters is used on.
fn listed(state: &State, given: &Value, name: &str) -> Result<menu::List, Error> {
    needed(&request()?.site.extras.nested, name, stand_ins::PAGES_LIST)?;
    let node = |(key, value): (Value, Value)| {
        let node = match value.downcast_object_ref::<ListNode>() {
            Some(node) => node.node.clone(),
            None => {
                let page = value.downcast_object_ref::<PageObject>()?;
                menu::Node {
                    id: page.request.site.pages[page.at].id.clone(),
                    page: Some(page.at),
                    below: None,
                }
            }
        };
        Some((key.to_string(), node))
    };
    let list: Option<menu::List> = items(given).into_iter().map(node).collect();
    let list = list.filter(|_| is_array(given)).ok_or_else(|| {
        fail(format!(
            "the `{name}` filter only works with lists of pages"
        ))
    })?;
    charge(state, menu::count(&list))?;
    Ok(list)
}

fn by_path(
    state: &State,
    args: &Args,
    name: &str,
    choose: fn(&menu::List, &[&str]) -> menu::List,
) -> Result<Value, Error> {
    let list = listed(state, args.get(0), name)?;
    let given = (1..).map_while(|at| args.given(at));
    let paths: Option<Vec<&str>> = given.map(Value::as_str).collect();
    let paths = paths.ok_or_else(|| {
        fail(format!(
            "the arguments of `{name}` must be paths, as in {name}('blog/', 'about')"
        ))
    })?;
    charge(state, menu::count(&list) * paths.len())?;
    Ok(list_of(&request()?, Arc::new(choose(&list, &paths))))
}

fn navigation(state: &State, args: &Args) -> Result<Value, Error> {
    let list = listed(state, args.get(0), "navigation")?;
    charge(state, 10 * menu::count(&list))?;
    Ok(with_shown(&*request()?, |shown| shown.html(&list)).into())
}

fn with_shown(request: &Request, print: impl FnOnce(&menu::Shown) -> String) -> String {
    print(&menu::Shown {
        pages: &request.site.pages,
        current: request.current,
        url: &|page| request.page_url(&page.address),
    })
}

/// The variable of the plugin at_navigation, whose only item is a menu in HTML.
pub(crate) fn old_menu(request: &Arc<Request>) -> Option<Value> {
    request.site.extras.old_menu.as_ref()?;
    let request = request.clone();
    Some(Later::value(move || {
        let menu = request.site.extras.old_menu.iter();
        let html = menu.map(|menu| with_shown(&request, |shown| menu.html(shown)));
        html.map(|html| {
            note(html.len());
            ("navigation".into(), Value::from_safe_string(html))
        })
        .collect()
    }))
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
    if let Some(node) = value.downcast_object_ref::<ListNode>() {
        let keys = PAGE_KEYS.iter().chain(&["_childs"]);
        return Some(
            keys.filter_map(|key| Some(((*key).into(), node.get(key)?)))
                .collect(),
        );
    }
    if let Some(later) = value.downcast_object_ref::<Later>() {
        return Some(later.entries().to_vec());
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
        || value.downcast_object_ref::<ListNode>().is_some()
        || value.downcast_object_ref::<TreeNode>().is_some()
}

/// Whether `value` holds pages, and can be called like `pages`.
pub(crate) fn is_pages(value: &Value) -> bool {
    value.downcast_object_ref::<Pages>().is_some()
}

/// Whether `value` is one of the objects above. None of them is deep.
pub(crate) fn is_pico(value: &Value) -> bool {
    is_opaque(value)
        || is_pages(value)
        || value.downcast_object_ref::<Children>().is_some()
        || value.downcast_object_ref::<Later>().is_some()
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
    work + lines * (4 + deepest.min(400) / 50)
}

/// Replaces the placeholders in `body` and makes HTML of it. All of it counts
/// before it is done, with `count`.
fn html_of(
    count: impl Fn(usize) -> Result<(), Error>,
    request: &Request,
    body: &str,
    meta: &Map<String, Json>,
    source: &Source,
    single_line: bool,
) -> Result<String, Error> {
    let file;
    let name = match source {
        Source::Page(page) => {
            file = request.site.file_name(&page.id);
            &file
        }
        Source::Filter(name) => *name,
    };
    // Each name is looked for in the whole text, and values can make that
    // much longer.
    let names = request.names_in(body, meta);
    let work = |length: usize| names.saturating_mul(1 + length / 64);
    count(body.len() / 64 + work(body.len()))?;
    let page_id = match source {
        Source::Page(page) => Some(&*page.id),
        Source::Filter(_) => None,
    };
    let filled = request.fill(body, meta, page_id, name);
    let longer = filled.len().saturating_sub(body.len());
    count(work(longer) + markdown_work(&filled))?;
    let html = request
        .convert(&filled, source, single_line)
        .map_err(fail)?;
    // How much of it is read again is only known now. There is a limit to that,
    // which takes about a second.
    let longer = html.html.len().saturating_sub(filled.len());
    count(longer / 8 + html.read_again / 8)?;
    Ok(html.html)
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
    let html = page_html(|work| count_content(state, work), &request, at)?;
    note(html.len());
    Ok(html.into())
}

/// The HTML of a page, which is made only once.
fn page_html(
    count: impl Fn(usize) -> Result<(), Error>,
    request: &Request,
    at: usize,
) -> Result<Arc<str>, Error> {
    let page = &request.site.pages[at];
    match (request.contents[at].get(), page.text()) {
        (Some(html), _) => Ok(html.clone()),
        // Gives the reason.
        (None, None) => request.content(at).map_err(fail),
        (None, Some(body)) => {
            let source = Source::Page(page);
            let html = html_of(count, request, body, &page.meta, &source, false)?;
            Ok(request.keep_content(at, html.into()))
        }
    }
}

/// The first words of a text, as the plugin PicoExcerpt cuts it: only at spaces.
fn excerpt(text: &str, words: usize) -> String {
    let end = match words.checked_sub(1) {
        Some(before) => text.match_indices(' ').nth(before).map(|(at, _)| at),
        None => Some(0),
    };
    match end {
        Some(end) => format!("{}&hellip;", text[..end].trim()),
        None => text.to_owned(),
    }
}

/// What a plugin gives, which a theme uses under `name`. The error is for a site
/// without the plugin.
fn needed<'a, T>(extra: &'a Option<T>, name: &str, plugin: &str) -> Result<&'a T, Error> {
    extra.as_ref().ok_or_else(|| {
        fail(format!(
            "`{name}` needs the plugin {plugin} (hint: with `{}: [{plugin}]` in the settings, Alola \
             does what the plugin does)",
            stand_ins::SETTING
        ))
    })
}

/// The places of the pages in a list of pages, for the filter `name`.
fn places_in(state: &State, given: &Value, name: &str) -> Result<Vec<usize>, Error> {
    let pages = items(given);
    charge(state, pages.len())?;
    let place = |(_, page): (Value, Value)| Some(page.downcast_object_ref::<PageObject>()?.at);
    let places: Option<Vec<usize>> = pages.into_iter().map(place).collect();
    places.filter(|_| is_array(given)).ok_or_else(|| {
        fail(format!(
            "the `{name}` filter only works with lists of pages"
        ))
    })
}

/// That of the plugin PicoTags.
fn apply_tag_filter(state: &State, args: &Args) -> Result<Value, Error> {
    const NAME: &str = "apply_tag_filter";
    let request = request()?;
    let tags = needed(&request.site.extras.tags, NAME, stand_ins::TAGS)?;
    let mut places = places_in(state, args.get(0), NAME)?;
    if let Some(current) = request.current {
        places = tags.listed(&request.site.pages[current], places);
    }
    Ok(request.pages(Some(places)))
}

/// That of the plugin PicoSearch. As there, it finds nothing on other pages.
fn apply_search(state: &State, args: &Args) -> Result<Value, Error> {
    const NAME: &str = "apply_search";
    let request = request()?;
    let search = needed(&request.site.extras.search, NAME, stand_ins::SEARCH)?;
    let places = places_in(state, args.get(0), NAME)?;
    let Some(wanted) = &request.wanted else {
        return Ok(request.pages(Some(Vec::new())));
    };
    let mut found = Vec::new();
    for at in places {
        let page = &request.site.pages[at];
        if search.may_find(page, wanted) {
            // It goes through a text much faster than templates do.
            charge(state, 1 + Search::work(page, wanted) / 512)?;
            let rank = search.rank(page, wanted);
            if rank > 0.0 {
                found.push((rank, at));
            }
        }
    }
    found.sort_by(|(a, _), (b, _)| b.total_cmp(a));
    let places = found.into_iter().map(|(_, at)| at).collect();
    Ok(request.pages(Some(places)))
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
    let html = html_of(
        |work| charge(state, work),
        &request,
        &body,
        &meta,
        &Source::Filter("the `markdown` filter"),
        truth(args.get(2)),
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
