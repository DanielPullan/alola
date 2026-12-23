//! Turns the source of a Twig 1.x template into minijinja source.
//!
//! A template either gives what Twig would give, or is refused with the place
//! and a hint. Where the two engines differ, the output calls a helper, which
//! the theme environment has to provide: see [`required_names`]. It also has
//! to use [`syntax`], and a formatter which prints as PHP does.
//!
//! Conditions go through `twig_true`, as minijinja takes the text `0` as true.
//! Pico's `content` is true even when it is empty, so the environment has to
//! pass it as an object which says so.
//!
//! Every tag stays on the line it had, so minijinja's own errors point at the
//! right one.

mod emit;
mod expr;
mod lexer;

use minijinja::syntax::SyntaxConfig;

/// Why a template can't be translated. The line and column count from 1, and
/// the column is in characters.
#[derive(thiserror::Error, Debug, Clone, PartialEq, Eq)]
#[error("{file}:{line}:{col}: {msg} (hint: {hint})")]
pub struct TranslateError {
    pub file: String,
    pub line: usize,
    pub col: usize,
    pub msg: String,
    pub hint: String,
}

/// An error at a byte of the source.
#[derive(Debug)]
struct Fail {
    at: usize,
    msg: String,
    hint: String,
}

impl Fail {
    fn new(at: usize, msg: impl Into<String>, hint: impl Into<String>) -> Self {
        let (msg, hint) = (msg.into(), hint.into());
        Fail { at, msg, hint }
    }
}

/// A translated template.
pub(crate) struct Translated {
    pub(crate) source: String,
    pub(crate) named: Vec<NamedFiles>,
    /// With their lines.
    pub(crate) loop_uses: Vec<(usize, LoopUse)>,
    pub(crate) odd_loops: Vec<(usize, OddLoop, Shown)>,
    /// The lines where `map` has a function.
    pub(crate) odd_maps: Vec<usize>,
}

/// How `loop` differs from Twig's in some place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum OddLoop {
    /// The parent's block sees that of this loop, which Twig hides.
    Parent,
    /// Twig still has that of the loop whose `else` this is.
    Else,
    /// Twig has none in the list of an inner loop.
    List,
}

/// What can read `loop` at some place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Shown {
    /// The place itself.
    Here,
    /// All blocks of this name.
    Block(String),
    /// One of these files.
    Files(Vec<String>),
    /// A file whose name isn't fixed.
    Any,
}

/// A place that sees `loop` without a loop of its own around it.
#[derive(Debug, Clone)]
pub(crate) struct LoopUse {
    /// The block which it is in, if any.
    pub(crate) block: Option<String>,
    pub(crate) shown: Shown,
}

/// The files which one tag or `source()` of a template names, not with a
/// variable.
#[derive(Debug, Clone)]
pub(crate) struct NamedFiles {
    pub(crate) line: usize,
    pub(crate) files: Vec<String>,
    /// Whether the page fails if none of them is there.
    pub(crate) is_needed: bool,
    /// Whether it wants their text, and not a template.
    pub(crate) is_text: bool,
}

/// Translates one template. `file` is only used in errors.
pub fn translate(src: &str, file: &str) -> Result<String, TranslateError> {
    translate_and_list(src, file).map(|translated| translated.source)
}

