//! `macro`, `import` and `from` tags, and calls of macros.

use std::collections::BTreeSet;

use super::names::{check_macro, check_target, check_variable, is_self, two_macros};
use super::{Block, Emitter, Import, Macro, Out, Scope, UNDEFINED, atom};
use crate::theme::translate::Fail;
use crate::theme::translate::expr::{Args, Expr, Kind, Parser};
use crate::theme::translate::lexer::Tag;

/// What a macro is called in the output. To Twig a macro and a variable can
/// have the same name, but not to minijinja.
fn output_name(name: &str) -> String {
    format!("twig_macro_{name}")
}

/// The variable of an `import` tag. In Twig it is a variable as well, so a
/// parent can replace its child's.
fn file_name(name: &str) -> String {
    format!("twig_file_{name}")
}

impl Emitter {
    pub(super) fn start_macro(&mut self, tag: &Tag, p: &mut Parser) -> Result<(), Fail> {
        let (name, at) = p.expect_name()?;
        check_macro(&name, at)?;
        if !self.open.is_empty() {
            let hint = "move it to the top of the file";
            return Err(Fail::new(tag.start, "a macro in another tag", hint));
        }
        if self.macros.contains(&name) {
            return Err(two_macros(&name, at));
        }
        self.macros.push(name.clone());
        let (mut names, mut parameters) = (Vec::new(), Vec::new());
        for (name, at, default) in p.parameters()? {
            check_variable(&name, at)?;
            if name == "loop" || names.contains(&name) {
                let hint = "give it another name";
                return Err(Fail::new(at, format!("the argument `{name}`"), hint));
            }
            let default = match default {
                Some(value) => {
                    let out = self.expr(&value)?;
                    self.check_depth(&out, value.at)?;
                    out.text
                }
                None => "none".into(),
            };
            parameters.push(format!("{name}={default}"));
            names.push(name);
        }
        if self.has_early_macros() {
            let block = self.macro_block(&name);
            self.push_tag(format!("{{% if false %}}{{% block {block} %}}"));
        }
        let output = output_name(&name);
        self.write(tag, &format!("macro {output}({})", parameters.join(", ")));
        let start = self.slot();
        self.scopes.push(Scope::default());
        self.push(
            tag,
            Block::Macro(Macro {
                name,
                parameters: names,
                start,
                outside: BTreeSet::new(),
            }),
        )
    }

    pub(super) fn end_macro(&mut self, tag: &Tag, this: &Macro) {
        let hide = |name: &String| format!("{{% set {name} = {UNDEFINED} %}}");
        self.out[this.start] = this.outside.iter().map(hide).collect();
        self.write(tag, "endmacro");
        if self.has_early_macros() {
            let (store, name) = (self.macro_store(), output_name(&this.name));
            self.push_tag(format!(
                "{{% set {store}.{name} = {name} %}}{{% endblock %}}{{% endif %}}"
            ));
        }
    }

    fn has_early_macros(&self) -> bool {
        !self.plan.early_macros.is_empty()
    }

    /// The namespace which holds the file's macros, if they are there early.
    fn macro_store(&self) -> String {
        format!("twig_macros_{}", self.id)
    }

    fn macro_block(&self, name: &str) -> String {
        format!("twig_block_{}_{name}", self.id)
    }

    /// Makes the macros before the first tag. Each stays in its place, so that
    /// errors name the right line, but in a block, which can be called before.
    pub(super) fn declare_macros(&mut self) {
        if !self.has_early_macros() {
            return;
        }
        let store = self.macro_store();
        let mut tags = format!("{{% set {store} = namespace() %}}");
        for name in &self.plan.early_macros {
            let (block, name) = (self.macro_block(name), output_name(name));
            // The variable is for files which import this one.
            tags += &format!(
                "{{% set twig_unused = self.{block}() %}}{{% set {name} = {store}.{name} %}}"
            );
        }
        self.push_tag(tags);
    }

    /// What a macro from a `from` tag is called in the output. A parent would
    /// replace its child's of the same name.
    fn import_name(&self, name: &str) -> String {
        match self.child {
            true => format!("twig_import_{}_{name}", self.id),
            false => format!("twig_import_{name}"),
        }
    }

    /// Whether this tag is outside all blocks and macros.
    fn is_file_level(&self) -> bool {
        self.scopes.len() == 1
    }

    pub(super) fn import(&mut self, tag: &Tag, p: &mut Parser) -> Result<(), Fail> {
        let from = p.expression()?;
        if !p.eat_word("as") {
            return Err(p.unexpected("`as`"));
        }
        let (name, at) = p.expect_name()?;
        check_target(&name, at)?;
        let output = file_name(&name);
        let import = if is_self(&from) {
            if self.is_file_level() {
                // Only a child's blocks use it. In a parent this takes away the
                // child's of the same name, as in Twig.
                let value = match self.child && self.has_early_macros() {
                    true => self.macro_store(),
                    false => "none".into(),
                };
                self.write(tag, &format!("set {output} = {value}"));
            } else {
                self.drop_tag(tag);
            }
            Import::Own
        } else {
            let file = self.expr(&from)?;
            self.check_depth(&file, from.at)?;
            self.name_files(&from, true);
            self.write(tag, &format!("import {} as {output}", file.text));
            Import::File(output)
        };
        if let Some(scope) = self.scopes.last_mut() {
            scope.files.insert(name, import);
        }
        Ok(())
    }

