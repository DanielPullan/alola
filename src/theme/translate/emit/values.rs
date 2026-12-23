//! Expressions: what is escaped, conditions, operators and calls.

use std::collections::BTreeSet;

use super::names::{
    check_target, check_variable, filter_rule, is_identifier, is_self, match_arguments,
    unknown_function,
};
use super::{Arrow, Block, Emitter, Escape, Level, LoopPart, Open, Out, UNDEFINED, atom};
use crate::theme::translate::expr::{Args, Expr, Kind};
use crate::theme::translate::{ESCAPES, FILTERS, FUNCTIONS, Fail, Rule, Shown};
use crate::theme::twig_api::is_date_member;

/// `a ?: b` writes `a` twice, so nested ones could grow without end.
const MAX_EXPRESSION: usize = 64 * 1024;

const OR: Level = 1;
const AND: Level = 2;
const NOT: Level = 3;
const SIGN: Level = 4;
const TEST: Level = 5;
/// Filters, and numbers.
const FILTER: Level = 6;
/// Can be followed by `.name`.
pub(super) const ATOM: Level = 7;

impl Emitter {
    pub(super) fn escape(&self) -> Escape {
        let found = self.open.iter().rev().find_map(|open| match open.block {
            Block::Autoescape(escape) => Some(escape),
            _ => None,
        });
        found.unwrap_or(Escape::Default)
    }

    /// An expression in `{{ }}`. Twig decides from the source what it escapes:
    /// not constants, nor what a filter such as `raw` gives.
    pub(super) fn print(&mut self, expr: &Expr) -> Result<Out, Fail> {
        let escape = self.escape();
        if let Kind::Filter { node, name, .. } = &expr.kind
            && name == "raw"
        {
            if self.is_ready(node) {
                return self.print(node);
            }
            let out = self.expr(node)?;
            return filtered(out, "safe");
        }
        if self.is_ready(expr) {
            return match &expr.kind {
                Kind::Call { name, args } if self.imported(name).is_none() => {
                    self.block_call(name, args, expr.at)
                }
                _ => self.expr(expr),
            };
        }
        let safe = self.is_safe(expr);
        if let Some((test, yes, no)) = branches(expr) {
            let mixed = self.is_safe(yes) != self.is_safe(no);
            if mixed || safe || escape == Escape::Off {
                let (yes, no) = (self.print(yes)?, self.print(no)?);
                let test = self.branch_test(test, expr)?;
                return choose(yes, &test, no);
            }
        }
        let out = self.expr(expr)?;
        match escape {
            _ if safe => filtered(out, "safe"),
            Escape::Off => filtered(out, "safe"),
            Escape::Html => filtered(out, "twig_escape"),
            Escape::Default => Ok(out),
        }
    }

    /// Whether it prints the right way as it is, escaped or not.
    fn is_ready(&self, expr: &Expr) -> bool {
        match &expr.kind {
            Kind::Null | Kind::Bool(_) | Kind::Int(_) | Kind::Float(_) => true,
            Kind::Str(text) => !text.contains(['<', '>', '&', '"', '\'']),
            Kind::Call { name, .. } => {
                matches!(name.as_str(), "block" | "parent") || self.imported(name).is_some()
            }
            Kind::Attr { node, .. } => self.is_import(node),
            _ => false,
        }
    }

    /// Whether Twig prints it without escaping.
    fn is_safe(&self, expr: &Expr) -> bool {
        if let Some((_, yes, no)) = branches(expr) {
            return self.is_safe(yes) && self.is_safe(no);
        }
        match &expr.kind {
            Kind::Str(_) => true,
            Kind::Filter { name, args, .. } => {
                let mut rules = FILTERS.iter();
                rules.any(|f| f.name == *name && f.safe && is_safe_for_html(f, args))
            }
            Kind::Call { name, .. } if name == "include" => true,
            Kind::Call { name, .. } if FUNCTIONS.iter().any(|f| f.name == *name && f.safe) => true,
            _ => self.is_ready(expr),
        }
    }

