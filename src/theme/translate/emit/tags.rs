//! `{{ }}`, and the tags other than loops and macros.

use super::names::{
    check_target, check_variable, filter_rule, is_identifier, match_arguments, unknown_tag,
};
use super::{Block, Emitter, Escape, FileTag, LoopPart, Open, Scope, atom};
use crate::theme::translate::expr::{Args, Expr, Kind, Parser};
use crate::theme::translate::lexer::{Tag, Tok};
use crate::theme::translate::{Fail, Rule, Shown, rule};

/// How many `elseif` the open tags can have between them. minijinja goes one
/// call deeper for each.
const MAX_ELSEIFS: usize = 150;

/// How many filters one tag can have. minijinja goes through them by recursion, and
/// has no limit of its own for them.
const MAX_FILTERS: usize = 100;

impl Emitter {
    pub(super) fn print_tag(&mut self, tag: &Tag) -> Result<(), Fail> {
        if self.is_between_blocks() {
            return Err(outside_blocks(tag.start));
        }
        let mut parser = Parser::new(&tag.tokens, tag.end);
        let expr = parser.expression()?;
        parser.expect_done()?;
        if let Kind::Call { name, args } = &expr.kind
            && name == "include"
        {
            return self.include_call(tag, &expr, args);
        }
        let out = self.print(&expr)?;
        self.check_depth(&out, expr.at)?;
        self.write_print(tag, &out.text);
        Ok(())
    }

    pub(super) fn block_tag(&mut self, tag: &Tag) -> Result<(), Fail> {
        let mut parser = Parser::new(&tag.tokens, tag.end);
        let at = parser.at();
        let Ok((name, _)) = parser.expect_name() else {
            return Err(parser.unexpected("the name of a tag"));
        };
        let p = &mut parser;
        match name.as_str() {
            "if" => self.start_if(tag, p)?,
            "elseif" => self.else_if(tag, p)?,
            "else" => self.start_else(tag, p)?,
            "for" => self.start_for(tag, p)?,
            "set" => self.set(tag, p)?,
            "block" => self.start_block(tag, p)?,
            "extends" => self.extends(tag, p)?,
            "include" => self.include_tag(tag, p)?,
            "macro" => self.start_macro(tag, p)?,
            "import" => self.import(tag, p)?,
            "from" => self.import_macros(tag, p)?,
            "with" => self.start_with(tag, p)?,
            "filter" | "apply" | "spaceless" => self.start_filter(tag, p, &name)?,
            "autoescape" => self.start_autoescape(tag, p)?,
            "do" => {
                let value = p.expression()?;
                let value = self.expr(&value)?;
                self.check_depth(&value, at)?;
                self.write(tag, &format!("set twig_unused = {}", value.text));
            }
            "flush" => self.drop_tag(tag),
            "deprecated" => {
                p.expression()?;
                self.drop_tag(tag);
            }
            _ if name.starts_with("end") => self.end(tag, p, &name, at)?,
            _ => return Err(unknown_tag(&name, at)),
        }
        parser.expect_done()?;
        // Only for `write`: the others keep it in their own way.
        let newline = std::mem::take(&mut self.newline);
        self.end_tag(newline);
        Ok(())
    }

    fn start_if(&mut self, tag: &Tag, p: &mut Parser) -> Result<(), Fail> {
        let test = self.condition(p)?;
        self.write(tag, &format!("if {test}"));
        let (elseifs, has_else) = (0, false);
        self.push(tag, Block::If { elseifs, has_else })
    }

    pub(super) fn condition(&mut self, p: &mut Parser) -> Result<String, Fail> {
        let test = p.expression()?;
        let out = self.truth(&test)?;
        self.check_depth(&out, test.at)?;
        Ok(out.text)
    }

    fn else_if(&mut self, tag: &Tag, p: &mut Parser) -> Result<(), Fail> {
        let used = |open: &Open| match open.block {
            Block::If { elseifs, .. } => elseifs,
            _ => 0,
        };
        if self.open.iter().map(used).sum::<usize>() >= MAX_ELSEIFS {
            let hint = "split the `if` in two";
            return Err(Fail::new(tag.start, "too many `elseif` tags", hint));
        }
        match self.open.last_mut().map(|open| &mut open.block) {
            Some(Block::If { elseifs, has_else }) if !*has_else => *elseifs += 1,
            _ => return Err(self.misplaced(tag.start, "elseif")),
        }
        let test = self.condition(p)?;
        self.write(tag, &format!("elif {test}"));
        Ok(())
    }

