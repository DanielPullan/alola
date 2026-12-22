//! `_context`, which holds all variables.

use super::values::quote;
use super::{Block, Emitter, LoopPart, Open, Out, Scope, atom};
use crate::theme::translate::Fail;
use crate::theme::translate::expr::{Expr, Kind};

/// A variable which the file has set.
#[derive(Debug)]
pub(super) struct Known {
    name: String,
    /// It was set in an `if`, so it may not be there.
    is_maybe: bool,
    /// It was set again after other variables. If it wasn't there before, it
    /// comes after them, and else before.
    is_unordered: bool,
}

pub(super) fn is_context(expr: &Expr) -> bool {
    matches!(&expr.kind, Kind::Name(name) if name == "_context")
}

impl Emitter {
    /// Notes that a variable is set here.
    pub(super) fn note_known(&mut self, name: &str) {
        let is_maybe = self
            .open
            .iter()
            .any(|open| matches!(open.block, Block::If { .. }));
        let last = self.known.len().saturating_sub(1);
        match self.known.iter().position(|known| known.name == name) {
            Some(at) => {
                let known = &mut self.known[at];
                known.is_unordered |= known.is_maybe && at < last;
                known.is_maybe &= is_maybe;
            }
            None => self.known.push(Known {
                name: name.into(),
                is_maybe,
                is_unordered: false,
            }),
        }
    }

    /// What is set in these tags is gone after them.
    pub(super) fn forget_known(&mut self, open: &Open) {
        let is_scope = matches!(
            open.block,
            Block::For(_)
                | Block::With(_)
                | Block::Named(_)
                | Block::Macro(_)
                | Block::Filter { scoped: true, .. }
        );
        if is_scope {
            self.known.truncate(open.known);
        }
    }

    /// `_context` as a value of its own: a map of all variables, in the order
    /// in which they were set.
    pub(super) fn whole_context(&mut self, at: usize) -> Result<Out, Fail> {
        self.check_context(at)?;
        let is_nested = |open: &Open| matches!(open.block, Block::For(_) | Block::With(_));
        if self.open.iter().any(is_nested) {
            let hint = "keep it with `{% set %}` before this tag; `_context[name]` works here";
            let msg = "all of `_context` in a `for` or `with`";
            return Err(Fail::new(at, msg, hint));
        }
        let has_import = |scope: &Scope| !(scope.files.is_empty() && scope.macros.is_empty());
        if self.scopes.iter().any(has_import) {
            let hint = "keep it with `{% set %}` before the import";
            let msg = "all of `_context` after an import, which Twig has in there as well";
            return Err(Fail::new(at, msg, hint));
        }
        if let Some(known) = self.known.iter().find(|known| known.is_unordered) {
            let msg = format!(
                "all of `_context`, where the place of `{}` depends on an `if`",
                known.name
            );
            let hint = "set the variable before the `if` as well";
            return Err(Fail::new(at, msg, hint));
        }
        // A block can come later than what is set after it.
        let named = self
            .open
            .iter()
            .find(|open| matches!(open.block, Block::Named(_)));
        if named.is_some_and(|open| self.known.len() > open.known + 1) {
            let hint = "keep it with `{% set %}` at the start of the block";
            let msg = "all of `_context` in a block which has set several variables";
            return Err(Fail::new(at, msg, hint));
        }
        self.uses_context = true;
        let names: Vec<_> = self.known.iter().map(|known| quote(&known.name)).collect();
        let first = self.first_variables();
        Ok(atom(format!(
            "twig_context([{}], {first})",
            names.join(", ")
        )))
    }

    /// Whether another file has set variables before this one. Then their order
    /// isn't known.
    pub(super) fn note_first_variables(&mut self) {
        if self.plan.uses_context {
            let first = self.first_variables();
            self.push_tag(format!("{{% set {first} = twig_has_others() %}}"));
        }
    }

    fn first_variables(&self) -> String {
        format!("twig_others_{}", self.id)
    }

    /// `_context[key]`, where the name is only known later.
    pub(super) fn context_value(&mut self, key: &Expr) -> Result<Out, Fail> {
        self.check_context(key.at)?;
        self.reads_all();
        let key = self.expr(key)?.text;
        Ok(atom(format!("twig_variable({key})")))
    }

    /// Notes that any variable could be read here.
    pub(super) fn reads_all(&mut self) {
        for open in &mut self.open {
            let Block::For(this) = &mut open.block else {
                continue;
            };
            match (&this.part, &mut this.condition) {
                (LoopPart::Condition, Some(read)) => {
                    read.insert("_context".into());
                }
                (LoopPart::Else, Some(_)) => {
                    self.checked_loops.insert(this.id);
                }
                _ => {}
            }
        }
    }

    fn check_context(&mut self, at: usize) -> Result<(), Fail> {
        let hint = "`_context.name` with a fixed name works here";
        if !self.arrows.is_empty() {
            return Err(Fail::new(at, "`_context` in an arrow function", hint));
        }
        if self.macro_mut().is_some() {
            return Err(Fail::new(at, "`_context` in a macro", hint));
        }
        Ok(())
    }
}
