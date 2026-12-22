//! Compares Alola's templates with Twig's for random ones, made out of what is
//! hard to translate: macros and imports, loops with a condition, arrow
//! functions, blocks, HTML and `_context`, in files which extend and include
//! others.

use std::path::Path;

use alola::site::{PageRequest, Site};
use alola::theme::ThemeEnv;
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::markdown_fuzz::{Random, run_php};
use crate::twig_cases::{case, site};

const RUN: &str = include_str!("../../corpus/twig/run.php");

/// How many templates the container gets at once. It has little memory.
const BATCH: usize = 100;

/// Each macro only calls those after it, so that none calls itself.
const MACROS: [&str; 6] = ["m", "q", "n", "M", "q", "N"];

/// The most blocks that a call of `block` tries.
const BLOCKS: usize = 12;

type Files = Vec<(&'static str, String)>;

#[derive(Default)]
struct Maker {
    random: Random,
    /// The first of `MACROS` that can be called here.
    macros: usize,
    in_macro: bool,
    in_loop: bool,
    /// Whether `loop.last` is there as well, which a condition takes away.
    has_length: bool,
    /// Whether this is in the `else` of a loop. A block which is called there
    /// still sees `loop` in Twig, but not in Alola.
    in_else: bool,
    /// Names which the open arrow functions give.
    arrow: Vec<&'static str>,
    /// Whether an `import` gave a file the name `h`.
    has_import: bool,
    /// The variables of the open loops. An `import` can have the same name, but
    /// Alola then refuses a call.
    targets: Vec<&'static str>,
    /// How many blocks the file has, unless it can't have any.
    blocks: Option<usize>,
    /// The number of the innermost open block, or 0. A block only calls those
    /// with a higher one, so that none calls itself.
    block: usize,
    /// Whether this is in a block of a file which extends another.
    has_parent: bool,
}

impl Maker {
    fn one_in(&mut self, count: usize) -> bool {
        self.random.below(count) == 0
    }

    fn pick(&mut self, from: &[&'static str]) -> &'static str {
        from[self.random.below(from.len())]
    }

    fn name(&mut self) -> &'static str {
        let names = [&self.arrow[..], &["a", "b", "c", "m"]].concat();
        let seen = if self.arrow.is_empty() { 4 } else { 3 };
        self.pick(&names[..seen])
    }

    /// The name of a macro that can be called here, or of one that can't be.
    fn callee(&mut self) -> &'static str {
        let names = [&MACROS[self.macros..3], &MACROS[3 + self.macros..]].concat();
        match names.is_empty() || self.one_in(400) {
            true => "nope",
            false => self.pick(&names),
        }
    }

    /// An expression, mostly one whose value can be printed.
    fn text(&mut self, depth: usize) -> String {
        let name = self.name();
        if depth == 0 {
            let number = self.random.below(4);
            return match self.random.below(6) {
                0 | 1 => number.to_string(),
                2 => self.pick(&["'<i>'", "'a & b'", "('<' ~ 1)"]).into(),
                _ => format!("{number} ~ {name}|default('-')"),
            };
        }
        let depth = depth - 1;
        let (one, two) = (self.text(depth), self.text(depth));
        let (test, list) = (self.test(depth), self.list(depth));
        match self.random.below(13) {
            0 => format!("({test} ? {one} : {two})"),
            1 => format!("({list}|length)"),
            2 => format!("({list}|join('.'))"),
            3 | 4 if self.in_loop => {
                let names = ["index", "index0", "first", "last", "length", "revindex"];
                let known = if self.has_length { 6 } else { 3 };
                format!("loop.{}", self.pick(&names[..known]))
            }
            5 => {
                self.arrow.extend(["c", "v"]);
                let body = self.text(depth);
                self.arrow.truncate(self.arrow.len() - 2);
                format!("({list}|reduce((c, v) => {body}, {one}))")
            }
            6 if self.arrow.is_empty() && !self.in_macro => {
                format!("(_context['{name}' ~ '']|default(8))")
            }
            7 => format!("(_context['{name}'] ?? {one})"),
            8 | 9 if self.arrow.is_empty() => format!("_self.{}({one}, {two})", self.callee()),
            10 => format!("{name}|{}", self.pick(&["e", "raw", "upper", "striptags"])),
            _ => name.into(),
        }
    }

    fn test(&mut self, depth: usize) -> String {
        let name = self.name();
        match self.random.below(8) {
            0 if depth > 0 => format!("({} and {})", self.test(depth - 1), self.test(0)),
            1 if depth > 0 => format!("not {}", self.test(depth - 1)),
            2 => format!("{name} is defined"),
            3 | 4 => format!("({name}|default('') ~ '') != '{}'", self.random.below(4)),
            5 => "false".into(),
            6 => format!("_self.{} is defined", self.callee()),
            _ => format!("{name}|default(1)"),
        }
    }

    fn list(&mut self, depth: usize) -> String {
        if depth == 0 || self.one_in(2) {
            let lists = ["[1, 2, 3]", "[3, 1]", "[]", "{p: 1, q: 2}", "(1..3)"];
            return self.pick(&lists).into();
        }
        let list = self.list(depth - 1);
        let params = [&["v"][..], &["a"], &["v", "k"], &["b", "c"]][self.random.below(4)];
        self.arrow.extend(params);
        let body = self.test(depth);
        self.arrow.truncate(self.arrow.len() - params.len());
        format!("({list}|filter(({}) => {body}))", params.join(", "))
    }

    /// A few tags.
    fn body(&mut self, depth: usize) -> String {
        let mut out = String::new();
        for _ in 0..=self.random.below(3) {
            let (name, callee) = (self.name(), self.callee());
            let (value, test) = (self.text(1), self.test(1));
            let kind = self.random.below(if depth == 0 { 7 } else { 16 });
            let inner = |maker: &mut Maker, (in_loop, has_length): (bool, bool)| {
                let has_import = maker.has_import;
                let outside = (maker.in_loop, maker.has_length);
                (maker.in_loop, maker.has_length) = (in_loop, has_length);
                let body = maker.body(depth - 1);
                (maker.in_loop, maker.has_length) = outside;
                maker.has_import = has_import;
                body
            };
            let here = (self.in_loop, self.has_length);
            out += &match kind {
                0..=2 if self.blocks.is_some() && !self.in_else && self.one_in(3) => {
                    let block = self.block + 1 + self.random.below(3);
                    format!("{{{{ block('x{block}') }}}},")
                }
                // In a loop Twig hides `loop` from the parent's block, unless
                // the loop reads it as well. Alola doesn't.
                0..=2 if self.has_parent && !here.0 && !self.in_else && self.one_in(3) => {
                    "{{ parent() }},".into()
                }
                0..=2 => format!("{{{{ {} }}}},", self.text(2)),
                3 => format!("{{% set {name} = {value} %}}"),
                4 | 5 if self.macros == MACROS.len() / 2 => continue,
                4 => {
                    let alias = if self.one_in(15) { name } else { "h" };
                    let files = ["_self", "'f'"];
                    let from = self.pick(&files[..2 - usize::from(self.in_macro)]);
                    let import = format!("{{% import {from} as {alias} %}}");
                    if self.targets.contains(&alias) {
                        import
                    } else {
                        self.has_import |= alias == "h";
                        format!("{import}{{{{ {alias}.{callee}(1) }}}}")
                    }
                }
                5 => {
                    let files = ["_self", "'f'"];
                    let from = self.pick(&files[..2 - usize::from(self.in_macro)]);
                    format!("{{% from {from} import {callee} as z %}}{{{{ z({value}) }}}}")
                }
                6 if self.has_import => match self.one_in(8) {
                    true => format!("{{% set h = {value} %}}"),
                    false => format!("{{{{ h.{callee}({value}) }}}}"),
                },
                6 => format!("<b>{name}</b> & {{# <i> #}}&amp;"),
                7..=9 => {
                    let has_length = self.one_in(3);
                    let test = [format!(" if {test}"), String::new()];
                    let test = &test[usize::from(has_length)];
                    let list = self.list(1);
                    // The name that imports have.
                    let name = if self.one_in(5) { "h" } else { name };
                    let has_import = self.has_import;
                    self.has_import &= name != "h";
                    self.targets.push(name);
                    let mut body = inner(self, (true, has_length));
                    if self.targets.contains(&"h") && self.one_in(2) {
                        // It is gone once the loop with that name ends.
                        let change = ["{% import 'f' as h %}", "{% set h = 7 %}"];
                        body += self.pick(&change);
                    }
                    let in_else = std::mem::replace(&mut self.in_else, true);
                    let other = format!("{{% else %}}E{}", inner(self, (false, false)));
                    self.in_else = in_else;
                    self.targets.pop();
                    self.has_import = has_import;
                    let other = if self.one_in(2) { &other } else { "" };
                    let after = match name == "h" && has_import {
                        true => format!("{{{{ h.{callee}(1) }}}}"),
                        false => String::new(),
                    };
                    format!("{{% for {name} in {list}{test} %}}{body}{other}{{% endfor %}}{after}")
                }
                10 => {
                    let (yes, no) = (inner(self, here), inner(self, here));
                    format!("{{% if {test} %}}{yes}{{% else %}}{no}{{% endif %}}")
                }
                11 => format!("{{% set {name} %}}{}{{% endset %}}", inner(self, here)),
                12 => {
                    let body = inner(self, here);
                    format!("{{% with {{{name}: {value}}} %}}{body}{{% endwith %}}")
                }
                13 if self.blocks.is_some() => {
                    let block = self.blocks.map_or(0, |count| count + 1);
                    self.blocks = Some(block);
                    let around = std::mem::replace(&mut self.block, block);
                    let body = inner(self, (here.0, false));
                    self.block = around;
                    format!("{{% block x{block} %}}{body}{{% endblock %}}")
                }
                14 if !self.in_macro => {
                    let only = self.pick(&["", "only "]);
                    format!("{{% include 'i' {only}%}}")
                }
                15 => format!(
                    "{{% autoescape false %}}{}{{% endautoescape %}}",
                    inner(self, here)
                ),
                _ => continue,
            };
        }
        out
    }

    /// The macros of a file in any order, and its other parts among them.
    fn with_macros(&mut self, mut parts: Vec<String>) -> String {
        let blocks = self.blocks.take();
        self.in_macro = true;
        let has_import = self.has_import;
        for (at, name) in MACROS[..3].iter().enumerate() {
            self.macros = at + 1;
            let params = self.pick(&["a, b", "m, a = 2", "c = 1, h = 'd'"]);
            self.has_import = false;
            let body = self.body(1);
            let text = format!("{{% macro {name}({params}) %}}<{body}>{{% endmacro %}}");
            let place = self.random.below(parts.len() + 1);
            parts.insert(place, text);
        }
        (self.in_macro, self.macros, self.blocks) = (false, 0, blocks);
        self.has_import = has_import;
        parts.concat()
    }

    fn files(&mut self) -> Files {
        self.blocks = Some(0);
        let parts = vec![self.body(2), self.body(2)];
        let mut page = self.with_macros(parts);
        self.has_import = false;
        let blocks = self.blocks.take().unwrap_or(0);
        for block in blocks + 1..=BLOCKS {
            // It isn't there, and both would stop.
            page = page.replace(&format!("block('x{block}')"), "'-'");
        }
        let part = format!("({{{{ {} }}}}{{{{ a ?? '-' }}}})", self.text(2));
        let mut files = vec![
            ("a", page),
            ("i", self.with_macros(vec![part])),
            ("f", self.with_macros(Vec::new())),
        ];
        if self.one_in(2) {
            let import = ["", "{% import _self as h %}", "{% import 'f' as h %}"];
            let import = self.pick(&import);
            self.has_import = !import.is_empty();
            let mut parts = vec![import.into()];
            self.has_parent = true;
            for block in 1..=blocks {
                let body = self.body(1);
                parts.push(format!("{{% block x{block} %}}{body}{{% endblock %}}"));
            }
            self.has_parent = false;
            let child = format!("{{% extends 'a' %}}{}", self.with_macros(parts));
            files.insert(0, ("c", child));
            self.has_import = false;
        }
        files
    }
}

/// What Twig printed for each. `None` if it stopped.
fn ask_twig(root: &Path, container: Option<&str>, all: &[Files]) -> Result<Vec<Option<String>>> {
    let cases: Vec<Value> = all.iter().map(|files| case(files, "", true)).collect();
    let input = json!({ "site": site(), "variables": {}, "cases": cases });
    let output = run_php(root, container, RUN, &["--stdin"], &input)?;
    let output: Value = serde_json::from_slice(&output).context("Twig's answer is no JSON")?;
    let answers = output["answers"].as_array().context("no answers")?;
    let text = |answer: &Value| {
        let text = answer["twig"].as_str().filter(|_| answer["failed"] != true);
        text.map(str::to_owned)
    };
    let answers: Vec<_> = answers.iter().map(text).collect();
    if answers.len() != all.len() {
        bail!("{} answers for {} templates", answers.len(), all.len());
    }
    Ok(answers)
}

pub fn run(root: &Path, container: Option<&str>, seed: u64, count: usize) -> Result<()> {
    // The templates use nothing of the site.
    let site = Site::load(&root.join("tests/fixtures/site_basic"))?;
    let context = site.context(&PageRequest::default())?;
    let ask_alola = |files: &Files| {
        let sources = files.iter().map(|(name, text)| (*name, text.as_str()));
        let sources: Vec<_> = sources.collect();
        let theme = ThemeEnv::from_sources(&sources, true).ok()?;
        theme.render(files[0].0, context.clone()).ok()
    };
    let mut maker = Maker {
        random: Random(seed),
        ..Maker::default()
    };
    let all: Vec<Files> = (0..count).map(|_| maker.files()).collect();
    let (mut same, mut refused, mut both) = (0, 0, 0);
    let (mut different, mut laxer) = (Vec::new(), Vec::new());
    for batch in all.chunks(BATCH) {
        for (files, twig) in batch.iter().zip(ask_twig(root, container, batch)?) {
            match (twig, ask_alola(files)) {
                (Some(twig), Some(alola)) if twig == alola => same += 1,
                (Some(twig), Some(alola)) => different.push((files, twig, alola)),
                (Some(_), None) => refused += 1,
                (None, Some(alola)) => laxer.push((files, alola)),
                (None, None) => both += 1,
            }
        }
    }
    println!(
        "seed {seed}: {count} templates, {same} the same, {} different; only Alola stops at \
         {refused}, only Twig at {}, both at {both}",
        different.len(),
        laxer.len()
    );
    let length = |files: &Files| files.iter().map(|(_, text)| text.len()).sum::<usize>();
    if let Some(shortest) = different.iter().min_by_key(|(files, ..)| length(files)) {
        bail!("the shortest, with Twig's text and Alola's: {shortest:#?}");
    }
    match laxer.iter().min_by_key(|(files, _)| length(files)) {
        Some(shortest) => bail!("only Twig stops at this, the shortest: {shortest:#?}"),
        None => Ok(()),
    }
}