    /// An expression for its value.
    pub(super) fn expr(&mut self, expr: &Expr) -> Result<Out, Fail> {
        let out = match &expr.kind {
            Kind::Null => atom("none"),
            Kind::Bool(value) => atom(value.to_string()),
            Kind::Int(number) => number_out(number.to_string()),
            Kind::Float(number) => number_out(format!("{number:?}")),
            Kind::Str(text) => atom(quote(text)),
            Kind::Name(name) => atom(self.name(name, expr.at)?),
            Kind::Attr {
                node,
                key,
                args,
                in_brackets,
            } => {
                self.check_brackets(expr)?;
                self.attribute(node, key, args.as_ref(), *in_brackets)?
            }
            Kind::Filter { node, name, args } => self.filter(node, name, args, expr.at)?,
            Kind::Call { name, args } => self.call(name, args, expr.at)?,
            Kind::Not(_) => self.truth(expr)?,
            Kind::Sign(minus, inner) => self.sign(*minus, inner)?,
            Kind::Test { node, name, args } => self.test(node, name, args, "is")?,
            Kind::If { test, yes, no } => {
                let yes = self.expr(yes.as_ref().unwrap_or(test))?;
                let no = self.expr(no)?;
                let test = self.branch_test(test, expr)?;
                choose(yes, &test, no)?
            }
            Kind::Binary { op, left, right } => self.binary(expr, op, left, right)?,
            Kind::List(items) => {
                let items = items.iter().map(|i| Ok(self.known(i)?.text));
                let items: Result<Vec<_>, Fail> = items.collect();
                atom(format!("[{}]", items?.join(", ")))
            }
            Kind::Map(items) => {
                let mut parts = Vec::new();
                for (key, value) in items {
                    let key = self.key(key)?;
                    parts.push(format!("{key}: {}", self.known(value)?.text));
                }
                atom(format!("{{{}}}", parts.join(", ")))
            }
            Kind::Arrow { .. } => {
                let hint = "only `filter`, `map` and `reduce` take one, as their first argument";
                return Err(Fail::new(expr.at, "an arrow function", hint));
            }
        };
        if out.text.len() > MAX_EXPRESSION {
            let hint = "split it up with `{% set %}`";
            return Err(Fail::new(expr.at, "this expression is too large", hint));
        }
        Ok(out)
    }

    /// An expression as a condition. minijinja takes the text `0` as true, so
    /// `twig_true` decides, unless the value is a boolean for sure.
    pub(super) fn truth(&mut self, expr: &Expr) -> Result<Out, Fail> {
        match &expr.kind {
            Kind::Not(inner) => {
                if let Kind::Test { node, name, args } = &inner.kind {
                    return self.test(node, name, args, "is not");
                }
                let text = format!("not {}", self.truth(inner)?.at_least(NOT));
                Ok(Out { text, level: NOT })
            }
            Kind::Binary { op, left, right } if matches!(*op, "and" | "or") => {
                let level = if *op == "and" { AND } else { OR };
                let left = self.truth(left)?.at_least(level);
                let right = self.truth(right)?.at_least(level + 1);
                let text = format!("{left} {op} {right}");
                Ok(Out { text, level })
            }
            // To PHP this is text, not an object as captured text is.
            Kind::Call { name, args } if name == "block" || name == "parent" => {
                let text = self.block_call(name, args, expr.at)?.text;
                Ok(atom(format!("twig_true(twig_concat({text}))")))
            }
            _ if gives_boolean(expr) || self.is_loop_flag(expr) => self.expr(expr),
            _ => Ok(atom(format!("twig_true({})", self.expr(expr)?.text))),
        }
    }

