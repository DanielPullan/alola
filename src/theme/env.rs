//! A theme's templates, translated and ready to render.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use minijinja::value::Value;
use minijinja::{AutoEscape, Environment, Error, ErrorKind, Output, State, UndefinedBehavior};

use super::pico_api;
use super::translate::{
    NameKind, NamedFiles, OddLoop, Shown, TranslateError, required_names, syntax,
    translate_and_list,
};
#[cfg(target_family = "wasm")]
use super::twig_api::value::stop_clock;
use super::twig_api::value::{
    Php, charge, escape, fail, is_array, item, list, note, php, start_clock, text, truth, values,
};
use super::twig_api::{self, Args, Helper, function};
use crate::config::leads_out;
use crate::content::is_ignored;
use crate::real_path::{real_path, shown};
use crate::windows;

/// How much work one page may take. One is about one step of a template, or
/// 64 bytes of text. Large sites need far less than this.
const FUEL: u64 = 5_000_000;

/// How deep includes, macros and blocks may be nested. An include counts for
/// 10, a macro for 4.
const RECURSION_LIMIT: usize = 200;

/// How deep `include … only` may be nested. Each has a limit of its own.
const INCLUDE_LIMIT: u32 = 4;

/// How long one page may take. The work limit should end a page long before.
/// This is for what it misses.
const TIME_LIMIT: Duration = Duration::from_secs(10);

/// Enough for both limits together, also without optimisation.
const STACK: usize = 32 * 1024 * 1024;

/// The largest template read, in bytes.
const SIZE_LIMIT: u64 = 4 * 1024 * 1024;

/// How many folders deep templates are looked for.
const FOLDER_LIMIT: usize = 32;

/// The longest name a template can have, in bytes. No file has a longer one.
const NAME_LIMIT: usize = 4096;

/// How many places with another `loop` than Pico's are named.
const LOOP_WARNINGS: usize = 10;

/// Why some links are not used.
const OUTSIDE: &str = "left out, as it is a link to outside the theme";
const NO_FILE: &str = "left out, as it is a link to no file";
const LINKED_FOLDER: &str = "left out, as links to folders are not followed";

/// What looking for one template counts for, in bytes.
const NAME_BYTES: usize = 20 * 64;

const INCLUDE: Helper = function("twig_include", &["", "", ""], twig_include);
const NAMES: Helper = function("twig_names", &["", ""], twig_names);
const SOURCE: Helper = function("twig_source", &["name", "ignoreMissing"], twig_source);

/// The function which stands in for a bad template. Themes can't use such
/// names.
const BROKEN: &str = "twig_broken";

/// The templates of one theme.
#[derive(Clone)]
pub struct ThemeEnv {
    env: Environment<'static>,
    /// Things that are wrong but don't stop the theme.
    pub warnings: Vec<String>,
    /// What is wrong with each template that can't be used. Only pages which
    /// need one of them fail.
    pub errors: Vec<TranslateError>,
    /// The template of each of `errors`.
    broken: Vec<String>,
    /// What the working templates name.
    pub(crate) uses: Vec<Use>,
    /// Whether a file could not be read. That may be over soon.
    pub(crate) has_unread: bool,
    /// The links with the names of templates.
    pub(crate) links: Vec<PathBuf>,
    /// How long one page may take.
    pub time_limit: Duration,
    pub(crate) stack: usize,
    files: LoadedFiles,
}

/// What a page needs of the theme besides its templates.
#[derive(Clone, Default)]
struct LoadedFiles {
    /// The theme's folder, if it comes from one.
    folder: Option<Arc<Path>>,
    /// What `source()` gives, by name, or why it can't.
    texts: Arc<BTreeMap<String, Result<Arc<str>, String>>>,
    /// The links to files and folders which aren't used, by name, and why.
    unused: Arc<BTreeMap<String, &'static str>>,
    /// Those of them which a tag names in full. The owner knows.
    refused: Arc<BTreeSet<String>>,
    /// All names that tags have in full, and whether for the text of the file.
    named: Arc<BTreeSet<(String, bool)>>,
}

/// The files which one tag of a template names.
#[derive(Debug, Clone)]
pub(crate) struct Use {
    pub(crate) template: String,
    /// As errors name the template.
    pub(crate) place: String,
    pub(crate) named: NamedFiles,
}

/// Why a page can't be made.
#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    /// It has nothing to do with the theme, and may work a moment later.
    #[error("the server is too busy to make this page, as it can't start a thread: {0}")]
    Busy(#[source] std::io::Error),
    /// Starts with the file and the line in the theme.
    #[error("{0}")]
    Template(String),
    #[error("{0}")]
    Other(String),
}

/// A template's name, the file as errors name it, and what is in it.
type Source<'a> = (&'a str, String, Result<&'a str, TranslateError>);

impl std::fmt::Debug for ThemeEnv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<&str> = self.env.templates().map(|(name, _)| name).collect();
        f.debug_struct("ThemeEnv")
            .field("templates", &names)
            .field("warnings", &self.warnings)
            .field("errors", &self.errors)
            .finish()
    }
}

