//! `macro`, `import` and `from` tags, and calls of macros.

use std::collections::BTreeSet;

use super::names::{
    check_macro, check_own, check_target, check_variable, is_identifier, is_self, two_macros,
};
use super::{Block, Emitter, Macro, Out, Scope, UNDEFINED, atom};
use crate::theme::translate::expr::{Args, Expr, Kind, Parser};
use crate::theme::translate::lexer::Tag;
use crate::theme::translate::{Fail, MACRO};

/// What a macro is called in the output. To Twig a macro and a variable can
/// have the same name, but not to minijinja. PHP ignores the case.
fn output_name(name: &str) -> String {
    format!("{MACRO}{}", name.to_ascii_lowercase())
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
        let lower = name.to_ascii_lowercase();
        if self.macros.contains(&lower) {
            return Err(two_macros(&name, at));
        }
        self.macros.push(lower);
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
        self.plan.early_macros.is_some()
    }

    /// The namespace which holds the file's macros, if they are there early.
    fn macro_store(&self) -> String {
        format!("twig_macros_{}", self.id)
    }

    fn macro_block(&self, name: &str) -> String {
        format!("twig_block_{}_{}", self.id, name.to_ascii_lowercase())
    }

    /// Makes the macros before the first tag. Each stays in its place, so that
    /// errors name the right line, but in a block, which can be called before.
    pub(super) fn declare_macros(&mut self) {
        let Some(macros) = &self.plan.early_macros else {
            return;
        };
        let store = self.macro_store();
        let mut tags = format!("{{% set {store} = namespace() %}}");
        for name in macros {
            let (block, name) = (self.macro_block(name), output_name(name));
            // The variable is for files which import this one.
            tags += &format!(
                "{{% set twig_unused = self.{block}() %}}{{% set {name} = {store}.{name} %}}"
            );
        }
        self.push_tag(tags);
    }

    /// Writes the tag so that `variable` holds the file. For `_self` that is
    /// the namespace with its macros.
    fn import_as(&mut self, tag: &Tag, from: &Expr, variable: &str) -> Result<(), Fail> {
        if is_self(from) {
            self.imports_self = true;
            self.write(tag, &format!("set {variable} = {}", self.macro_store()));
            return Ok(());
        }
        let file = self.expr(from)?;
        self.check_depth(&file, from.at)?;
        self.name_files(from, true);
        self.write(tag, &format!("import {} as {variable}", file.text));
        Ok(())
    }

    pub(super) fn import(&mut self, tag: &Tag, p: &mut Parser) -> Result<(), Fail> {
        let from = p.expression()?;
        if !p.eat_word("as") {
            return Err(p.unexpected("`as`"));
        }
        let (name, at) = p.expect_name()?;
        check_target(&name, at)?;
        let file = file_name(&name);
        // A macro doesn't see that of the file, also if this tag isn't reached.
        self.reads_outside(&file);
        self.import_as(tag, &from, &file)?;
        // Other files can see that there is something.
        self.push_tag(format!("{{% set {name} = twig_import('{name}') %}}"));
        self.carry(&name);
        self.carry_as(&name, &file);
        if let Some(scope) = self.scopes.last_mut() {
            scope.files.insert(name, true);
        }
        Ok(())
    }

    pub(super) fn import_macros(&mut self, tag: &Tag, p: &mut Parser) -> Result<(), Fail> {
        let from = p.expression()?;
        if !p.eat_word("import") {
            return Err(p.unexpected("`import`"));
        }
        self.froms += 1;
        // A parent would replace its child's of the same name.
        let id = if self.child { &self.id } else { "" };
        let variable = format!("twig_from{id}_{}", self.froms);
        loop {
            let (name, at) = p.expect_name()?;
            check_macro(&name, at)?;
            let (alias, at) = if p.eat_word("as") {
                p.expect_name()?
            } else {
                (name.clone(), at)
            };
            if !is_identifier(&alias) {
                // This makes the error.
                check_macro(&alias, at)?;
            }
            if matches!(alias.as_str(), "attribute" | "block" | "include" | "parent") {
                let hint = "give it another name with `as`";
                let msg = format!("`{alias}` is also a function");
                return Err(Fail::new(at, msg, hint));
            }
            if let Some(scope) = self.scopes.last_mut() {
                let import = (variable.clone(), name);
                // Of two names for one macro, Twig only takes the last.
                scope.macros.retain(|_, other| *other != import);
                scope.macros.insert(alias, import);
            }
            if !p.eat_punct(',') {
                break;
            }
        }
        self.import_as(tag, &from, &variable)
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

    /// Whether an `import` that can be seen here has this name.
    pub(super) fn is_file(&self, name: &str) -> bool {
        self.visible_scopes()
            .any(|scope| scope.files.contains_key(name))
    }

    /// Whether this name still has to hold the import. If it may not, only the
    /// rendering can tell.
    pub(super) fn is_only_file(&self, name: &str) -> bool {
        let mut scopes = self.visible_scopes();
        scopes.find_map(|scope| scope.files.get(name).copied()) == Some(true)
    }

    /// Lets go of the import with this name, as a `set` tag gives it another
    /// value. That may only last to the end of a block, or never happen.
    pub(super) fn replace_file(&mut self, name: &str) {
        if !self.is_file(name) {
            return;
        }
        let count = self.visible_count();
        for scope in self.scopes.iter_mut().rev().take(count) {
            if let Some(is_only) = scope.files.get_mut(name) {
                *is_only = false;
            }
        }
        let file = file_name(name);
        self.push_tag(format!("{{% set {file} = {UNDEFINED} %}}"));
        self.carry_as(name, &file);
    }

    /// Where a macro from a `from` tag is from, and its name there. A block in
    /// a block sees none.
    pub(super) fn imported(&self, name: &str) -> Option<&(String, String)> {
        let blocks = self.open.iter();
        let blocks = blocks.filter(|open| matches!(open.block, Block::Named(_)));
        if blocks.count() > 1 {
            // Twig's own mistake.
            return None;
        }
        self.visible_scopes()
            .find_map(|scope| scope.macros.get(name))
    }

    /// Blocks see what the file imported, but macros don't.
    fn visible_scopes(&self) -> impl Iterator<Item = &Scope> {
        self.scopes.iter().rev().take(self.visible_count())
    }

    fn visible_count(&self) -> usize {
        let in_macro = matches!(
            self.open.first().map(|open| &open.block),
            Some(Block::Macro(_))
        );
        if in_macro { 1 } else { self.scopes.len() }
    }

    pub(super) fn is_import(&self, node: &Expr) -> bool {
        is_self(node) || matches!(&node.kind, Kind::Name(name) if self.is_file(name))
    }

    /// `file.name(…)`, where the file is `_self` or an import.
    pub(super) fn macro_call(
        &mut self,
        node: &Expr,
        name: &str,
        args: Option<&Args>,
        at: usize,
    ) -> Result<Out, Fail> {
        if let Kind::Name(file) = &node.kind
            && !is_self(node)
        {
            if self.is_bound(file) || self.may_be_item(file) {
                let msg = format!("`{file}` is another variable here, and not the import");
                return Err(Fail::new(node.at, msg, "give one of them another name"));
            }
            check_macro(name, at)?;
            let mut variable = file_name(file);
            if self.macro_mut().is_none() {
                // Another file can set a variable of this name.
                variable = format!("twig_imported({file}, {variable})");
            }
            return self.imported_macro(&variable, name, args, at);
        }
        let args = self.macro_arguments(args, at)?;
        if !self.has_macro(name, at)? {
            // Twig takes it as null.
            return Ok(atom("none"));
        }
        let name = output_name(name);
        Ok(atom(match self.has_early_macros() {
            true => format!("{}.{name}({args})", self.macro_store()),
            false => format!("{name}({args})"),
        }))
    }

    /// Whether `_self` has this macro. The first pass always says yes.
    pub(super) fn has_macro(&mut self, name: &str, at: usize) -> Result<bool, Fail> {
        check_macro(name, at)?;
        check_own(name, at)?;
        let lower = name.to_ascii_lowercase();
        let has = !self.plan.missing_macros.contains(&lower);
        if !self.macros.contains(&lower) {
            self.early_calls.insert(lower);
        }
        Ok(has)
    }

    /// If there is no such macro, or the import didn't happen, `unknown_method`
    /// of the environment makes the error.
    pub(super) fn imported_macro(
        &mut self,
        variable: &str,
        name: &str,
        args: Option<&Args>,
        at: usize,
    ) -> Result<Out, Fail> {
        let args = self.macro_arguments(args, at)?;
        Ok(atom(format!("{variable}.{}({args})", output_name(name))))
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