    /// `loop.first` or `loop.last`, where a loop is open for sure.
    fn is_loop_flag(&self, expr: &Expr) -> bool {
        let Kind::Attr { node, key, .. } = &expr.kind else {
            return false;
        };
        let blocks = self.open.iter().rev().map(|open| &open.block);
        let mut around = blocks.take_while(|b| !matches!(b, Block::Named(_)));
        matches!(&node.kind, Kind::Name(name) if name == "loop")
            && matches!(&key.kind, Kind::Str(key) if key == "first" || key == "last")
            && around.any(|block| matches!(block, Block::For(_)))
    }

    /// The condition of `? :`, or that of `??`.
    fn branch_test(&mut self, test: &Expr, expr: &Expr) -> Result<String, Fail> {
        if !matches!(expr.kind, Kind::Binary { .. }) {
            return Ok(self.truth(test)?.at_least(OR));
        }
        if matches!(test.kind, Kind::Str(_) | Kind::List(_) | Kind::Map(_)) {
            return Ok("true".into());
        }
        if !can_be_undefined_test(test) {
            let hint = "Twig allows only a variable or an attribute before `??`";
            return Err(Fail::new(expr.at, "`??` after this", hint));
        }
        self.check_defined(test)?;
        let value = self.expr(test)?.at_least(FILTER);
        Ok(format!("{value} is defined and {value} is not none"))
    }

    /// A value which is null if there is none. In Twig a variable set to
    /// something missing is still defined.
    pub(super) fn known(&mut self, expr: &Expr) -> Result<Out, Fail> {
        let out = self.expr(expr)?;
        if self.may_be_undefined(expr) {
            return Ok(atom(format!("twig_value({})", out.text)));
        }
        Ok(out)
    }

    fn may_be_undefined(&self, expr: &Expr) -> bool {
        if let Some((_, yes, no)) = branches(expr) {
            return self.may_be_undefined(yes) || self.may_be_undefined(no);
        }
        match &expr.kind {
            Kind::Name(_) => true,
            Kind::Attr { node, .. } => !self.is_import(node),
            Kind::Filter { node, name, .. } => name == "raw" && self.may_be_undefined(node),
            Kind::Call { name, .. } => name == "attribute",
            _ => false,
        }
    }

    fn name(&mut self, name: &str, at: usize) -> Result<String, Fail> {
        if name == "_context" {
            let hint = "name the variable, as in `_context.title` or `_context[name]`";
            return Err(Fail::new(at, "all of `_context` as a value", hint));
        }
        if name == "loop" {
            let hint = "use one of its values, such as `loop.index`";
            return Err(Fail::new(at, "`loop` on its own is not supported", hint));
        }
        check_variable(name, at)?;
        if self.capture(name) {
            return Ok(name.into());
        }
        let bound = self.is_bound(name);
        let mut checked = Vec::new();
        for open in self.open.iter_mut().rev() {
            let Block::For(this) = &mut open.block else {
                if matches!(&open.block, Block::With(names) if names.iter().any(|n| n == name)) {
                    break;
                }
                continue;
            };
            let is_target = this.targets.iter().any(|t| t == name);
            match (&this.part, &mut this.condition) {
                (LoopPart::Condition, Some(read)) => {
                    read.insert(name.into());
                }
                // Twig still has the last item there, if there was one and the
                // condition was false for all. If there was none, it has what
                // the loops around this one gave.
                (LoopPart::Else, Some(_)) if is_target => checked.push(this.id),
                _ => {}
            }
            if is_target && this.part != LoopPart::Else {
                break;
            }
        }
        let may_be_item = !checked.is_empty();
        self.checked_loops.extend(checked);
        if !bound {
            if !may_be_item && self.is_only_file(name) {
                let hint = "only its macros can be used, such as `name.macro()`";
                return Err(Fail::new(at, format!("`{name}` is an import"), hint));
            }
            self.reads_outside(name);
        }
        Ok(name.into())
    }

    /// Notes that the open arrow functions need this variable. Gives whether
    /// it is an argument of one of them.
    pub(super) fn capture(&mut self, name: &str) -> bool {
        for arrow in self.arrows.iter_mut().rev() {
            if arrow.params.iter().any(|param| param == name) {
                return true;
            }
            arrow.captured.insert(name.into());
        }
        false
    }