impl ThemeEnv {
    /// Loads every `.twig` file under `theme_dir` which isn't hidden, and the
    /// other files which these name, with escaping on. It is strict: one bad
    /// template is an error, and all of them are given.
    pub fn load(theme_dir: &Path) -> Result<ThemeEnv, Vec<TranslateError>> {
        ThemeEnv::load_lenient(theme_dir)?.strict()
    }

    /// Loads a theme which may have bad templates. They are in `errors`. It
    /// only fails if the folder can't be read or has no templates.
    pub fn load_lenient(theme_dir: &Path) -> Result<ThemeEnv, Vec<TranslateError>> {
        ThemeEnv::load_for_pages(theme_dir, &BTreeSet::new())
    }

    /// The same for an old theme, whose pages can have an `.html` file as their
    /// template. `page_templates` are the names with `.twig` that pages need.
    pub(crate) fn load_for_pages(
        theme_dir: &Path,
        page_templates: &BTreeSet<String>,
    ) -> Result<ThemeEnv, Vec<TranslateError>> {
        let mut files = Files::default();
        match real_path(theme_dir) {
            Ok(root) if root.is_dir() => files.scan(&root, theme_dir, "", 0),
            Ok(_) => files.fail(theme_dir, "the theme is not a folder"),
            Err(e) => files.fail(theme_dir, format!("cannot read the theme folder: {e}")),
        }
        for name in page_templates {
            let is_there = normal_name(name).is_some_and(|name| files.found.contains_key(&name));
            if let Some(html) = normal_name(&html_name(name)).filter(|_| !is_there) {
                files.find(&html);
            }
        }
        if files.errors.is_empty() && files.found.is_empty() {
            files.fail(theme_dir, "the theme has no templates");
        }
        if !files.errors.is_empty() {
            return Err(files.errors);
        }
        let mut builder = Builder::new(true);
        for (name, (path, source)) in &files.found {
            let source = source.as_deref().map_err(Clone::clone);
            builder.add((name, path.clone(), source));
        }
        // What these name can name others in turn.
        let mut texts = BTreeMap::new();
        let mut all_named = BTreeSet::new();
        let mut next = 0;
        while let Some(tag) = builder.theme.uses.get(next) {
            let named = tag.named.clone();
            next += 1;
            for name in named.files.iter().filter_map(|name| normal_name(name)) {
                if named.is_text {
                    if !texts.contains_key(&name)
                        && let Some((_, text)) = files.find(&name)
                    {
                        let text = match text {
                            Ok(text) => Ok(Arc::from(&**text)),
                            Err(e) => {
                                let whole = e.to_string();
                                // Visitors see this one.
                                let e = format!("{name}:{}: {} (hint: {})", e.line, e.msg, e.hint);
                                files.warnings.push(whole);
                                Err(e)
                            }
                        };
                        texts.insert(name.clone(), text);
                    }
                } else if !builder.theme.has(&name)
                    && let Some((path, source)) = files.find(&name)
                {
                    let source = source.as_deref().map_err(Clone::clone);
                    builder.add((&name, path.clone(), source));
                }
                all_named.insert((name, named.is_text));
            }
        }
        let mut theme = builder.finish();
        theme.files = LoadedFiles {
            folder: Some(theme_dir.into()),
            texts: Arc::new(texts),
            unused: Arc::new(files.unused),
            refused: Arc::new(files.refused),
            named: Arc::new(all_named),
        };
        files.warnings.append(&mut theme.warnings);
        theme.warnings = files.warnings;
        theme.has_unread = files.has_unread;
        theme.links = files.links;
        Ok(theme)
    }

    fn strict(self) -> Result<ThemeEnv, Vec<TranslateError>> {
        if self.errors.is_empty() {
            Ok(self)
        } else {
            Err(self.errors)
        }
    }

    /// Makes a theme of templates given by name and Twig source. As strict as
    /// `load`.
    pub fn from_sources(
        sources: &[(&str, &str)],
        escapes: bool,
    ) -> Result<ThemeEnv, Vec<TranslateError>> {
        let mut builder = Builder::new(escapes);
        for (name, source) in sources {
            builder.add((name, (*name).to_owned(), Ok(source)));
        }
        let mut theme = builder.finish();
        let texts = sources
            .iter()
            .map(|(name, source)| ((*name).to_owned(), Ok(Arc::from(*source))));
        theme.files.texts = Arc::new(texts.collect());
        theme.strict()
    }

    /// Whether templates escape what they print. It is off for a site with
    /// `autoescape: false`.
    pub(crate) fn set_escapes(&mut self, escapes: bool) {
        self.env
            .set_formatter(move |out, _, value| print(out, value, escapes));
    }