    pub(super) fn import_macros(&mut self, tag: &Tag, p: &mut Parser) -> Result<(), Fail> {
        let from = p.expression()?;
        if !p.eat_word("import") {
            return Err(p.unexpected("`import`"));
        }
        let own = is_self(&from);
        let mut names = Vec::new();
        loop {
            let (name, at) = p.expect_name()?;
            check_macro(&name, at)?;
            let (alias, at) = if p.eat_word("as") {
                p.expect_name()?
            } else {
                (name.clone(), at)
            };
            check_macro(&alias, at)?;
            if matches!(alias.as_str(), "attribute" | "block" | "include" | "parent") {
                let hint = "give it another name with `as`";
                let msg = format!("`{alias}` is also a function");
                return Err(Fail::new(at, msg, hint));
            }
            let import = if own {
                Import::Own
            } else {
                let output = self.import_name(&alias);
                names.push(format!("{} as {output}", output_name(&name)));
                Import::File(output)
            };
            if let Some(scope) = self.scopes.last_mut() {
                scope.macros.insert(alias, (import, name));
            }
            if !p.eat_punct(',') {
                break;
            }
        }
        if own {
            // The output has no variable for these.
            self.drop_tag(tag);
            return Ok(());
        }
        let file = self.expr(&from)?;
        self.check_depth(&file, from.at)?;
        self.name_files(&from, true);
        let names = names.join(", ");
        self.write(tag, &format!("from {} import {names}", file.text));
        Ok(())
    }

    /// The macro this is in. It can only be the outermost tag.
    pub(super) fn macro_mut(&mut self) -> Option<&mut Macro> {
        match self.open.first_mut().map(|open| &mut open.block) {
            Some(Block::Macro(this)) => Some(this),
            _ => None,
        }
    }

    /// Notes that a macro reads this name from around it.
    pub(super) fn reads_outside(&mut self, name: &str) {
        if let Some(this) = self.macro_mut()
            && !this.parameters.iter().any(|p| p == name)
        {
            this.outside.insert(name.into());
        }
    }

    /// What an `import` made, if it can be seen here.
    pub(super) fn files(&self, name: &str) -> Option<&Import> {
        self.visible_scopes()
            .find_map(|scope| scope.files.get(name))
    }

    /// Where a macro from a `from` tag is from, and its name there.
    pub(super) fn imported(&self, name: &str) -> Option<&(Import, String)> {
        self.visible_scopes()
            .find_map(|scope| scope.macros.get(name))
    }

    /// Blocks see what the file imported, but macros don't.
    fn visible_scopes(&self) -> impl Iterator<Item = &Scope> {
        let in_macro = matches!(
            self.open.first().map(|open| &open.block),
            Some(Block::Macro(_))
        );
        let count = if in_macro { 1 } else { self.scopes.len() };
        self.scopes.iter().rev().take(count)
    }

    pub(super) fn is_import(&self, node: &Expr) -> bool {
        is_self(node) || matches!(&node.kind, Kind::Name(name) if self.files(name).is_some())
    }

    pub(super) fn macro_call(
        &mut self,
        node: &Expr,
        name: &str,
        args: Option<&Args>,
        at: usize,
    ) -> Result<Out, Fail> {
        check_macro(name, at)?;
        let file = match &node.kind {
            Kind::Name(file) => self.files(file).cloned(),
            _ => None,
        };
        let file = match (file, &node.kind) {
            (Some(Import::File(file)), _) => file,
            (Some(Import::Own), Kind::Name(file)) if self.may_be_replaced(file) => file_name(file),
            _ => return self.own_macro(name, args, at),
        };
        let args = self.macro_arguments(args, at)?;
        Ok(atom(format!("{file}.{}({args})", output_name(name))))
    }

    /// Whether this `import _self` is one outside the blocks of a child, seen
    /// from a block. The parent may have another import of this name.
    fn may_be_replaced(&self, name: &str) -> bool {
        self.child
            && !matches!(self.open.first(), Some(open) if matches!(open.block, Block::Macro(_)))
            && self.scopes.len() > 1
            && !self.scopes[1..]
                .iter()
                .any(|scope| scope.files.contains_key(name))
    }

    /// Calls a macro by its name alone.
    pub(super) fn own_macro(
        &mut self,
        name: &str,
        args: Option<&Args>,
        at: usize,
    ) -> Result<Out, Fail> {
        if !self.macros.iter().any(|known| known == name) {
            self.early_calls.insert(name.into());
        }
        let args = self.macro_arguments(args, at)?;
        if self.plan.missing_macros.contains(name) {
            // Twig takes it as null.
            return Ok(atom("none"));
        }
        let name = output_name(name);
        Ok(atom(match self.has_early_macros() {
            true => format!("{}.{name}({args})", self.macro_store()),
            false => format!("{name}({args})"),
        }))
    }

    pub(super) fn macro_arguments(
        &mut self,
        args: Option<&Args>,
        at: usize,
    ) -> Result<String, Fail> {
        if !self.arrows.is_empty() {
            let hint = "use a `for` loop";
            return Err(Fail::new(at, "a macro in an arrow function", hint));
        }
        let mut values = Vec::new();
        for (name, value) in args.into_iter().flatten() {
            if name.is_some() {
                let hint = "give the arguments in order, without names";
                return Err(Fail::new(value.at, "a named argument for a macro", hint));
            }
            values.push(self.known(value)?.text);
        }
        Ok(values.join(", "))
    }
}