    fn start_else(&mut self, tag: &Tag, p: &mut Parser) -> Result<(), Fail> {
        p.expect_done()?;
        match self.open.last_mut().map(|open| &mut open.block) {
            Some(Block::If { has_else, .. }) if !*has_else => {
                *has_else = true;
                self.write(tag, "else");
            }
            Some(Block::For(this)) if this.part != LoopPart::Else => {
                this.part = LoopPart::Else;
                self.start_loop_else(tag);
            }
            _ => return Err(self.misplaced(tag.start, "else")),
        }
        Ok(())
    }

    fn misplaced(&self, at: usize, name: &str) -> Fail {
        let hint = match self.open.last() {
            Some(open) => format!("the open tag here ends with `{}`", open.block.end()),
            None => "no tag is open here".into(),
        };
        Fail::new(at, format!("unexpected `{name}`"), hint)
    }

    fn set(&mut self, tag: &Tag, p: &mut Parser) -> Result<(), Fail> {
        let targets = p.targets()?;
        if self.dynamic_parent && self.is_between_blocks() {
            let hint = "move it above the `extends` tag";
            let msg = "Twig runs this before it works out which file to extend";
            return Err(Fail::new(tag.start, msg, hint));
        }
        let (first, first_at) = &targets[0];
        if !p.eat_op("=") {
            if targets.len() > 1 {
                return Err(p.unexpected("`=`"));
            }
            p.expect_done()?;
            check_variable(first, *first_at)?;
            self.write(tag, &format!("set {first}"));
            return self.push(tag, Block::Set(first.clone(), *first_at));
        }
        let mut values = Vec::new();
        loop {
            let value = p.expression()?;
            let out = self.known(&value)?;
            self.check_depth(&out, value.at)?;
            values.push(out.text);
            if !p.eat_punct(',') {
                break;
            }
        }
        if values.len() != targets.len() {
            let hint = "write one value for each variable";
            return Err(Fail::new(*first_at, "the numbers don't match", hint));
        }
        for (name, at) in &targets {
            check_target(name, *at)?;
        }
        let names: Vec<_> = targets.iter().map(|t| t.0.as_str()).collect();
        let (names, values) = (names.join(", "), values.join(", "));
        self.write(tag, &format!("set {names} = {values}"));
        for (name, _) in &targets {
            self.carry(name);
            self.replace_file(name);
        }
        Ok(())
    }

    fn start_block(&mut self, tag: &Tag, p: &mut Parser) -> Result<(), Fail> {
        let (name, at) = p.expect_name()?;
        if !is_identifier(&name) {
            let hint = "use a name with only letters, numbers and `_`";
            return Err(Fail::new(at, format!("the block name `{name}`"), hint));
        }
        if self.child && !self.extended {
            let hint = "move the `extends` tag to the top";
            return Err(Fail::new(tag.start, "a block before `extends`", hint));
        }
        // A child's block could stand here.
        self.reads_all();
        if self.in_checked_loop() {
            let hint = "take the block out, or put an `{% if %}` in the loop instead of its \
                        condition";
            let msg = "a block in a loop whose condition reads what the loop sets";
            return Err(Fail::new(tag.start, msg, hint));
        }
        if self.macro_mut().is_some() {
            let hint = "move it out of the macro";
            return Err(Fail::new(tag.start, "a block in a macro", hint));
        }
        if !self.blocks.insert(name.clone()) {
            let hint = "each block needs its own name";
            return Err(Fail::new(at, format!("a second block `{name}`"), hint));
        }
        self.shows_loop(tag.start, Shown::Block(name.clone()));
        self.push(tag, Block::Named(name.clone()))?;
        self.scopes.push(Scope::default());
        if p.is_done() {
            self.write(tag, &format!("block {name}"));
            return Ok(());
        }
        // `{% block title page.title %}` has no end tag.
        let value = p.expression()?;
        let out = self.print(&value)?;
        self.check_depth(&out, value.at)?;
        self.write(tag, &format!("block {name}"));
        self.push_tag(format!("{{{{ {} }}}}{{% endblock %}}", out.text));
        self.open.pop();
        self.scopes.pop();
        Ok(())
    }

    fn extends(&mut self, tag: &Tag, p: &mut Parser) -> Result<(), Fail> {
        let hint = "use one `extends` tag, at the top of the file";
        if self.extended {
            return Err(Fail::new(tag.start, "a second `extends` tag", hint));
        }
        if !self.open.is_empty() {
            return Err(Fail::new(tag.start, "`extends` in another tag", hint));
        }
        let parent = p.expression()?;
        if matches!(parent.kind, Kind::List(_)) {
            let hint = "name one file";
            return Err(Fail::new(parent.at, "`extends` with a list", hint));
        }
        let name = self.expr(&parent)?;
        self.check_depth(&name, parent.at)?;
        self.write(tag, &format!("extends {}", name.text));
        self.name_files(&parent, true);
        self.uses_loop(tag.start, shown_files(&parent));
        self.extended = true;
        self.dynamic_parent = !matches!(parent.kind, Kind::Str(_));
        Ok(())
    }