    /// The first template, by name, which reads one of these variables.
    pub(crate) fn reader_of(&self, variables: &[&str]) -> Option<&str> {
        let templates = self.env.templates().filter(|(_, template)| {
            let read = template.undeclared_variables(false);
            variables.iter().any(|name| read.contains(*name))
        });
        templates.map(|(name, _)| name).min()
    }

    /// Whether the theme has this template.
    pub fn has(&self, template: &str) -> bool {
        normal_name(template).is_some_and(|name| self.env.get_template(&name).is_ok())
    }

    /// Whether the theme has this template, and it isn't broken.
    pub(crate) fn has_working(&self, template: &str) -> bool {
        self.has(template) && normal_name(template).is_some_and(|name| !self.broken.contains(&name))
    }

    /// The broken templates by name, with what is wrong.
    pub(crate) fn broken(&self) -> impl Iterator<Item = (&str, &TranslateError)> {
        self.broken.iter().map(String::as_str).zip(&self.errors)
    }

    /// Renders a template by its name, such as `index.twig`. The helpers need
    /// the variables of `Site::context`.
    ///
    /// The error is a [`RenderError`].
    pub fn render(&self, template: &str, ctx: Value) -> Result<String> {
        let name = normal_name(template).unwrap_or_default();
        self.on_own_stack(template, || {
            INCLUDES.set(0);
            pico_api::enter(&ctx);
            FILES.set(self.files.clone());
            start_clock(self.time_limit);
            let template = self
                .env
                .get_template(&name)
                .map_err(|_| RenderError::Other(no_template(&[template])))?;
            template.render(ctx).map_err(|e| self.describe(&e))
        })
    }

    /// So that a deep template can't use up the caller's stack.
    #[cfg(not(target_family = "wasm"))]
    fn on_own_stack(
        &self,
        template: &str,
        render: impl FnOnce() -> Result<String, RenderError> + Send,
    ) -> Result<String> {
        std::thread::scope(|scope| {
            let thread = std::thread::Builder::new()
                .stack_size(self.stack)
                .spawn_scoped(scope, render)
                .map_err(RenderError::Busy)?;
            let failed =
                |_| RenderError::Other(format!("the template engine failed on \"{template}\""));
            Ok(thread.join().map_err(failed)??)
        })
    }

    /// There are no threads here. `.cargo/config.toml` gives the program a
    /// large stack instead.
    #[cfg(target_family = "wasm")]
    fn on_own_stack(
        &self,
        _: &str,
        render: impl FnOnce() -> Result<String, RenderError>,
    ) -> Result<String> {
        let result = render();
        stop_clock();
        Ok(result?)
    }

    /// The tags for which no file is there.
    pub(crate) fn lost(&self) -> impl Iterator<Item = &Use> {
        let is_there = |tag: &Use, name: &str| match tag.named.is_text {
            true => self.files.text(name).is_some(),
            false => self.has(name),
        };
        self.uses.iter().filter(move |tag| {
            let mut files = tag.named.files.iter();
            tag.named.is_needed && !files.any(|name| is_there(tag, name))
        })
    }

    /// The names of the files that templates name, other than `.twig` files. They
    /// may not be there.
    pub(crate) fn other_files(&self) -> impl Iterator<Item = String> {
        let names = self.uses.iter().flat_map(|tag| &tag.named.files);
        names
            .filter_map(|name| normal_name(name))
            .filter(|name| !name.ends_with(".twig"))
    }

    /// The one of them that `error`, which says `detail`, is about.
    fn lost_at(&self, error: &Error, detail: &str) -> Option<&Use> {
        self.lost().find(|tag| {
            Some(&*tag.template) == error.name()
                && Some(tag.named.line) == error.line()
                && tag.named.files.iter().any(|name| detail.contains(name))
        })
    }

    /// The file, line and reason of an error. minijinja wraps errors in included
    /// files, so the innermost is the one to show.
    fn describe(&self, error: &Error) -> RenderError {
        let mut place = error;
        let mut next = std::error::Error::source(error);
        while let Some(inner) = next.and_then(|inner| inner.downcast_ref::<Error>()) {
            if inner.name().is_some() {
                place = inner;
            }
            next = inner.source_of();
        }
        let msg = match (place.kind(), place.detail()) {
            (ErrorKind::OutOfFuel, _) => {
                "the page takes too much work; a loop may be too long".to_owned()
            }
            (_, Some("recursion limit exceeded")) => {
                "includes, macros or blocks are nested too deep, or use themselves without end"
                    .to_owned()
            }
            (ErrorKind::TemplateNotFound, Some(detail)) => quoted(detail)
                .and_then(|name| self.files.not_loaded(name, false))
                .or_else(|| Some(no_template(&self.lost_at(place, detail)?.named.files)))
                .unwrap_or_else(|| detail.to_owned()),
            (_, Some(detail)) => detail.to_owned(),
            (kind, None) => kind.to_string(),
        };
        match (place.name(), place.line()) {
            (Some(name), Some(line)) => RenderError::Template(format!("{name}:{line}: {msg}")),
            (Some(name), None) => RenderError::Template(format!("{name}: {msg}")),
            _ => RenderError::Other(msg),
        }
    }