    /// An arrow function as a value: its body as text, which the environment
    /// works out for each item, and the variables which that needs.
    fn arrow(&mut self, params: &[(String, usize)], body: &Expr) -> Result<String, Fail> {
        let mut names: Vec<String> = Vec::new();
        for (name, at) in params {
            check_target(name, *at)?;
            if names.contains(name) {
                let hint = "give it another name";
                return Err(Fail::new(*at, format!("a second argument `{name}`"), hint));
            }
            names.push(name.clone());
        }
        let quoted: Vec<_> = names.iter().map(|name| quote(name)).collect();
        self.arrows.push(Arrow {
            params: names,
            captured: BTreeSet::new(),
        });
        let out = self.expr(body);
        let arrow = self.arrows.pop();
        let out = out?;
        self.check_depth(&out, body.at)?;
        let captured = arrow.map(|arrow| arrow.captured).unwrap_or_default();
        let captured: Vec<_> = captured
            .iter()
            .map(|name| format!("{}: {name}", quote(name)))
            .collect();
        Ok(format!(
            "twig_arrow({}, [{}], {{{}}})",
            quote(&format!("twig_result({})", out.text)),
            quoted.join(", "),
            captured.join(", ")
        ))
    }

    fn attribute(
        &mut self,
        node: &Expr,
        key: &Expr,
        args: Option<&Args>,
        in_brackets: bool,
    ) -> Result<Out, Fail> {
        if self.is_import(node) {
            let Kind::Str(name) = &key.kind else {
                let hint = "write its name after a dot";
                return Err(Fail::new(key.at, "this can't name a macro", hint));
            };
            return self.macro_call(node, name, args, key.at);
        }
        if args.is_some() {
            let hint = "only macros can be called like this, and they need an `import` in the same \
                        block or macro";
            return Err(Fail::new(key.at, "a call of a method", hint));
        }
        if matches!(&node.kind, Kind::Name(name) if name == "loop") {
            return self.loop_value(key);
        }
        self.may_read_outer_loop(key);
        if matches!(&node.kind, Kind::Name(name) if name == "_context") {
            return match &key.kind {
                Kind::Str(name) if is_identifier(name) => Ok(atom(self.name(name, key.at)?)),
                // No variable has such a name.
                Kind::Str(_) | Kind::Int(_) => Ok(atom(UNDEFINED)),
                _ => self.context_value(key),
            };
        }
        // A number is no method.
        let looks = match in_brackets || array_key(key).is_some() {
            true => "",
            false => ", true",
        };
        let key = match (&key.kind, array_key(key)) {
            (_, Some(whole)) => whole.to_string(),
            // Twig doesn't look for these here, and the node may be a date.
            (Kind::Str(name), None) if in_brackets && is_date_member(name) => quote(name),
            (Kind::Str(name), None) => {
                let out = self.expr(node)?.at_least(ATOM);
                return Ok(atom(if is_identifier(name) {
                    format!("{out}.{name}")
                } else {
                    format!("{out}[{}]", quote(name))
                }));
            }
            _ => self.expr(key)?.text,
        };
        let node = self.expr(node)?.text;
        Ok(atom(format!("twig_get({node}, {key}{looks})")))
    }

    /// `_context[key]`, where the name is only known later.
    fn context_value(&mut self, key: &Expr) -> Result<Out, Fail> {
        let hint = "`_context.name` with a fixed name works here";
        if !self.arrows.is_empty() {
            return Err(Fail::new(key.at, "`_context` in an arrow function", hint));
        }
        if self.macro_mut().is_some() {
            return Err(Fail::new(key.at, "`_context` in a macro", hint));
        }
        self.reads_all();
        let key = self.expr(key)?.text;
        Ok(atom(format!("twig_variable({key})")))
    }