/// Also lists the files which the template names.
pub(crate) fn translate_and_list(src: &str, file: &str) -> Result<Translated, TranslateError> {
    // As Twig does. It changes no line or column.
    let code = src.replace("\r\n", "\n").replace('\r', "\n");
    let translated = lexer::lex(&code).and_then(|pieces| emit::emit(&code, &pieces));
    let line_at = |at: usize| code[..at.min(code.len())].matches('\n').count() + 1;
    let translated = translated.map(|emitted| Translated {
        source: emitted.source,
        loop_uses: emitted
            .loop_uses
            .into_iter()
            .map(|(at, seen)| (line_at(at), seen))
            .collect(),
        odd_loops: emitted
            .odd_loops
            .into_iter()
            .map(|(at, kind, shown)| (line_at(at), kind, shown))
            .collect(),
        odd_maps: emitted.odd_maps.into_iter().map(line_at).collect(),
        named: emitted
            .named
            .into_iter()
            .map(|tag| NamedFiles {
                line: line_at(tag.at),
                files: tag.files,
                is_needed: tag.is_needed,
                is_text: tag.is_text,
            })
            .collect(),
    });
    translated.map_err(|fail| {
        let before = &code[..fail.at.min(code.len())];
        let line = before.rfind('\n').map_or(0, |i| i + 1);
        TranslateError {
            file: file.into(),
            line: line_at(fail.at),
            col: before[line..]
                .trim_start_matches('\u{feff}')
                .chars()
                .count()
                + 1,
            msg: fail.msg,
            hint: fail.hint,
        }
    })
}

/// The syntax settings which translated templates are written for.
pub fn syntax() -> SyntaxConfig {
    let mut builder = SyntaxConfig::builder();
    builder.trim_blocks(true).keep_trailing_newline(true);
    // It can only fail for changed delimiters.
    builder.build().unwrap_or_default()
}

/// What kind of thing the environment has to register.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum NameKind {
    Filter,
    Test,
    Function,
    /// Answered by minijinja's unknown method callback, for any value.
    Method,
}

/// Everything which translated templates use and minijinja doesn't have, or
/// has with another meaning. The latter have to replace minijinja's own.
pub fn required_names() -> Vec<(NameKind, &'static str)> {
    let filters = FILTERS.iter().map(|rule| (NameKind::Filter, rule.output));
    let functions = FUNCTIONS.iter().map(|f| (NameKind::Function, f.output));
    let mut names: Vec<_> = filters.chain(functions).chain(HELPERS).collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// What the name of a macro starts with in the output.
pub(crate) const MACRO: &str = "twig_macro_";

const HELPERS: [(NameKind, &str); 30] = [
    (NameKind::Filter, "bitwise_and"),
    (NameKind::Filter, "bitwise_or"),
    (NameKind::Filter, "bitwise_xor"),
    (NameKind::Filter, "twig_escape"),
    (NameKind::Test, "divisible_by"),
    (NameKind::Test, "empty"),
    (NameKind::Test, "even"),
    (NameKind::Test, "iterable"),
    (NameKind::Test, "none"),
    (NameKind::Test, "odd"),
    (NameKind::Test, "same_as"),
    (NameKind::Function, "twig_arrow"),
    (NameKind::Function, "twig_compare"),
    (NameKind::Function, "twig_concat"),
    (NameKind::Function, "twig_get"),
    (NameKind::Function, "twig_import"),
    (NameKind::Function, "twig_imported"),
    (NameKind::Function, "twig_in"),
    (NameKind::Function, "twig_include"),
    (NameKind::Function, "twig_items"),
    (NameKind::Function, "twig_key"),
    (NameKind::Function, "twig_math"),
    (NameKind::Function, "twig_names"),
    (NameKind::Function, "twig_result"),
    (NameKind::Function, "twig_true"),
    (NameKind::Function, "twig_value"),
    (NameKind::Function, "twig_values"),
    (NameKind::Function, "twig_variable"),
    (NameKind::Method, "endswith"),
    (NameKind::Method, "startswith"),
];

/// A filter or function which a theme can use.
struct Rule {
    name: &'static str,
    /// Its name in the output.
    output: &'static str,
    /// The names of its arguments, as in Twig's and Pico's source.
    params: &'static [&'static str],
    /// How many of them it needs.
    needs: usize,
    /// Twig doesn't escape the result.
    safe: bool,
    /// It only reads text, and gives new text.
    text: bool,
}