    /// The names from `required_names` which are not there.
    pub fn missing_names(&self) -> Vec<(NameKind, &'static str)> {
        let is_known = |kind, name: &str| {
            let mut state = self.env.empty_state();
            let unknown = match kind {
                NameKind::Filter => {
                    let result = state.apply_filter(name, &[]);
                    result.is_err_and(|e| e.kind() == ErrorKind::UnknownFilter)
                }
                NameKind::Test => {
                    let result = state.perform_test(name, &[]);
                    result.is_err_and(|e| e.kind() == ErrorKind::UnknownTest)
                }
                NameKind::Function => !self.env.globals().any(|(known, _)| known == name),
                NameKind::Method => {
                    twig_api::unknown_method(&mut state, &"".into(), name, &["".into()]).is_err()
                }
            };
            !unknown
        };
        let mut names = required_names();
        names.retain(|(kind, name)| !is_known(*kind, name));
        names
    }
}

/// Makes a theme of one template after the other.
struct Builder {
    theme: ThemeEnv,
    /// What is wrong with each broken template.
    reasons: HashMap<String, String>,
    /// The places where templates read `loop` without a loop of their own.
    loop_reads: Vec<(Part, String)>,
    /// The parts which show each part, also without a loop of their own.
    shown_by: HashMap<Part, Vec<Part>>,
    odd_loops: Vec<(String, OddLoop, Vec<Part>)>,
}

/// A part of a theme that can be shown in another.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Part {
    File(String),
    /// All blocks of this name, whatever the file.
    Block(String),
    /// A file whose name isn't fixed.
    Any,
}

impl Part {
    fn all(shown: Shown) -> Vec<Part> {
        match shown {
            Shown::Here => Vec::new(),
            Shown::Block(name) => vec![Part::Block(name)],
            Shown::Files(names) => {
                let names = names.iter().filter_map(|name| normal_name(name));
                names.map(Part::File).collect()
            }
            Shown::Any => vec![Part::Any],
        }
    }
}

impl Builder {
    fn new(escapes: bool) -> Builder {
        let theme = ThemeEnv {
            env: environment(escapes),
            warnings: Vec::new(),
            errors: Vec::new(),
            broken: Vec::new(),
            uses: Vec::new(),
            has_unread: false,
            links: Vec::new(),
            time_limit: TIME_LIMIT,
            stack: STACK,
            files: LoadedFiles::default(),
        };
        Builder {
            theme,
            reasons: HashMap::new(),
            loop_reads: Vec::new(),
            shown_by: HashMap::new(),
            odd_loops: Vec::new(),
        }
    }

    fn add(&mut self, (name, file, source): Source) {
        let ThemeEnv {
            env,
            errors,
            broken,
            uses,
            warnings,
            ..
        } = &mut self.theme;
        let translated = source.and_then(|source| translate_and_list(source, &file));
        let added = translated.and_then(|translated| {
            let added = env.add_template_owned(name.to_owned(), translated.source);
            let place = file.clone();
            added
                .map(|()| {
                    for (line, seen) in translated.loop_uses {
                        let own = match seen.block {
                            Some(block) => Part::Block(block),
                            None => Part::File(name.to_owned()),
                        };
                        if seen.shown == Shown::Here {
                            self.loop_reads.push((own, format!("{place}:{line}")));
                            continue;
                        }
                        for part in Part::all(seen.shown) {
                            self.shown_by.entry(part).or_default().push(own.clone());
                        }
                    }
                    let odd = translated.odd_loops.into_iter().map(|(line, kind, shown)| {
                        (format!("{place}:{line}"), kind, Part::all(shown))
                    });
                    self.odd_loops.extend(odd);
                    warnings.extend(translated.odd_maps.iter().map(|line| {
                        format!(
                            "{place}:{line}: `map` gives the list back as it is, as Pico has a `map` of \
                             its own that takes no function (hint: `|map('title')` gives one value of \
                             each item, and a loop does all else)"
                        )
                    }));
                    uses.extend(translated.named.into_iter().map(|named| Use {
                        template: name.to_owned(),
                        place: format!("{place}:{}", named.line),
                        named,
                    }));
                })
                .map_err(|error| TranslateError {
                    file,
                    line: error.line().unwrap_or(1),
                    col: 1,
                    msg: error.detail().unwrap_or("syntax error").to_owned(),
                    hint: "check that every tag on this line is right and closed".into(),
                })
        });
        if let Err(error) = added {
            broken.push(name.to_owned());
            let reason = format!("{} (hint: {})", error.msg, error.hint);
            self.reasons.insert(name.to_owned(), reason);
            // A template which fails on the same line, however it is used.
            let lines = "\n".repeat(error.line.saturating_sub(1));
            let stand_in = format!("{lines}{{{{ {BROKEN}() }}}}");
            let added = env.add_template_owned(name.to_owned(), stand_in);
            debug_assert!(added.is_ok());
            errors.push(error);
        }
    }

