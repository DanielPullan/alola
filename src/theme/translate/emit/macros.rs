//! `macro`, `import` and `from` tags, and calls of macros.

use std::collections::{BTreeMap, BTreeSet};

use super::names::{PICO_VARIABLES, check_variable, is_self, same_name, two_macros};
use super::{Block, Emitter, Import, Macro, Out, Scope, UNDEFINED, atom};
use crate::theme::translate::expr::{Args, Expr, Kind, Parser};
use crate::theme::translate::lexer::Tag;
use crate::theme::translate::{FUNCTIONS, Fail};

impl Emitter {
    pub(super) fn start_macro(&mut self, tag: &Tag, p: &mut Parser) -> Result<(), Fail> {
        let (name, at) = p.expect_name()?;
        check_variable(&name, at)?;
        if !self.open.is_empty() {
            let hint = "move it to the top of the file";
            return Err(Fail::new(tag.start, "a macro in another tag", hint));
        }
        let is_function = FUNCTIONS.iter().any(|f| f.name == name);
        if is_function || name == "loop" || PICO_VARIABLES.contains(&name.as_str()) {
            return Err(same_name(&name, at));
        }
        if self.imported_macros.contains(&name) || !self.macros.insert(name.clone()) {
            return Err(two_macros(&name, at));
        }
        if let Some(call) = self.early_calls.get(&name) {
            let hint = "move the macro above its first use";
            let msg = format!("the macro `{name}` is used before it is defined");
            return Err(Fail::new(*call, msg, hint));
        }
        self.macro_names.entry(name.clone()).or_insert(at);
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
        self.write(tag, &format!("macro {name}({})", parameters.join(", ")));
        let start = self.slot();
        self.scopes.push(Scope::default());
        self.push(
            tag,
            Block::Macro(Macro {
                at: tag.start,
                names: names.iter().cloned().collect(),
                parameters: names,
                start,
                outside: BTreeSet::new(),
                calls: BTreeMap::new(),
                includes: Vec::new(),
            }),
        )
    }

    pub(super) fn end_macro(&mut self, this: Macro) -> Result<(), Fail> {
        for (name, at) in &this.calls {
            if this.names.contains(name) {
                return Err(same_name(name, *at));
            }
        }
        let mut outside = this.outside;
        if !this.includes.is_empty() {
            if this.names.contains("pages") {
                let hint = "give the argument another name";
                let msg = "a macro with its own `pages` can't include a file";
                return Err(Fail::new(this.at, msg, hint));
            }
            outside.extend(this.names.iter().cloned());
        }
        outside.retain(|name| !this.parameters.contains(name));
        for (slot, listed) in this.includes {
            let names = this.names.iter().filter(|name| !listed.contains(name));
            self.out[slot] = names.map(|name| format!("'{name}': {name}, ")).collect();
        }
        let hide = |name: &String| format!("{{% set {name} = {UNDEFINED} %}}");
        self.out[this.start] = outside.iter().map(hide).collect();
        Ok(())
    }

    pub(super) fn import(&mut self, tag: &Tag, p: &mut Parser) -> Result<(), Fail> {
        let from = p.expression()?;
        if !p.eat_word("as") {
            return Err(p.unexpected("`as`"));
        }
        let (name, at) = p.expect_name()?;
        self.bind(&name, at)?;
        let import = if is_self(&from) {
            self.drop_tag(tag);
            Import::Own
        } else {
            let file = self.expr(&from)?;
            self.check_depth(&file, from.at)?;
            self.write(tag, &format!("import {} as {name}", file.text));
            Import::File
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
            check_variable(&name, at)?;
            let (alias, at) = if p.eat_word("as") {
                p.expect_name()?
            } else {
                (name.clone(), at)
            };
            check_variable(&alias, at)?;
            if !own && name.starts_with('_') {
                let hint = "take the `_` off its name";
                let msg = "a macro with this name can't be used in another file";
                return Err(Fail::new(at, msg, hint));
            }
            let target = if own { &name } else { &alias };
            if !own {
                if alias == "loop" || PICO_VARIABLES.contains(&alias.as_str()) {
                    return Err(same_name(&alias, at));
                }
                if self.macros.contains(&alias) {
                    return Err(two_macros(&alias, at));
                }
                self.macro_names.entry(alias.clone()).or_insert(at);
                self.imported_macros.insert(alias.clone());
            }
            if let Some(scope) = self.scopes.last_mut() {
                let import = if own { Import::Own } else { Import::File };
                scope.macros.insert(alias.clone(), (import, target.clone()));
            }
            names.push(match alias == name {
                true => name,
                false => format!("{name} as {alias}"),
            });
            if !p.eat_punct(',') {
                break;
            }
        }
        if own {
            self.drop_tag(tag);
            return Ok(());
        }
        let file = self.expr(&from)?;
        self.check_depth(&file, from.at)?;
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

    /// What a macro from a `from` tag is called.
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
        check_variable(name, at)?;
        let file = match &node.kind {
            Kind::Name(file) if matches!(self.files(file), Some(Import::File)) => Some(file),
            _ => None,
        };
        let Some(file) = file else {
            return self.own_macro(name, args, at);
        };
        if name.starts_with('_') {
            let hint = "take the `_` off its name";
            let msg = "a macro with this name can't be used in another file";
            return Err(Fail::new(at, msg, hint));
        }
        let args = self.macro_arguments(args)?;
        Ok(atom(format!("{file}.{name}({args})")))
    }

    /// Calls a macro by its name alone.
    pub(super) fn own_macro(
        &mut self,
        name: &str,
        args: Option<&Args>,
        at: usize,
    ) -> Result<Out, Fail> {
        self.macro_names.entry(name.into()).or_insert(at);
        let in_block = self.open.iter().any(|o| matches!(o.block, Block::Named(_)));
        if let Some(this) = self.macro_mut() {
            this.calls.entry(name.into()).or_insert(at);
        } else if !(self.macros.contains(name) || self.child && in_block) {
            self.early_calls.entry(name.into()).or_insert(at);
        }
        let args = self.macro_arguments(args)?;
        Ok(atom(format!("{name}({args})")))
    }

    pub(super) fn macro_arguments(&mut self, args: Option<&Args>) -> Result<String, Fail> {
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