const fn rule(name: &'static str, params: &'static [&'static str], needs: usize) -> Rule {
    Rule {
        name,
        output: name,
        params,
        needs,
        safe: false,
        text: false,
    }
}

const fn text(name: &'static str, params: &'static [&'static str], needs: usize) -> Rule {
    let mut rule = rule(name, params, needs);
    rule.text = true;
    rule
}

const fn safe(name: &'static str, params: &'static [&'static str], needs: usize) -> Rule {
    let mut rule = text(name, params, needs);
    rule.safe = true;
    rule
}

const fn renamed(mut rule: Rule, output: &'static str) -> Rule {
    rule.output = output;
    rule
}

const FILTERS: [Rule; 43] = [
    rule("abs", &[], 0),
    rule("apply_search", &[], 0),
    rule("apply_tag_filter", &[], 0),
    rule("batch", &["size", "fill", "preserveKeys"], 1),
    text("capitalize", &[], 0),
    safe("content", &[], 0),
    rule("date", &["format", "timezone"], 0),
    rule("default", &["default"], 0),
    renamed(safe("e", &["strategy"], 0), "escape"),
    safe("escape", &["strategy"], 0),
    rule("exclude", MANY, 0),
    rule("filter", &["arrow"], 1),
    rule("first", &[], 0),
    rule("join", &["glue", "and"], 0),
    rule("json_encode", &[], 0),
    rule("keys", &[], 0),
    rule("last", &[], 0),
    rule("length", &[], 0),
    rule("link", &["queryData", "dropIndex"], 0),
    text("lower", &[], 0),
    rule("map", &["mapKeyPath"], 1),
    safe("markdown", &["meta", "singleLine"], 0),
    rule("merge", &["arr2"], 1),
    safe("navigation", &[], 0),
    safe("nl2br", &[], 0),
    rule(
        "number_format",
        &["decimal", "decimalPoint", "thousandSep"],
        0,
    ),
    rule("only", MANY, 0),
    renamed(safe("raw", &[], 0), "safe"),
    rule("reduce", &["arrow", "initial"], 1),
    text("replace", &["from"], 1),
    rule("reverse", &["preserveKeys"], 0),
    rule("round", &["precision", "method"], 0),
    rule("slice", &["start", "length", "preserveKeys"], 1),
    rule("sort", &[], 0),
    rule("sort_by", &["sortKeyPath", "fallback"], 1),
    safe("spaceless", &[], 0),
    text("split", &["delimiter", "limit"], 1),
    text("striptags", &[], 0),
    text("title", &[], 0),
    text("trim", &["characterMask", "side"], 0),
    text("upper", &[], 0),
    text("url", &[], 0),
    text("url_encode", &[], 0),
];

/// The kinds of escaping that `escape` knows.
pub(crate) const ESCAPES: [&str; 5] = ["html", "html_attr", "js", "css", "url"];

/// `include`, `block`, `parent` and `attribute` are not here: they become
/// something else.
const FUNCTIONS: [Rule; 11] = [
    renamed(rule("cycle", &["values", "position"], 2), "twig_cycle"),
    renamed(rule("date", &["date", "timezone"], 0), "twig_date"),
    rule("form_param", &["name", "filter", "options", "flags"], 1),
    renamed(rule("get_all_tags", &[], 0), "twig_all_tags"),
    renamed(rule("max", MANY, 1), "twig_max"),
    renamed(rule("min", MANY, 1), "twig_min"),
    rule("pages", &["start", "depth", "depthOffset", "offset"], 0),
    renamed(rule("random", &["values", "max"], 0), "twig_random"),
    renamed(rule("range", &["low", "high", "step"], 2), "twig_range"),
    renamed(safe("source", &["name", "ignoreMissing"], 1), "twig_source"),
    rule("url_param", &["name", "filter", "options", "flags"], 1),
];

/// Any number of arguments, with no names.
const MANY: &[&str] = &[""; 64];