    /// The parts of the theme which read a `loop` from around them, or show a
    /// part that does. Each with the place that reads it.
    fn loop_readers(&self) -> HashMap<&Part, &str> {
        let mut readers = HashMap::new();
        let reads = self.loop_reads.iter();
        let mut next: Vec<(&Part, &str)> = reads.map(|(part, place)| (part, &**place)).collect();
        // It could be any of them.
        next.extend(next.first().map(|(_, place)| (&Part::Any, *place)));
        // The first place wins.
        next.reverse();
        while let Some((part, place)) = next.pop() {
            if readers.contains_key(part) {
                continue;
            }
            readers.insert(part, place);
            let around = self.shown_by.get(part).into_iter().flatten();
            next.extend(around.map(|part| (part, place)));
        }
        readers
    }

    /// The places where a page can have another `loop` than in Pico. For most of
    /// them that only matters if what they show reads it.
    fn loop_warnings(&self) -> Vec<String> {
        let readers = self.loop_readers();
        let warning = |(place, kind, shown): &(String, OddLoop, Vec<Part>)| {
            let reader = shown.iter().find_map(|part| readers.get(part));
            match (kind, reader) {
                (OddLoop::Parent, Some(reader)) => Some(format!(
                    "{place}: `parent()` in a loop which doesn't use `loop`: the parent's block can read \
                 it here, but not in Pico, and {reader} reads `loop` (hint: \
                 `{{% set n = loop.index %}}` before it makes both the same)"
                )),
                (OddLoop::Else, Some(reader)) => Some(format!(
                    "{place}: a block or an include in the `else` of a loop: in Pico it can still read \
                 `loop` there, but not here, and {reader} reads `loop` (hint: keep it out of the \
                 `else`)"
                )),
                (OddLoop::List, _) => Some(format!(
                    "{place}: `loop` in the list of an inner loop: Pico only has it if the outer loop \
                 uses it in another place too (hint: `{{% set n = loop.index %}}` before the inner \
                 loop makes both the same)"
                )),
                (_, None) => None,
            }
        };
        // Those which differ for sure come first.
        let (sure, others): (Vec<_>, Vec<_>) =
            (self.odd_loops.iter()).partition(|(_, kind, _)| *kind == OddLoop::List);
        let all = sure.into_iter().chain(others);
        let mut warnings: Vec<String> = all.filter_map(warning).collect();
        if warnings.len() > LOOP_WARNINGS {
            let more = warnings.len() - LOOP_WARNINGS;
            warnings.truncate(LOOP_WARNINGS);
            warnings.push(format!(
                "{more} more places where `loop` differs from Pico's"
            ));
        }
        warnings
    }

    fn finish(self) -> ThemeEnv {
        let warnings = self.loop_warnings();
        let Builder {
            mut theme, reasons, ..
        } = self;
        theme.warnings.extend(warnings);
        let broken = move |state: &State| -> Result<Value, Error> {
            let reason = reasons.get(state.name()).cloned();
            Err(fail(reason.unwrap_or_default()))
        };
        theme.env.add_function(BROKEN, broken);
        theme
    }
}

fn environment(escapes: bool) -> Environment<'static> {
    let mut env = Environment::new();
    env.set_debug(false);
    env.set_syntax(syntax());
    env.set_undefined_behavior(UndefinedBehavior::Chainable);
    // Always on. Otherwise what `set` and macros give isn't marked as safe.
    env.set_auto_escape_callback(|_| AutoEscape::Html);
    env.set_formatter(move |out, _, value| print(out, value, escapes));
    env.set_fuel(Some(FUEL));
    env.set_recursion_limit(RECURSION_LIMIT);
    env.set_path_join_callback(|name, _| match normal_name(name) {
        Some(normal) => Cow::Owned(normal),
        // Such names are never there.
        None if name.len() > NAME_LIMIT => Cow::Owned(format!("{}\0", start_of(name))),
        None => Cow::Borrowed(name),
    });
    // These replace minijinja's own of the same name. Translated templates also
    // use its `range`, `namespace` and `defined`.
    for helper in twig_api::helpers()
        .chain(pico_api::HELPERS)
        .chain([&INCLUDE, &NAMES, &SOURCE])
    {
        twig_api::register(&mut env, helper);
    }
    env.set_unknown_method_callback(twig_api::unknown_method);
    env
}

/// Prints a value as Twig does.
fn print(out: &mut Output, value: &Value, escapes: bool) -> Result<(), Error> {
    let printed = match php(value) {
        Php::Null | Php::Bool(false) => return Ok(()),
        Php::Array => {
            return Err(fail(
                "a list or map can't be printed; print one of its values, or use `join`",
            ));
        }
        Php::Text(plain) if escapes => escape(plain)?.into(),
        _ => text(value)?,
    };
    out.write_str(&printed).map_err(Error::from)
}