    fn filter(&mut self, node: &Expr, name: &str, args: &Args, at: usize) -> Result<Out, Fail> {
        let rule = filter_rule(name, at)?;
        let call = self.filter_call(rule, args, at)?;
        let mut out = match &node.kind {
            // These give text which is marked as safe. That mustn't get out,
            // but does no harm where only the text is read.
            Kind::Call { name, args }
                if rule.text && matches!(name.as_str(), "block" | "parent") =>
            {
                let out = self.block_call(name, args, node.at)?;
                if rule.name == "raw" {
                    return Ok(atom(format!("twig_concat({})", out.text)));
                }
                out
            }
            _ => self.expr(node)?,
        };
        if rule.name == "raw" {
            // It only matters in `{{ }}`. Elsewhere it gives back what it got,
            // and captured text and what a macro gives stay safe.
            return Ok(out);
        }
        if rule.name == "nl2br" && !self.is_safe(node) {
            out = filtered(out, "twig_escape")?;
        }
        filtered(out, &call)
    }

    /// A filter's name and arguments.
    pub(super) fn filter_call(
        &mut self,
        rule: &Rule,
        args: &Args,
        at: usize,
    ) -> Result<String, Fail> {
        let args = match_arguments(rule, args, at)?;
        if rule.output == "escape"
            && let Some((_, how)) = args.first()
            && let Kind::Str(name) = &how.kind
            && !ESCAPES.contains(&name.as_str())
        {
            let hint = format!("these work: {}", ESCAPES.join(", "));
            let msg = "this kind of escaping is not supported";
            return Err(Fail::new(how.at, msg, hint));
        }
        if args.is_empty() {
            return Ok(rule.output.into());
        }
        Ok(format!("{}({})", rule.output, self.arguments(rule, &args)?))
    }

    fn arguments(&mut self, rule: &Rule, args: &[(Option<usize>, &Expr)]) -> Result<String, Fail> {
        let mut parts = Vec::new();
        for (at, (index, value)) in args.iter().enumerate() {
            let is_first = index.unwrap_or(at) == 0;
            let value = match (rule.name, &value.kind) {
                ("filter" | "reduce", Kind::Arrow { params, body }) if is_first => {
                    self.arrow(params, body)?
                }
                // Pico has its own `map` in the place of Twig's. It takes the
                // name of a key, and gives back the items as they are for a
                // function.
                ("map", Kind::Arrow { params, body }) if is_first => {
                    self.arrow(params, body)?;
                    self.odd_maps.push(value.at);
                    "none".into()
                }
                ("filter" | "reduce", _) if is_first => {
                    let msg = format!("`{}` without an arrow function", rule.name);
                    let hint = "write one, such as `list|filter(v => v.title)`";
                    return Err(Fail::new(value.at, msg, hint));
                }
                _ => self.expr(value)?.text,
            };
            parts.push(match index {
                Some(index) => format!("{}={value}", rule.params[*index]),
                None => value,
            });
        }
        Ok(parts.join(", "))
    }

    fn call(&mut self, name: &str, args: &Args, at: usize) -> Result<Out, Fail> {
        if let Some((variable, target)) = self.imported(name).cloned() {
            return self.imported_macro(&variable, &target, Some(args), at);
        }
        if name == "include" {
            let hint = "capture it with `{% set nav %}{% include … %}{% endset %}`";
            let msg = "`include()` inside an expression";
            return Err(Fail::new(at, msg, hint));
        }
        if matches!(name, "block" | "parent") {
            let hint = "print it straight away, as in `{{ block('name') }}`";
            return Err(Fail::new(
                at,
                format!("`{name}()` inside an expression"),
                hint,
            ));
        }
        if name == "attribute" {
            let [(None, node), (None, key)] = args.as_slice() else {
                let hint = "use it with a value and a key";
                return Err(Fail::new(at, "`attribute()` with these arguments", hint));
            };
            return self.attribute(node, key, None, false);
        }
        let Some(rule) = FUNCTIONS.iter().find(|f| f.name == name) else {
            return Err(unknown_function(name, at));
        };
        let args = match_arguments(rule, args, at)?;
        if name == "pages" {
            // The variable of this name can be called.
            self.capture(name);
        }
        if rule.name == "source" {
            let mut places = args.iter().enumerate();
            let name = places.find(|(i, (index, _))| index.unwrap_or(*i) == 0);
            if let Some((_, (_, name))) = name {
                self.name_text(name, args.len() == 1);
            }
        }
        let args = self.arguments(rule, &args)?;
        Ok(atom(format!("{}({args})", rule.output)))
    }