    fn include_tag(&mut self, tag: &Tag, p: &mut Parser) -> Result<(), Fail> {
        let name = p.expression()?;
        let ignore = p.eat_word("ignore");
        if ignore && !p.eat_word("missing") {
            return Err(p.unexpected("`missing`"));
        }
        let with = if p.eat_word("with") {
            Some(p.expression()?)
        } else {
            None
        };
        let only = p.eat_word("only");
        p.expect_done()?;
        self.include(tag, &name, with.as_ref(), only, ignore)
    }

    /// `{{ include(…) }}`, which does the same as the tag.
    fn include_call(&mut self, tag: &Tag, call: &Expr, args: &Args) -> Result<(), Fail> {
        const RULE: Rule = rule(
            "include",
            &["template", "variables", "with_context", "ignore_missing"],
            1,
        );
        let mut found = [None; 4];
        for (i, (index, value)) in match_arguments(&RULE, args, call.at)?.iter().enumerate() {
            found[index.unwrap_or(i)] = Some(*value);
        }
        let [Some(name), variables, with_context, ignore] = found else {
            return Err(Fail::new(call.at, "`include` needs a file", "name one"));
        };
        let flag = |value: Option<&Expr>, default: bool| match value.map(|v| (&v.kind, v.at)) {
            None => Ok(default),
            Some((Kind::Bool(value), _)) => Ok(*value),
            Some((_, at)) => Err(Fail::new(
                at,
                "this argument of `include` has to be fixed",
                "write `true` or `false`",
            )),
        };
        let only = !flag(with_context, true)?;
        let ignore = flag(ignore, false)?;
        self.include(tag, name, variables, only, ignore)
    }

    fn include(
        &mut self,
        tag: &Tag,
        name: &Expr,
        with: Option<&Expr>,
        only: bool,
        ignore: bool,
    ) -> Result<(), Fail> {
        if self.is_between_blocks() {
            return Err(outside_blocks(tag.start));
        }
        let file = self.expr(name)?;
        self.check_depth(&file, name.at)?;
        self.name_files(name, !ignore);
        let mut file = file.text;
        if only {
            let variables = match with {
                Some(with) => self.expr(with)?,
                None => atom("{}"),
            };
            let call = atom(format!(
                "twig_include({file}, {}, {ignore})",
                variables.text
            ));
            self.check_depth(&call, name.at)?;
            self.write_print(tag, &call.text);
            return Ok(());
        }
        if self.macro_mut().is_some() {
            // minijinja would show the file all of the page's variables.
            let hint = "name what it needs, as in `{% include 'f' with {a: a} only %}`";
            let msg = "an include in a macro without `only`";
            return Err(Fail::new(tag.start, msg, hint));
        }
        self.reads_all();
        self.shows_loop(tag.start, shown_files(name));
        if self.in_checked_loop() {
            // The file could read `loop`, and minijinja's has other numbers.
            let hint = "add `only`, or put an `{% if %}` in the loop instead of its condition";
            let msg = "an include in a loop whose condition reads what the loop sets";
            return Err(Fail::new(tag.start, msg, hint));
        }
        let (names, values) = match with {
            Some(with) => self.bindings(with)?,
            None => (Vec::new(), Vec::new()),
        };
        // The `with` also keeps what the file sets out of this one.
        let bindings = with_bindings(&names, &values);
        self.write(tag, format!("with {bindings}").trim_end());
        let is_ignored = ignore;
        let ignore = if ignore { " ignore missing" } else { "" };
        // Trying many names takes a while, which only a helper can count. And
        // minijinja would try the keys of a map, and take an empty list.
        let is_plain = match &name.kind {
            Kind::Str(_) => true,
            Kind::List(names) => {
                !names.is_empty() && names.iter().all(|name| matches!(name.kind, Kind::Str(_)))
            }
            _ => false,
        };
        if !is_plain {
            file = format!("twig_names({file}, {is_ignored})");
        }
        self.push_tag(format!("{{% include {file}{ignore} %}}{{% endwith %}}"));
        Ok(())
    }