/// `name` without `.`, `..` and double slashes, as in Twig's loader. `None`
/// if it leads out of the theme or is too long.
pub(crate) fn normal_name(name: &str) -> Option<String> {
    if name.len() > NAME_LIMIT || name.contains('\0') {
        return None;
    }
    let name = name.replace('\\', "/");
    let mut parts = Vec::new();
    for part in name.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// The other name that a page's template can have in an old theme. As in Pico,
/// it has no folder.
pub(crate) fn html_name(template: &str) -> String {
    let file = template.rsplit('/').next().unwrap_or_default();
    format!("{}.html", file.strip_suffix(".twig").unwrap_or(file))
}

/// Why a theme never has a template with this name, whatever its files are.
pub(crate) fn never_loaded(name: &str) -> Option<&'static str> {
    let is_hidden = normal_name(name)?
        .split('/')
        .any(|part| is_ignored(part.as_bytes()));
    is_hidden.then_some(
        "hidden files are not loaded: no part of the name may start with a dot, or end with `~` or \
         `#`",
    )
}

/// What to say if the theme has none of these templates.
pub(crate) fn no_template(names: &[impl AsRef<str>]) -> String {
    let names: Vec<_> = names.iter().map(|name| missing(name.as_ref())).collect();
    none_of(&names)
}

/// The start of a name, and why it is never there. It is short, as a template
/// can make very long names.
fn missing(name: &str) -> (String, Option<&'static str>) {
    (start_of(name), never_loaded(name))
}

fn none_of(names: &[(String, Option<&str>)]) -> String {
    let quoted: Vec<String> = names
        .iter()
        .map(|(name, _)| format!("\"{name}\""))
        .collect();
    let mut msg = format!("the theme has no template {}", quoted.join(" or "));
    let reasons: BTreeSet<&str> = names.iter().filter_map(|(_, reason)| *reason).collect();
    for reason in reasons {
        msg += "; ";
        msg += reason;
    }
    msg
}

trait SourceOf {
    fn source_of(&self) -> Option<&(dyn std::error::Error + 'static)>;
}

impl SourceOf for Error {
    fn source_of(&self) -> Option<&(dyn std::error::Error + 'static)> {
        std::error::Error::source(self)
    }
}

thread_local! {
    /// How many `include … only` are open. Each render has its own thread.
    static INCLUDES: Cell<u32> = const { Cell::new(0) };

    /// Those of the theme which this thread renders.
    static FILES: RefCell<LoadedFiles> = RefCell::default();
}

impl LoadedFiles {
    fn text(&self, name: &str) -> Option<&Result<Arc<str>, String>> {
        self.texts.get(&normal_name(name)?)
    }

    /// Why this name isn't used: it is a link, or in a linked folder.
    fn unused(&self, name: &str) -> Option<&'static str> {
        let ends = name.match_indices('/').map(|(end, _)| end);
        ends.chain([name.len()])
            .find_map(|end| self.unused.get(&name[..end]).copied())
    }

    /// What to say if the file is there but wasn't loaded, most often as no tag
    /// names it outright. Pico would show it. `.twig` files are always loaded,
    /// but only as templates.
    fn not_loaded(&self, name: &str, is_text: bool) -> Option<String> {
        let normal = normal_name(name)?;
        let is_known = !is_text && normal.ends_with(".twig")
            || never_loaded(&normal).is_some()
            || self.refused.contains(&normal);
        if is_known || !self.folder.as_ref()?.join(&normal).is_file() {
            return None;
        }
        let start = format!("the theme has the file \"{}\", but", start_of(&normal));
        if let Some(reason) = self.unused(&normal) {
            return Some(format!("{start} it is {reason}"));
        }
        if self.named.contains(&(normal, is_text)) {
            // It has just come, or the disk takes other letters as the same.
            return Some(format!(
                "{start} there was none of exactly this name when the site was read (hint: look at \
                 capital and small letters)"
            ));
        }
        let (tag, example) = if is_text {
            ("source()", "{{ source('…') }}")
        } else {
            ("a tag", "{% include '…' %}")
        };
        Some(format!(
            "{start} it isn't loaded, as this name is only known while the page is made (hint: \
             write the whole name in {tag} somewhere, as in `{example}`; that can be inside an `if` \
             which is never true)"
        ))
    }
}

/// The name in one of minijinja's messages, such as `template "a.html" does not
/// exist`. `include` and `import` have another message, with `'`.
fn quoted(detail: &str) -> Option<&str> {
    let start = detail.find(['"', '\''])?;
    let quote = char::from(detail.as_bytes()[start]);
    let name = &detail[start + 1..];
    Some(&name[..name.rfind(quote)?])
}

/// The start of a name, for errors.
fn start_of(name: &str) -> String {
    name.chars().take(100).collect()
}