    /// `block('name')` and `parent()`.
    fn block_call(&mut self, name: &str, args: &Args, at: usize) -> Result<Out, Fail> {
        // The block sees all variables.
        self.reads_all();
        let in_condition = |open: &Open| matches!(&open.block, Block::For(this) if this.part == LoopPart::Condition);
        if self.open.iter().any(in_condition) {
            let hint = "put an `{% if %}` in the loop instead";
            let msg = format!("`{name}()` in the condition of a loop");
            return Err(Fail::new(at, msg, hint));
        }
        if self.in_checked_loop() {
            let hint = "put an `{% if %}` in the loop instead of its condition";
            let msg = format!("`{name}()` in a loop whose condition reads what the loop sets");
            return Err(Fail::new(at, msg, hint));
        }
        if !self.arrows.is_empty() {
            let hint = "keep it with `{% set %}` before this tag";
            let msg = format!("`{name}()` in an arrow function");
            return Err(Fail::new(at, msg, hint));
        }
        if self.macro_mut().is_some() {
            let hint = "pass it to the macro as an argument";
            return Err(Fail::new(at, format!("`{name}()` in a macro"), hint));
        }
        if name == "parent" {
            let in_block = self.open.iter().any(|o| matches!(o.block, Block::Named(_)));
            if !in_block || !self.child {
                let hint = "it works in a block of a file which extends another";
                return Err(Fail::new(at, "`parent()` has no parent here", hint));
            }
            self.shows_loop_to_parent(at);
            return Ok(atom("super()"));
        }
        match args.as_slice() {
            [
                (
                    None,
                    Expr {
                        kind: Kind::Str(block),
                        ..
                    },
                ),
            ] if is_identifier(block) => {
                self.shows_loop(at, Shown::Block(block.clone()));
                Ok(atom(format!("self.{block}()")))
            }
            _ => {
                let hint = "write one fixed name, as in `block('title')`";
                Err(Fail::new(at, "`block()` with these arguments", hint))
            }
        }
    }

    fn sign(&mut self, minus: bool, inner: &Expr) -> Result<Out, Fail> {
        let out = self.expr(inner)?;
        if matches!(inner.kind, Kind::Int(_) | Kind::Float(_)) {
            let text = if minus {
                format!("-{}", out.text)
            } else {
                out.text
            };
            let level = if minus { SIGN } else { FILTER };
            return Ok(Out { text, level });
        }
        // This is how PHP does it.
        let by = if minus { -1 } else { 1 };
        Ok(atom(format!("twig_math({}, '*', {by})", out.text)))
    }

    /// Twig finds no macros with brackets, but dots and brackets are the same
    /// for all else here.
    fn check_brackets(&self, expr: &Expr) -> Result<(), Fail> {
        match &expr.kind {
            Kind::Attr {
                node,
                key,
                in_brackets: true,
                ..
            } if self.is_import(node) => {
                let hint = "write its name after a dot";
                Err(Fail::new(key.at, "a macro in brackets", hint))
            }
            _ => Ok(()),
        }
    }

    /// Refuses `name.macro` before `is defined` and `??`, as Twig does for all
    /// but `_self`.
    fn check_defined(&self, node: &Expr) -> Result<(), Fail> {
        match &node.kind {
            Kind::Attr { node, key, .. } if self.is_import(node) && !is_self(node) => {
                let hint = "Twig allows it only for `_self`, as in `_self.menu is defined`";
                Err(Fail::new(key.at, "a test for a macro of an import", hint))
            }
            _ => Ok(()),
        }
    }

