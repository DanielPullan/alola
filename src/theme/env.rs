//! A theme's templates, translated and ready to render.

use std::borrow::Cow;
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use minijinja::value::Value;
use minijinja::{AutoEscape, Environment, Error, ErrorKind, Output, State, UndefinedBehavior};

use super::pico_api;
use super::translate::{
    NameKind, NamedFiles, TranslateError, required_names, syntax, translate_and_list,
};
use super::twig_api::value::{
    Php, charge, escape, fail, is_array, item, list, note, php, start_clock, text, truth, values,
};
use super::twig_api::{self, Args, Helper, function};
use crate::config::leads_out;
use crate::content::is_ignored;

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

/// What looking for one template counts for, in bytes.
const NAME_BYTES: usize = 20 * 64;

const INCLUDE: Helper = function("twig_include", &["", "", ""], twig_include);
const NAMES: Helper = function("twig_names", &["", ""], twig_names);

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
    /// How long one page may take.
    pub time_limit: Duration,
    pub(crate) stack: usize,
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
    /// Loads every `.twig` file under `theme_dir` which isn't hidden, with
    /// escaping on. It is strict: one bad template is an error, and all of them
    /// are given.
    pub fn load(theme_dir: &Path) -> Result<ThemeEnv, Vec<TranslateError>> {
        ThemeEnv::load_lenient(theme_dir)
            .map_err(|unusable| unusable.errors)?
            .strict()
    }

    /// Loads a theme which may have bad templates. They are in `errors`. It
    /// only fails if the folder can't be read or has no templates.
    pub(crate) fn load_lenient(theme_dir: &Path) -> Result<ThemeEnv, Unusable> {
        let mut files = Files::default();
        match fs::canonicalize(theme_dir) {
            Ok(root) if root.is_dir() => files.scan(&root, theme_dir, "", 0),
            Ok(_) => files.fail(theme_dir, "the theme is not a folder"),
            Err(e) => files.cannot_read(theme_dir, "the theme folder", &e),
        }
        if files.errors.is_empty() && files.found.is_empty() {
            files.fail(theme_dir, "the theme has no templates");
        }
        if !files.errors.is_empty() {
            return Err(Unusable {
                errors: files.errors,
                has_unread: files.has_unread,
            });
        }
        let sources = files.found.iter().map(|(name, (path, source))| {
            let source = source.as_deref().map_err(Clone::clone);
            (name.as_str(), path.clone(), source)
        });
        let mut theme = ThemeEnv::build(sources, true);
        theme.warnings = files.warnings;
        theme.has_unread = files.has_unread;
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
        let sources = sources
            .iter()
            .map(|(name, source)| (*name, (*name).to_owned(), Ok(*source)));
        ThemeEnv::build(sources, escapes).strict()
    }

    fn build<'a>(sources: impl Iterator<Item = Source<'a>>, escapes: bool) -> ThemeEnv {
        let mut env = environment(escapes);
        let mut errors = Vec::new();
        let mut reasons = HashMap::new();
        let mut broken = Vec::new();
        let mut uses = Vec::new();
        for (name, file, source) in sources {
            let translated = source.and_then(|source| translate_and_list(source, &file));
            let added = translated.and_then(|translated| {
                let added = env.add_template_owned(name.to_owned(), translated.source);
                let place = file.clone();
                added
                    .map(|()| {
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
                reasons.insert(
                    name.to_owned(),
                    format!("{} (hint: {})", error.msg, error.hint),
                );
                // A template which fails on the same line, however it is used.
                let lines = "\n".repeat(error.line.saturating_sub(1));
                let stand_in = format!("{lines}{{{{ {BROKEN}() }}}}");
                let added = env.add_template_owned(name.to_owned(), stand_in);
                debug_assert!(added.is_ok());
                errors.push(error);
            }
        }
        env.add_function(BROKEN, move |state: &State| -> Result<Value, Error> {
            let reason = reasons.get(state.name()).cloned();
            Err(fail(reason.unwrap_or_default()))
        });
        ThemeEnv {
            env,
            warnings: Vec::new(),
            errors,
            broken,
            uses,
            has_unread: false,
            time_limit: TIME_LIMIT,
            stack: STACK,
        }
    }

    /// Whether templates escape what they print. It is off for a site with
    /// `autoescape: false`.
    pub(crate) fn set_escapes(&mut self, escapes: bool) {
        self.env
            .set_formatter(move |out, _, value| print(out, value, escapes));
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
        // On its own stack, so that a deep template can't use up the caller's.
        std::thread::scope(|scope| {
            let thread = std::thread::Builder::new()
                .stack_size(self.stack)
                .spawn_scoped(scope, move || {
                    pico_api::enter(&ctx);
                    start_clock(self.time_limit);
                    let template = self
                        .env
                        .get_template(&name)
                        .map_err(|_| RenderError::Other(no_template(&[template])))?;
                    template.render(ctx).map_err(|e| self.describe(&e))
                })
                .map_err(RenderError::Busy)?;
            let failed =
                |_| RenderError::Other(format!("the template engine failed on \"{template}\""));
            Ok(thread.join().map_err(failed)??)
        })
    }

    /// The tags for which no file is there.
    pub(crate) fn lost(&self) -> impl Iterator<Item = &Use> {
        self.uses
            .iter()
            .filter(|tag| tag.named.is_needed && !tag.named.files.iter().any(|name| self.has(name)))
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
            (ErrorKind::TemplateNotFound, Some(detail)) => self
                .lost_at(place, detail)
                .map_or_else(|| detail.to_owned(), |tag| no_template(&tag.named.files)),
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
        .chain([&INCLUDE, &NAMES])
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

/// Why a theme never has a template with this name, whatever its files are.
pub(crate) fn never_loaded(name: &str) -> Option<&'static str> {
    if !name.ends_with(".twig") {
        return Some("only `.twig` files can be templates");
    }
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
fn twig_names(_: &State, args: &Args) -> Result<Value, Error> {
    let names = args.get(0);
    if !is_array(names) {
        return Ok(names.clone());
    }
    let names = values(names);
    check_names(&names, args.get(1))?;
    note(names.len() * NAME_BYTES);
    Ok(list(names))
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
        found = normal_name(&name).filter(|name| state.env().get_template(name).is_ok());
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

/// Why a theme can't be used at all.
#[derive(Debug)]
pub(crate) struct Unusable {
    pub(crate) errors: Vec<TranslateError>,
    /// Whether something could not be read. That may be over soon.
    pub(crate) has_unread: bool,
}

/// The templates in a theme's folder.
#[derive(Default)]
struct Files {
    /// By name, with the file and what is in it.
    found: BTreeMap<String, (String, Result<String, TranslateError>)>,
    warnings: Vec<String>,
    has_unread: bool,
    /// Why the theme can't be used at all.
    errors: Vec<TranslateError>,
}

fn unreadable(file: &Path, line: usize, msg: impl Into<String>) -> TranslateError {
    TranslateError {
        file: file.display().to_string(),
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

    fn cannot_read(&mut self, file: &Path, what: &str, error: &std::io::Error) {
        self.has_unread = true;
        self.fail(file, format!("cannot read {what}: {error}"));
    }

    /// `root` is the real path of the theme. `prefix` goes before the names.
    fn scan(&mut self, root: &Path, folder: &Path, prefix: &str, depth: usize) {
        if depth > FOLDER_LIMIT {
            return self.fail(folder, "the theme has too many folders inside each other");
        }
        let entries = fs::read_dir(folder).and_then(|all| all.collect::<Result<Vec<_>, _>>());
        let entries = match entries {
            Ok(entries) => entries,
            Err(e) => return self.cannot_read(folder, "the folder", &e),
        };
        for entry in entries {
            let path = entry.path();
            let kind = match entry.file_type() {
                Ok(kind) => kind,
                Err(e) => {
                    self.cannot_read(&path, "it", &e);
                    continue;
                }
            };
            let file_name = entry.file_name();
            // Changes to these go unnoticed, so they can't be used at all.
            if is_ignored(file_name.as_encoded_bytes()) {
                continue;
            }
            let is_template = file_name.as_encoded_bytes().ends_with(b".twig");
            if !kind.is_dir() && !is_template {
                if kind.is_symlink() && path.is_dir() {
                    self.warn(&path, "left out, as links to folders are not followed");
                }
                continue;
            }
            let Some(name) = file_name.to_str().filter(|name| !name.contains('\\')) else {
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
            if kind.is_symlink() {
                match leads_out(&path, root) {
                    Ok(false) if path.is_file() => {}
                    _ => {
                        self.warn(&path, "left out, as it is a link to outside the theme");
                        continue;
                    }
                }
            }
            let source = read_template(&path, &mut self.has_unread);
            self.found
                .insert(name, (path.display().to_string(), source));
        }
    }

    fn warn(&mut self, file: &Path, msg: &str) {
        self.warnings.push(format!("{}: {msg}", file.display()));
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