    /// Notes the files in the argument of a tag. A name which is only known
    /// later could be one that is there.
    pub(super) fn name_files(&mut self, name: &Expr, is_needed: bool) {
        self.note_files(name, is_needed, false);
    }

    /// The same for `source()`, which gives the text of a file.
    pub(super) fn name_text(&mut self, name: &Expr, is_needed: bool) {
        self.note_files(name, is_needed, true);
    }

    fn note_files(&mut self, name: &Expr, is_needed: bool, is_text: bool) {
        let names = match &name.kind {
            Kind::List(names) => names.as_slice(),
            _ => std::slice::from_ref(name),
        };
        let is_fixed = |name: &Expr| matches!(name.kind, Kind::Str(_));
        let mut files = Vec::new();
        for name in names {
            possible_names(name, &mut files);
        }
        self.named.push(FileTag {
            at: name.at,
            is_needed: is_needed && !names.is_empty() && names.iter().all(is_fixed),
            files,
            is_text,
        });
    }

    /// The names and values in `{a: 1, b: 2}`, as variables.
    fn bindings(&mut self, map: &Expr) -> Result<(Vec<String>, Vec<String>), Fail> {
        let Kind::Map(items) = &map.kind else {
            return Err(Fail::new(
                map.at,
                "the variables have to be written out here",
                "use a map, such as `{name: value}`",
            ));
        };
        let (mut names, mut values) = (Vec::new(), Vec::new());
        for (key, value) in items {
            let Kind::Str(name) = &key.kind else {
                let hint = "use a name";
                return Err(Fail::new(key.at, "this can't name a variable", hint));
            };
            check_target(name, key.at)?;
            let value = self.known(value)?;
            self.check_depth(&value, key.at)?;
            names.push(name.clone());
            values.push(value.text);
        }
        Ok((names, values))
    }

    fn start_with(&mut self, tag: &Tag, p: &mut Parser) -> Result<(), Fail> {
        let (names, values) = if p.is_done() {
            (Vec::new(), Vec::new())
        } else {
            let map = p.expression()?;
            if p.eat_word("only") {
                let hint = "leave out `only`, or move the content to a file and include it";
                return Err(Fail::new(tag.start, "`with … only`", hint));
            }
            self.bindings(&map)?
        };
        let bindings = with_bindings(&names, &values);
        self.write(tag, format!("with {bindings}").trim_end());
        self.push(tag, Block::With(names))
    }

    /// `filter`, `apply` and `spaceless`.
    fn start_filter(&mut self, tag: &Tag, p: &mut Parser, tag_name: &str) -> Result<(), Fail> {
        if self.is_between_blocks() {
            return Err(outside_blocks(tag.start));
        }
        // Each filter, with whether Twig counts what goes in as safe.
        let mut chain = Vec::new();
        let mut safe = tag_name != "apply";
        if tag_name == "spaceless" {
            chain.push("spaceless".to_string());
        } else {
            for count in 1.. {
                let nothing = Expr::empty(p.at());
                let filter = p.filter(nothing)?;
                if count > MAX_FILTERS {
                    let msg = format!("more than {MAX_FILTERS} filters in one tag");
                    let hint = "put some of them in a tag of their own";
                    return Err(Fail::new(filter.at, msg, hint));
                }
                let Kind::Filter { name, args, .. } = &filter.kind else {
                    return Err(p.unexpected("a filter"));
                };
                let rule = filter_rule(name, filter.at)?;
                // These treat captured text in their own way, but Twig has plain
                // text here.
                let is_special = matches!(
                    rule.name,
                    "abs" | "default" | "join" | "link" | "number_format" | "round"
                );
                if is_special && chain.is_empty() && tag_name == "filter" {
                    let msg = format!("a `filter` tag which starts with `{name}`");
                    let hint = format!(
                        "use `{{% set text %}}…{{% endset %}}`, then `{{{{ (text ~ '')|{name} }}}}`"
                    );
                    return Err(Fail::new(filter.at, msg, hint));
                }
                if rule.name != "raw" {
                    if rule.name == "nl2br" && !safe {
                        chain.push("twig_escape".into());
                    }
                    let call = self.filter_call(rule, args, filter.at)?;
                    self.check_depth(&atom(&call), filter.at)?;
                    chain.push(call);
                }
                safe = rule.safe;
                if !p.eat_punct('|') {
                    break;
                }
            }
        }
        match self.escape() {
            Escape::Off => chain.push("safe".into()),
            _ if safe => chain.push("safe".into()),
            Escape::Html => chain.push("twig_escape".into()),
            Escape::Default => {}
        }
        self.write(tag, &format!("filter {}", chain.join("|")));
        let start = self.slot();
        let end = match tag_name {
            "filter" => "endfilter",
            "apply" => "endapply",
            _ => "endspaceless",
        };
        let (scoped, sets) = (tag_name == "filter", false);
        self.push(
            tag,
            Block::Filter {
                end,
                scoped,
                start,
                sets,
            },
        )
    }