    fn test(&mut self, node: &Expr, name: &str, args: &Args, is: &str) -> Result<Out, Fail> {
        let out = match &node.kind {
            _ if name == "defined" => {
                if matches!(
                    node.kind,
                    Kind::Null
                        | Kind::Bool(_)
                        | Kind::Int(_)
                        | Kind::Float(_)
                        | Kind::Str(_)
                        | Kind::List(_)
                        | Kind::Map(_)
                ) {
                    return Ok(atom((is == "is").to_string()));
                }
                if !can_be_undefined_test(node) || self.is_import(node) {
                    let hint = "use it with a variable or an attribute";
                    return Err(Fail::new(node.at, "`is defined` after this", hint));
                }
                self.check_defined(node)?;
                self.check_brackets(node)?;
                if let Kind::Attr { node, key, .. } = &node.kind
                    && is_self(node)
                    && let Kind::Str(name) = &key.kind
                {
                    let has = self.has_macro(name, key.at)?;
                    return Ok(atom((has == (is == "is")).to_string()));
                }
                self.expr(node)?
            }
            Kind::Call { name: called, args }
                if matches!(name, "empty" | "none")
                    && matches!(called.as_str(), "block" | "parent") =>
            {
                self.block_call(called, args, node.at)?
            }
            _ => self.expr(node)?,
        };
        let mut text = format!("{} {is} {name}", out.at_least(FILTER));
        if let Some((_, value)) = args.first() {
            text = format!("{text}({})", self.expr(value)?.text);
        }
        Ok(Out { text, level: TEST })
    }

    fn binary(
        &mut self,
        expr: &Expr,
        op: &'static str,
        left: &Expr,
        right: &Expr,
    ) -> Result<Out, Fail> {
        match op {
            "and" | "or" => return self.truth(expr),
            "??" => {
                if matches!(left.kind, Kind::Null) {
                    return self.expr(right);
                }
                let (yes, no) = (self.expr(left)?, self.expr(right)?);
                let test = self.branch_test(left, expr)?;
                return choose(yes, &test, no);
            }
            "~" => {
                // `a ~ b ~ c` is one call.
                let (mut parts, mut first) = (vec![right], left);
                while let Kind::Binary {
                    op: "~",
                    left,
                    right,
                } = &first.kind
                {
                    parts.push(right);
                    first = left;
                }
                parts.push(first);
                let parts = parts.iter().rev().map(|p| Ok(self.expr(p)?.text));
                let parts: Result<Vec<_>, Fail> = parts.collect();
                return Ok(atom(format!("twig_concat({})", parts?.join(", "))));
            }
            "matches" => {
                let hint = "regular expressions don't work yet; try `in`, `starts with` or \
                            `ends with`";
                return Err(Fail::new(expr.at, "`matches` is not supported", hint));
            }
            ".." => {
                if let (Some(from), Some(to)) = (whole(left), whole(right))
                    && from <= to
                {
                    return Ok(atom(format!("range({from}, {to} + 1)")));
                }
            }
            _ => {}
        }
        let (a, b) = (self.expr(left)?, self.expr(right)?);
        Ok(match op {
            "==" | "!=" | "<" | ">" | "<=" | ">=" => {
                atom(format!("twig_compare({}, '{op}', {})", a.text, b.text))
            }
            "in" => atom(format!("twig_in({}, {})", a.text, b.text)),
            "not in" => Out {
                text: format!("not twig_in({}, {})", a.text, b.text),
                level: NOT,
            },
            "starts with" => atom(format!("{}.startswith({})", a.at_least(ATOM), b.text)),
            "ends with" => atom(format!("{}.endswith({})", a.at_least(ATOM), b.text)),
            ".." => atom(format!("twig_range({}, {})", a.text, b.text)),
            "b-and" => filtered(a, &format!("bitwise_and({})", b.text))?,
            "b-or" => filtered(a, &format!("bitwise_or({})", b.text))?,
            "b-xor" => filtered(a, &format!("bitwise_xor({})", b.text))?,
            _ => atom(format!("twig_math({}, '{op}', {})", a.text, b.text)),
        })
    }