/// Whether an `include` with no names at all is an error.
fn check_names(names: &[Value], ignore: &Value) -> Result<(), Error> {
    if names.is_empty() && !truth(ignore) {
        return Err(fail(
            "`include` got an empty list, so there is no file to show; name one, or add `ignore \
             missing`",
        ));
    }
    Ok(())
}

/// The names `include` has to try, which count here. The second argument is
/// whether it has `ignore missing`.
fn twig_names(state: &State, args: &Args) -> Result<Value, Error> {
    let names = args.get(0);
    let is_list = is_array(names);
    let tried = if is_list {
        values(names)
    } else {
        vec![names.clone()]
    };
    if is_list {
        check_names(&tried, args.get(1))?;
    }
    note(tried.len() * NAME_BYTES);
    charge(state, 0)?;
    for name in tried.iter().filter_map(Value::as_str) {
        if find_template(state, name)?.is_some() {
            break;
        }
    }
    Ok(if is_list { list(tried) } else { names.clone() })
}

/// The name of a template as it is loaded. Fails if the file is there but isn't
/// loaded, as leaving it out would give another page than Pico's.
fn find_template(state: &State, name: &str) -> Result<Option<String>, Error> {
    let found = normal_name(name).filter(|name| state.env().get_template(name).is_ok());
    if found.is_none()
        && let Some(reason) = FILES.with_borrow(|files| files.not_loaded(name, false))
    {
        return Err(fail(reason));
    }
    Ok(found)
}

/// The text of a file.
fn twig_source(state: &State, args: &Args) -> Result<Value, Error> {
    note(NAME_BYTES);
    charge(state, 0)?;
    let name = text(args.get(0))?;
    let found = FILES.with_borrow(|files| match files.text(&name) {
        Some(found) => Some(found.clone()),
        None => files.not_loaded(&name, true).map(Err),
    });
    match found {
        Some(Ok(text)) => {
            note(text.len());
            Ok(text.into())
        }
        Some(Err(reason)) => Err(fail(reason)),
        None if truth(args.get(1)) => Ok(().into()),
        None => {
            let reason = none_of(&[missing(&name)]);
            Err(Error::new(ErrorKind::TemplateNotFound, reason))
        }
    }
}

/// Renders a file, or the first there is of a list, with only `vars`.
fn twig_include(state: &State, args: &Args) -> Result<Value, Error> {
    let (names, vars) = (args.get(0), args.get(1));
    let names = if is_array(names) {
        values(names)
    } else {
        vec![names.clone()]
    };
    check_names(&names, args.get(2))?;
    let mut found = None;
    let mut wanted = Vec::new();
    for name in names {
        note(NAME_BYTES);
        charge(state, 0)?;
        let name = text(&name)?;
        found = find_template(state, &name)?;
        if found.is_some() {
            break;
        }
        wanted.push(missing(&name));
    }
    let Some(name) = found else {
        if truth(args.get(2)) {
            return Ok("".into());
        }
        return Err(Error::new(ErrorKind::TemplateNotFound, none_of(&wanted)));
    };
    let pages = item(vars, &"pages".into());
    if !pages.is_undefined() && !pico_api::is_pages(&pages) {
        return Err(fail(
            "`pages` can only be given to an include as Pico's own `pages`; use another name",
        ));
    }

    let depth = INCLUDES.get() + 1;
    if depth > INCLUDE_LIMIT {
        return Err(fail(format!(
            "`include … only` is nested more than {INCLUDE_LIMIT} deep"
        )));
    }
    // Copying the environment takes a while.
    charge(state, 100)?;
    let mut env = state.env().clone();
    env.set_recursion_limit(RECURSION_LIMIT >> depth);
    env.set_fuel(state.fuel_levels().map(|(_, remaining)| remaining));
    INCLUDES.set(depth);
    let result = env
        .get_template(&name)
        .and_then(|t| t.render_captured(vars.clone()));
    INCLUDES.set(depth - 1);
    let captured = result?;
    let used = captured.state().fuel_levels().map_or(0, |(used, _)| used);
    state.consume_fuel(used)?;
    Ok(Value::from_safe_string(captured.into_output()))
}

/// A file as errors name it, and what is in it.
type FoundFile = (String, Result<String, TranslateError>);

struct OtherFile {
    path: PathBuf,
    /// Why it can't be used, if it is such a link.
    problem: Option<&'static str>,
}

/// The files in a theme's folder which can be templates.
#[derive(Default)]
struct Files {
    /// By name, with the file and what is in it.
    found: BTreeMap<String, FoundFile>,
    /// The other files, which are only read if something names them.
    others: BTreeMap<String, OtherFile>,
    /// See `LoadedFiles`.
    unused: BTreeMap<String, &'static str>,
    refused: BTreeSet<String>,
    links: Vec<PathBuf>,
    warnings: Vec<String>,
    has_unread: bool,
    /// Why the theme can't be used at all.
    errors: Vec<TranslateError>,
}