    fn start_autoescape(&mut self, tag: &Tag, p: &mut Parser) -> Result<(), Fail> {
        let at = p.at();
        let escape = if p.is_done() {
            Escape::Html
        } else {
            match p.expression()?.kind {
                Kind::Bool(false) => Escape::Off,
                Kind::Bool(true) if p.is_done() || p.eat_word("html") => Escape::Html,
                Kind::Str(name) if name == "html" => Escape::Html,
                _ => {
                    let hint = "only `html` and `false` work";
                    return Err(Fail::new(
                        at,
                        "this kind of escaping is not supported",
                        hint,
                    ));
                }
            }
        };
        self.drop_tag(tag);
        self.push(tag, Block::Autoescape(escape))
    }

    /// The name which can follow `endblock`.
    fn end_name(&self, p: &mut Parser, name: &str) -> Result<(), Fail> {
        if p.is_done() || p.eat_word(name) {
            return Ok(());
        }
        Err(p.unexpected(&format!("`{name}`")))
    }

    fn end(&mut self, tag: &Tag, p: &mut Parser, name: &str, at: usize) -> Result<(), Fail> {
        match self.open.last() {
            Some(open) if open.block.end() == name => {}
            _ => return Err(self.misplaced(at, name)),
        }
        let Some(open) = self.open.pop() else {
            return Ok(());
        };
        match open.block {
            Block::If { .. } => self.write(tag, "endif"),
            Block::For(this) => self.end_for(tag, this)?,
            Block::Set(name, at) => {
                self.write(tag, "endset");
                check_target(&name, at)?;
                self.carry(&name);
                self.replace_file(&name);
            }
            Block::Named(name) => {
                self.scopes.pop();
                self.end_name(p, &name)?;
                self.write(tag, "endblock");
            }
            Block::Macro(this) => {
                self.scopes.pop();
                if let Some(Tok::Name(name)) = p.peek()
                    && !self.macros.contains(name)
                {
                    return Err(p.unexpected("the name of the macro"));
                }
                if !p.is_done() {
                    p.expect_name()?;
                }
                self.end_macro(tag, &this);
            }
            Block::Filter { start, sets, .. } => {
                if sets {
                    self.out[start] = "{% with %}".into();
                    self.push_tag("{% endwith %}");
                }
                self.write(tag, "endfilter");
            }
            Block::With(_) => self.write(tag, "endwith"),
            Block::Autoescape(_) => self.drop_tag(tag),
        }
        Ok(())
    }
}

/// The names which are written out in an expression that gives one of them, as
/// in `wide ? 'a.html' : 'b.html'`.
fn possible_names(expr: &Expr, names: &mut Vec<String>) {
    match &expr.kind {
        Kind::Str(name) => names.push(name.clone()),
        Kind::If { test, yes, no } => {
            possible_names(yes.as_ref().unwrap_or(test), names);
            possible_names(no, names);
        }
        Kind::Binary { op, left, right } if *op == "??" => {
            possible_names(left, names);
            possible_names(right, names);
        }
        Kind::Filter { node, name, args } if name == "default" => {
            possible_names(node, names);
            for (_, value) in args {
                possible_names(value, names);
            }
        }
        _ => {}
    }
}

/// The files of an include, if all their names are fixed.
fn shown_files(name: &Expr) -> Shown {
    let names = match &name.kind {
        Kind::List(names) => names.as_slice(),
        _ => std::slice::from_ref(name),
    };
    let fixed = names.iter().map(|name| match &name.kind {
        Kind::Str(name) => Some(name.clone()),
        _ => None,
    });
    fixed
        .collect::<Option<_>>()
        .map_or(Shown::Any, Shown::Files)
}

/// What minijinja's `with` takes. It works out all the values before it sets
/// a variable, as Twig does.
fn with_bindings(names: &[String], values: &[String]) -> String {
    match names.len() {
        0 => String::new(),
        1 => format!("{} = {}", names[0], values[0]),
        _ => format!("({}) = ({})", names.join(", "), values.join(", ")),
    }
}

pub(super) fn outside_blocks(at: usize) -> Fail {
    Fail::new(
        at,
        "a template which extends another can't print outside a block",
        "move this into a `{% block %}`",
    )
}