    /// A key in a map. PHP turns `'1'` into 1.
    fn key(&mut self, key: &Expr) -> Result<String, Fail> {
        if let Some(whole) = array_key(key) {
            return Ok(whole.to_string());
        }
        let out = self.expr(key)?.text;
        Ok(match key.kind {
            Kind::Str(_) => out,
            _ => format!("twig_key({out})"),
        })
    }
}

/// Whether Twig prints what this filter gives without escaping it again. An
/// escaped text is only safe where its own kind of escaping belongs, and Twig
/// has to know the kind from the source.
fn is_safe_for_html(rule: &Rule, args: &Args) -> bool {
    rule.output != "escape"
        || args.first().is_none_or(
            |(_, how)| matches!(&how.kind, Kind::Str(how) if how == "html" || how == "html_attr"),
        )
}

/// The parts of `? :` or `??`: what it tests, and the two results.
fn branches(expr: &Expr) -> Option<(&Expr, &Expr, &Expr)> {
    match &expr.kind {
        Kind::If { test, yes, no } => Some((test, yes.as_ref().unwrap_or(test), no)),
        Kind::Binary {
            op: "??",
            left,
            right,
        } => Some((left, left, right)),
        _ => None,
    }
}

fn choose(yes: Out, test: &str, no: Out) -> Result<Out, Fail> {
    // A test such as `a is empty` would take a following `if` as its argument.
    let yes = match yes.level {
        OR | AND | NOT | TEST => format!("({})", yes.text),
        _ => yes.text,
    };
    Ok(atom(format!("({yes} if {test} else {})", no.text)))
}

fn filtered(out: Out, call: &str) -> Result<Out, Fail> {
    let text = format!("{}|{call}", out.at_least(FILTER));
    Ok(Out {
        text,
        level: FILTER,
    })
}

fn number_out(text: String) -> Out {
    let level = FILTER;
    Out { text, level }
}

/// What Twig allows before `is defined` and `??`.
fn can_be_undefined_test(expr: &Expr) -> bool {
    match &expr.kind {
        Kind::Name(_) => true,
        Kind::Attr { args, .. } => args.is_none(),
        Kind::Call { name, .. } => name == "attribute",
        _ => false,
    }
}

fn gives_boolean(expr: &Expr) -> bool {
    match &expr.kind {
        Kind::Bool(_) | Kind::Not(_) | Kind::Test { .. } => true,
        Kind::Binary { op, .. } => matches!(
            *op,
            "==" | "!="
                | "<"
                | ">"
                | "<="
                | ">="
                | "in"
                | "not in"
                | "starts with"
                | "ends with"
                | "and"
                | "or"
        ),
        _ => false,
    }
}

pub(super) fn whole(expr: &Expr) -> Option<i64> {
    match &expr.kind {
        Kind::Int(number) => Some(*number),
        Kind::Sign(minus, inner) => match inner.kind {
            Kind::Int(number) => Some(if *minus { -number } else { number }),
            _ => None,
        },
        _ => None,
    }
}

/// A fixed key which PHP takes as a whole number, such as 1 and `'1'`.
fn array_key(key: &Expr) -> Option<i64> {
    match &key.kind {
        Kind::Str(text) => {
            let number: i64 = text.parse().ok()?;
            (number.to_string() == *text).then_some(number)
        }
        _ => whole(key),
    }
}

pub(super) fn quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('\'');
    for c in text.chars() {
        match c {
            '\'' => out.push_str("\\'"),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(c),
        }
    }
    out.push('\'');
    out
}
