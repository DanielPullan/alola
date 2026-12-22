//! `for` tags, and `loop`.

use std::collections::{BTreeMap, BTreeSet};

use super::names::check_target;
use super::{Block, Emitter, Loop, LoopPart, Out, UNDEFINED, atom};
use crate::theme::translate::expr::{Expr, Kind, Parser};
use crate::theme::translate::lexer::Tag;
use crate::theme::translate::{Fail, LoopUse, OddLoop, Shown};

impl Emitter {
    pub(super) fn start_for(&mut self, tag: &Tag, p: &mut Parser) -> Result<(), Fail> {
        let targets = p.targets()?;
        if targets.len() > 2 {
            let hint = "use `for value in …` or `for key, value in …`";
            return Err(Fail::new(targets[2].1, "too many variables", hint));
        }
        if !p.eat_op("in") {
            return Err(p.unexpected("`in`"));
        }
        let items = p.expression()?;
        let at = items.at;
        self.in_list = Some(false);
        let list = self.expr(&items)?;
        let has_loop = self.in_list.take() == Some(true);
        let list = match targets.len() {
            2 => atom(format!("twig_items({})", list.text)),
            _ if self.gives_values(&items) => list,
            _ => atom(format!("twig_values({})", list.text)),
        };
        self.check_depth(&list, at)?;
        let before = self.slot();
        self.loops += 1;
        let id = self.loops;
        let is_checked = self.plan.checked_loops.contains(&id);
        let names = targets.iter().map(|t| t.0.clone()).collect();
        self.push(
            tag,
            Block::For(Loop {
                id,
                targets: names,
                before,
                start: 0,
                assigned: BTreeMap::new(),
                part: LoopPart::Condition,
                condition: None,
                is_checked,
                has_loop,
                parents: Vec::new(),
                in_lists: Vec::new(),
            }),
        )?;
        for (name, at) in &targets {
            check_target(name, *at)?;
        }
        let mut body = targets
            .iter()
            .map(|t| t.0.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        body = format!("for {body} in {}", list.text);
        let mut check = None;
        if p.eat_word("if") {
            if let Some(this) = self.innermost_loop() {
                this.condition = Some(BTreeSet::new());
            }
            let test = self.condition(p)?;
            match is_checked {
                true => check = Some(test),
                false => body = format!("{body} if {test}"),
            }
        }
        self.write(tag, &body);
        let start = self.slot();
        if let Some(this) = self.innermost_loop() {
            this.start = start;
            this.part = LoopPart::Body;
            if let Some(test) = check {
                let store = this.store();
                // Twig still has the last of these in the `else`.
                let keep = |name: &String| format!("{{% set {store}.{name} = {name} %}}");
                let mut tags: String = this.targets.iter().map(keep).collect();
                tags += &format!(
                    "{{% if {test} %}}{{% set {store}.twig_index = {store}.twig_index + 1 %}}"
                );
                self.push_tag(tags);
            }
        }
        Ok(())
    }

    /// Whether `loop` in another file or block would be that of a checked loop,
    /// which has other numbers.
    pub(super) fn in_checked_loop(&self) -> bool {
        let mut blocks = self.open.iter().rev().map(|open| &open.block);
        blocks
            .find_map(|block| match block {
                Block::For(this) if this.part == LoopPart::Body => Some(this.is_checked),
                Block::Named(_) => Some(false),
                _ => None,
            })
            .unwrap_or(false)
    }

    /// The loops around this place, from the inside, as far as the block goes.
    fn loops_here(&mut self) -> impl Iterator<Item = &mut Loop> {
        let blocks = self.open.iter_mut().rev().map(|open| &mut open.block);
        blocks
            .take_while(|block| !matches!(block, Block::Named(_)))
            .filter_map(|block| match block {
                Block::For(this) => Some(this),
                _ => None,
            })
    }

    /// The innermost open block.
    fn block_here(&self) -> Option<String> {
        self.open.iter().rev().find_map(|open| match &open.block {
            Block::Named(name) => Some(name.clone()),
            _ => None,
        })
    }

    /// Notes what can read `loop` here, unless a loop here gives it.
    pub(super) fn uses_loop(&mut self, at: usize, shown: Shown) {
        if !self.loops_here().any(|this| this.part == LoopPart::Body) {
            let block = self.block_here();
            self.loop_uses.push((at, LoopUse { block, shown }));
        }
    }

    /// Notes something that sees `loop`: a block or an include.
    pub(super) fn shows_loop(&mut self, at: usize, shown: Shown) {
        self.uses_loop(at, shown.clone());
        let is_file = !matches!(shown, Shown::Block(_));
        let mut in_else = false;
        for (i, this) in self.loops_here().enumerate() {
            in_else |= i == 0 && this.part == LoopPart::Else;
            this.has_loop |= i == 0 || is_file;
        }
        if in_else {
            self.odd_loops.push((at, OddLoop::Else, shown));
        }
    }

    /// Notes a `parent()`, whose block sees `loop` as well.
    pub(super) fn shows_loop_to_parent(&mut self, at: usize) {
        if let Some(this) = self.loops_here().next() {
            this.parents.push((at, this.part == LoopPart::Else));
        }
    }

    /// Notes that the file reads `loop.name` or the like in a loop.
    fn reads_own_loop(&mut self, at: usize) {
        let in_list = self.in_list.is_some();
        self.in_list = self.in_list.map(|_| true);
        if let Some(this) = self.loops_here().next() {
            match in_list {
                true => this.in_lists.push(at),
                false => this.has_loop = true,
            }
        }
    }

    /// Notes a key that Twig may take for `parent` in `loop.parent`. All loops
    /// then have to be there, unless the inner one isn't.
    pub(super) fn may_read_outer_loop(&mut self, key: &Expr) {
        let is_other = match &key.kind {
            Kind::Str(name) => name != "parent",
            Kind::Int(_) | Kind::Float(_) | Kind::Bool(_) | Kind::Null => true,
            _ => false,
        };
        if !is_other && self.loops_here().next().is_some_and(|this| this.has_loop) {
            self.loops_here().for_each(|this| this.has_loop = true);
        }
    }

    /// Finds the places where a loop which is closed now has another `loop` than
    /// in Twig.
    fn compare_loop(&mut self, this: &Loop) {
        let parent = self.block_here().map_or(Shown::Any, Shown::Block);
        for (at, in_else) in &this.parents {
            match (this.has_loop, in_else) {
                (false, false) => self.odd_loops.push((*at, OddLoop::Parent, parent.clone())),
                (true, true) => self.odd_loops.push((*at, OddLoop::Else, parent.clone())),
                (true, false) => {}
                // Both have that of the loop around this one.
                (false, true) => self.shows_loop_to_parent(*at),
            }
        }
        if !this.has_loop {
            let places = this
                .in_lists
                .iter()
                .map(|at| (*at, OddLoop::List, Shown::Here));
            self.odd_loops.extend(places);
        }
    }

    /// Whether a `for` or `with` here gives this name a value of its own.
    pub(super) fn is_bound(&self, name: &str) -> bool {
        self.open.iter().any(|open| match &open.block {
            Block::For(this) => {
                this.part != LoopPart::Else && this.targets.iter().any(|t| t == name)
            }
            Block::With(names) => names.iter().any(|n| n == name),
            _ => false,
        })
    }

    /// Whether this is the `else` of a loop with a condition, where the name
    /// has the last item if there was one.
    pub(super) fn may_be_item(&self, name: &str) -> bool {
        self.open.iter().any(|open| match &open.block {
            Block::For(this) => {
                this.part == LoopPart::Else
                    && this.condition.is_some()
                    && this.targets.iter().any(|t| t == name)
            }
            _ => false,
        })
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

    pub(super) fn start_loop_else(&mut self, tag: &Tag) {
        let checked = match self.innermost_loop() {
            Some(this) if this.is_checked => Some((this.store(), this.targets.clone())),
            _ => None,
        };
        // Twig forgets what is set here, as in the loop itself.
        let Some((store, targets)) = checked else {
            self.write(tag, "else");
            self.push_tag("{% with %}");
            return;
        };
        self.push_tag("{% endif %}");
        self.write(tag, "endfor");
        let mut tags = format!("{{% if {store}.twig_index == 0 %}}{{% with %}}");
        for name in targets {
            tags += &format!("{{% set {name} = {store}.{name} %}}");
        }
        self.push_tag(tags);
    }

    /// The loop, if that is the innermost open tag.
    fn innermost_loop(&mut self) -> Option<&mut Loop> {
        match self.open.last_mut().map(|open| &mut open.block) {
            Some(Block::For(this)) => Some(this),
            _ => None,
        }
    }

    /// Whether minijinja's `for` goes over the values, as Twig's always does.
    /// It would go over the keys of a map and the letters of a string.
    fn gives_values(&self, items: &Expr) -> bool {
        match &items.kind {
            Kind::List(_) => true,
            Kind::Binary { op: "..", .. } => true,
            Kind::Name(name) => name == "pages" && !self.pages_is_bound,
            Kind::Call { name, .. } => {
                matches!(name.as_str(), "pages" | "range") && self.imported(name).is_none()
            }
            _ => false,
        }
    }

    pub(super) fn end_for(&mut self, tag: &Tag, this: Loop) -> Result<(), Fail> {
        self.compare_loop(&this);
        let has_else = this.part == LoopPart::Else;
        if has_else {
            self.push_tag("{% endwith %}");
        } else if this.is_checked {
            self.push_tag("{% endif %}");
        }
        self.write(
            tag,
            match has_else && this.is_checked {
                true => "endif",
                false => "endfor",
            },
        );
        if this.assigned.is_empty() && !this.is_checked {
            return Ok(());
        }
        let store = this.store();
        let read = this.condition.unwrap_or_default();
        if !this.is_checked && this.assigned.keys().any(|name| reads(&read, name)) {
            self.checked_loops.insert(this.id);
        }
        let (mut before, mut start) = (Vec::new(), String::new());
        for (name, source) in &this.assigned {
            self.reads_outside(name);
            before.push(format!("{name}={name}"));
            start += &format!("{{% set {name} = {store}.{name} %}}");
            let value = format!("({store}.{name} if {name} is defined else {name})");
            self.push_tag(format!("{{% set {name} = {value} %}}"));
            self.carry_as(source, name);
        }
        if this.is_checked {
            before.push("twig_index=0".into());
            for name in &this.targets {
                self.reads_outside(name);
                before.push(format!("{name}={name}"));
            }
        }
        let before = before.join(", ");
        self.out[this.before] = format!("{{% set {store} = namespace({before}) %}}");
        self.out[this.start] = start;
        Ok(())
    }

    /// Passes a variable's new value on to the next round of the loop.
    pub(super) fn carry(&mut self, name: &str) {
        self.carry_as(name, name);
    }

    /// The same for a variable of the output which goes with `name`.
    pub(super) fn carry_as(&mut self, name: &str, variable: &str) {
        for open in self.open.iter_mut().rev() {
            match &mut open.block {
                Block::For(this) => {
                    // After the loop this has the value from before it.
                    if this.targets.iter().any(|t| t == name) {
                        return;
                    }
                    this.assigned.insert(variable.into(), name.into());
                    let store = this.store();
                    self.push_tag(format!("{{% set {store}.{variable} = {variable} %}}"));
                    return;
                }
                Block::Filter {
                    scoped: true, sets, ..
                } => {
                    *sets = true;
                    return;
                }
                Block::With(_) | Block::Named(_) | Block::Macro(_) => return,
                _ => {}
            }
        }
    }

    pub(super) fn loop_value(&mut self, key: &Expr) -> Result<Out, Fail> {
        let fail = |msg: &str, hint: &str| Err(Fail::new(key.at, msg, hint));
        let name = match &key.kind {
            Kind::Str(name) => name.as_str(),
            _ => "",
        };
        let needs_length = matches!(name, "length" | "last" | "revindex" | "revindex0");
        if !needs_length && !matches!(name, "index" | "index0" | "first") {
            if name == "parent" {
                let hint = "keep what you need with `{% set %}` before the inner loop";
                return fail("`loop.parent` is not supported", hint);
            }
            let hint = "it has index, index0, first, last, length, revindex and revindex0";
            return fail("`loop` has no such value", hint);
        }
        let mut in_macro = false;
        for open in self.open.iter().rev() {
            match &open.block {
                Block::For(this) => {
                    let hint = "use it inside the loop";
                    let is_body = this.part == LoopPart::Body;
                    let out = match this.part {
                        LoopPart::Condition => fail("`loop` in the condition of a loop", hint),
                        LoopPart::Else => fail("`loop` in the `else` of a loop", hint),
                        LoopPart::Body if needs_length && this.condition.is_some() => fail(
                            "this is not known in a loop with a condition",
                            "put an `{% if %}` in the loop instead",
                        ),
                        LoopPart::Body if this.is_checked => {
                            let store = this.store();
                            self.capture(&store);
                            Ok(atom(match name {
                                "index0" => format!("({store}.twig_index - 1)"),
                                "first" => format!("({store}.twig_index == 1)"),
                                _ => format!("{store}.twig_index"),
                            }))
                        }
                        LoopPart::Body => {
                            self.capture("loop");
                            Ok(atom(format!("loop.{name}")))
                        }
                    };
                    if is_body {
                        self.reads_own_loop(key.at);
                    }
                    return out;
                }
                Block::Named(_) => break,
                Block::Macro(_) => in_macro = true,
                _ => {}
            }
        }
        if in_macro {
            return Ok(atom(UNDEFINED));
        }
        if needs_length {
            let hint =
                "pass it on with a variable, such as `{% include '…' with {last: loop.last} %}`";
            return fail("no loop is open here", hint);
        }
        self.capture("loop");
        self.uses_loop(key.at, Shown::Here);
        Ok(atom(format!("loop.{name}")))
    }
}

/// Whether a condition with these variables reads this one.
fn reads(read: &BTreeSet<String>, name: &str) -> bool {
    read.contains(name) || read.contains("_context")
}
