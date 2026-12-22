//! Checks of names and arguments, and the hints for what is not supported.

use std::collections::BTreeSet;

use crate::theme::translate::expr::{Args, Expr, Kind};
use crate::theme::translate::{FILTERS, FUNCTIONS, Fail, Rule};

pub(super) fn two_macros(name: &str, at: usize) -> Fail {
    let hint = "each macro of a file needs its own name";
    Fail::new(at, format!("a second macro `{name}`"), hint)
}

pub(super) fn is_self(expr: &Expr) -> bool {
    matches!(&expr.kind, Kind::Name(name) if name == "_self")
}

pub(super) fn is_identifier(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Refuses names which can't be a macro. Those of minijinja's own words can,
/// as macros get another name in the output.
pub(super) fn check_macro(name: &str, at: usize) -> Result<(), Fail> {
    let msg = format!("`{name}` is Twig's own name for something else");
    match name.to_ascii_lowercase().as_str() {
        "attribute" | "blocknames" | "blocks" | "context" | "debuginfo" | "environment"
        | "parent" | "source" | "sourcecontext" | "templatename" => {
            return Err(Fail::new(at, msg, "give the macro another name"));
        }
        _ if is_identifier(name) => return Ok(()),
        _ => {}
    }
    let msg = format!("the macro name `{name}`");
    let hint = "use a name with only the letters a to z, numbers and `_`";
    Err(Fail::new(at, msg, hint))
}

/// Refuses what `_self` has besides macros: the methods of Twig's template.
/// `getName` would be another way to call the macro `name`.
pub(super) fn check_own(name: &str, at: usize) -> Result<(), Fail> {
    match name.to_ascii_lowercase().as_str() {
        "__construct" | "__tostring" | "display" | "displayblock" | "displayparentblock"
        | "hasblock" | "istraitable" | "render" | "renderblock" | "renderparentblock"
        | "traitable" | "unwrap" => {}
        lower if lower.starts_with("get") => {}
        _ => return Ok(()),
    }
    let msg = format!("`_self.{name}` has another meaning in Twig");
    let hint = "to call a macro of this name, use `{% import _self as … %}`";
    Err(Fail::new(at, msg, hint))
}

/// Refuses names which can't be a variable here.
pub(super) fn check_variable(name: &str, at: usize) -> Result<(), Fail> {
    let problem = match name {
        "_context" | "_self" | "_charset" | "_key" | "_parent" | "_seq" | "_iterated"
        | "varargs" => "Twig's own variable, which is not supported",
        // Words of minijinja's, or its own functions.
        "True" | "False" | "None" | "true" | "false" | "none" | "null" | "TRUE" | "FALSE"
        | "NONE" | "NULL" | "not" | "and" | "or" | "is" | "in" | "if" | "else" | "elif"
        | "recursive" | "self" | "super" | "caller" | "range" | "dict" | "debug" | "namespace"
        | "url_param" | "form_param" => "a name which is taken",
        _ if name.starts_with("twig_") => "a name which is taken",
        _ if !is_identifier(name) => "a name with letters other than a to z",
        _ => return Ok(()),
    };
    let hint = "use another variable, or rename this one";
    Err(Fail::new(at, format!("`{name}` is {problem}"), hint))
}

/// Refuses names which a template can't give a value to.
pub(super) fn check_target(name: &str, at: usize) -> Result<(), Fail> {
    let hint = "give it another name";
    match name {
        "loop" => Err(Fail::new(at, "`loop` belongs to the `for` tag", hint)),
        // A `for` treats these as pages, also in files which this one includes.
        "pages" => Err(Fail::new(at, "`pages` always holds Pico's pages", hint)),
        _ => check_variable(name, at),
    }
}

pub(super) fn filter_rule(name: &str, at: usize) -> Result<&'static Rule, Fail> {
    if let Some(rule) = FILTERS.iter().find(|f| f.name == name) {
        return Ok(rule);
    }
    let hint = match name {
        "format" => "join the parts with `~`".into(),
        "date_modify" => "sums with dates don't work; work it out in the page's header".into(),
        _ => {
            let mut names: Vec<_> = FILTERS.iter().map(|f| f.name).collect();
            names.dedup();
            format!("these work: {}", names.join(", "))
        }
    };
    let msg = format!("the filter `{name}` is not supported");
    Err(Fail::new(at, msg, hint))
}

pub(super) fn unknown_function(name: &str, at: usize) -> Fail {
    let hint = match name {
        "constant" | "template_from_string" => "there is nothing like it here".into(),
        "date" => "sums with dates don't work; use the `date` filter to print one".into(),
        _ => {
            let names: Vec<_> = FUNCTIONS.iter().map(|f| f.name).collect();
            let names = names.join(", ");
            format!(
                "these work: attribute, block, include, parent, {names}; a macro needs an import"
            )
        }
    };
    Fail::new(at, format!("the function `{name}` is not supported"), hint)
}

pub(super) fn unknown_tag(name: &str, at: usize) -> Fail {
    let hint = match name {
        "embed" => "use `include`, or `extends` with blocks",
        "use" => "copy the blocks into this file",
        "sandbox" => "take it out: templates can't run code here",
        "elif" => "Twig calls it `elseif`",
        _ => "Twig has no such tag, or a plugin added it",
    };
    Fail::new(at, format!("the tag `{name}` is not supported"), hint)
}

/// Checks the arguments as Twig does. Gives each its value, and for a named
/// one also which it is.
pub(super) fn match_arguments<'a>(
    rule: &Rule,
    args: &'a Args,
    at: usize,
) -> Result<Vec<(Option<usize>, &'a Expr)>, Fail> {
    let mut found: Vec<(Option<usize>, &Expr)> = Vec::new();
    let mut given = BTreeSet::new();
    for (i, (name, value)) in args.iter().enumerate() {
        let index = match name {
            Some(name) => {
                let wanted = snake_case(name);
                let index = rule.params.iter().position(|p| snake_case(p) == wanted);
                index.ok_or_else(|| {
                    let msg = format!("`{}` has no argument `{name}`", rule.name);
                    Fail::new(value.at, msg, arguments_hint(rule))
                })?
            }
            None if found.last().is_some_and(|f| f.0.is_some()) => {
                let hint = "put the arguments with a name last";
                return Err(Fail::new(value.at, "an argument without a name", hint));
            }
            None => i,
        };
        if index >= rule.params.len() || !given.insert(index) {
            let msg = format!("too many arguments for `{}`", rule.name);
            return Err(Fail::new(value.at, msg, arguments_hint(rule)));
        }
        found.push((name.as_ref().map(|_| index), value));
    }
    if (0..rule.needs).any(|i| !given.contains(&i)) {
        let msg = format!("`{}` needs more arguments", rule.name);
        return Err(Fail::new(at, msg, arguments_hint(rule)));
    }
    Ok(found)
}

fn arguments_hint(rule: &Rule) -> String {
    match rule.params {
        [] => "it takes none".into(),
        ["", ..] => "give it a few values, without names".into(),
        params => format!("it takes: {}", params.join(", ")),
    }
}

/// Twig takes `depthOffset` and `depth_offset` as the same name.
fn snake_case(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    let mut out = String::new();
    for (i, c) in chars.iter().enumerate() {
        if c.is_ascii_uppercase() && i > 0 {
            let before = chars[i - 1];
            let after = chars.get(i + 1).is_some_and(char::is_ascii_lowercase);
            let starts_word = before.is_ascii_lowercase()
                || before.is_ascii_digit()
                || (before.is_ascii_uppercase() && after);
            if starts_word {
                out.push('_');
            }
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}