fn unreadable(file: &Path, line: usize, msg: impl Into<String>) -> TranslateError {
    TranslateError {
        file: shown(file),
        line,
        col: 1,
        msg: msg.into(),
        hint: "check the file and who may read it".into(),
    }
}

impl Files {
    fn fail(&mut self, file: &Path, msg: impl Into<String>) {
        self.errors.push(unreadable(file, 1, msg));
    }

    /// Reads the file with this name, which has to be a normal one. `None` if
    /// there is none that can be used.
    fn find(&mut self, name: &str) -> Option<&FoundFile> {
        if let Some(OtherFile { path, problem }) = self.others.remove(name) {
            if let Some(problem) = problem {
                self.warn(&path, problem);
                self.refused.insert(name.to_owned());
            } else {
                let source = read_template(&path, &mut self.has_unread);
                let file = (shown(&path), source);
                self.found.insert(name.to_owned(), file);
            }
        }
        self.found.get(name)
    }

    /// `root` is the real path of the theme. `prefix` goes before the names.
    fn scan(&mut self, root: &Path, folder: &Path, prefix: &str, depth: usize) {
        if depth > FOLDER_LIMIT {
            return self.fail(folder, "the theme has too many folders inside each other");
        }
        let entries = fs::read_dir(folder).and_then(|all| all.collect::<Result<Vec<_>, _>>());
        let entries = match entries {
            Ok(entries) => entries,
            Err(e) => return self.fail(folder, format!("cannot read the folder: {e}")),
        };
        for entry in entries {
            let path = entry.path();
            let kind = match entry.file_type() {
                Ok(kind) => kind,
                Err(e) => {
                    self.fail(&path, format!("cannot read it: {e}"));
                    continue;
                }
            };
            let file_name = entry.file_name();
            // Changes to these go unnoticed, so they can't be used at all.
            if is_ignored(file_name.as_encoded_bytes()) {
                continue;
            }
            let is_template = file_name.as_encoded_bytes().ends_with(b".twig");
            if !is_template && kind.is_symlink() && path.is_dir() {
                self.warn(&path, LINKED_FOLDER);
                if let Some(name) = file_name.to_str() {
                    self.unused.insert(format!("{prefix}{name}"), LINKED_FOLDER);
                }
                continue;
            }
            let is_good = |name: &&str| !name.contains('\\') && !windows::is_odd_here(name);
            let Some(name) = file_name.to_str().filter(is_good) else {
                if is_template {
                    self.warn(&path, "left out, as its name can't be used in a template");
                }
                continue;
            };
            let name = format!("{prefix}{name}");
            if kind.is_dir() {
                self.scan(root, &path, &format!("{name}/"), depth + 1);
                continue;
            }
            let where_to = kind.is_symlink().then(|| leads_out(&path, root));
            let problem = match where_to {
                None => None,
                Some(Ok(true)) => Some(OUTSIDE),
                Some(Ok(false)) if path.is_file() => None,
                _ => Some(NO_FILE),
            };
            if let Some(problem) = problem {
                self.unused.insert(name.clone(), problem);
            }
            if !is_template {
                self.others.insert(name, OtherFile { path, problem });
                continue;
            }
            if kind.is_symlink() {
                self.links.push(path.clone());
            }
            if let Some(problem) = problem {
                self.warn(&path, problem);
                continue;
            }
            let source = read_template(&path, &mut self.has_unread);
            self.found.insert(name, (shown(&path), source));
        }
    }

    fn warn(&mut self, file: &Path, msg: &str) {
        self.warnings.push(format!("{}: {msg}", shown(file)));
    }
}

/// Sets `has_unread` if the system fails. All other errors are in the file.
fn read_template(path: &Path, has_unread: &mut bool) -> Result<String, TranslateError> {
    let fail = |msg: String| unreadable(path, 1, msg);
    let mut cannot_read = |e: std::io::Error| {
        *has_unread = true;
        fail(format!("cannot read the file: {e}"))
    };
    let meta = fs::metadata(path).map_err(&mut cannot_read)?;
    if !meta.is_file() {
        return Err(fail("it is not a file".into()));
    }
    if meta.len() > SIZE_LIMIT {
        let mib = SIZE_LIMIT / 1024 / 1024;
        return Err(fail(format!("larger than {mib} MiB")));
    }
    let bytes = fs::read(path).map_err(cannot_read)?;
    String::from_utf8(bytes).map_err(|e| {
        let good = &e.as_bytes()[..e.utf8_error().valid_up_to()];
        let line = good.iter().filter(|&&b| b == b'\n').count() + 1;
        unreadable(path, line, "the text is not valid UTF-8")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thread_which_cannot_start_is_not_the_fault_of_the_theme() {
        let mut theme = ThemeEnv::from_sources(&[("a", "x")], true).unwrap();
        theme.stack = 1 << 60;
        let error = theme.render("a", Value::from(())).unwrap_err();
        assert!(matches!(error.downcast_ref(), Some(RenderError::Busy(_))));
        assert!(!error.to_string().contains("theme"), "{error}");
    }
}
