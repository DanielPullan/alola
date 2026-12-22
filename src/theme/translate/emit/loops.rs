//! `for` tags, and `loop`.

use std::collections::BTreeSet;

use super::{Block, Emitter, Loop, LoopPart, Out, UNDEFINED, atom};
use crate::theme::translate::Fail;
use crate::theme::translate::expr::{Expr, Kind, Parser};
use crate::theme::translate::lexer::Tag;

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
        let list = self.expr(&items)?;
        let list = match targets.len() {
            2 => atom(format!("twig_items({})", list.text)),
            _ if self.gives_values(&items) => list,
            _ => atom(format!("twig_values({})", list.text)),
        };
        self.check_depth(&list, at)?;
        let before = self.slot();
        self.loops += 1;
        let id = self.loops;
        let names = targets.iter().map(|t| t.0.clone()).collect();
        self.push(
            tag,
            Block::For(Loop {
                id,
                targets: names,
                before,
                start: 0,
                assigned: BTreeSet::new(),
                part: LoopPart::Condition,
                condition: None,
            }),
        )?;
        for (name, at) in &targets {
            self.bind(name, *at)?;
        }
        let mut body = targets
            .iter()
            .map(|t| t.0.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        body = format!("for {body} in {}", list.text);
        if p.eat_word("if") {
            if let Some(this) = self.innermost_loop() {
                this.condition = Some(BTreeSet::new());
            }
            let test = self.condition(p)?;
            body = format!("{body} if {test}");
        }
        self.write(tag, &body);
        let start = self.slot();
        if let Some(this) = self.innermost_loop() {
            this.start = start;
            this.part = LoopPart::Body;
        }
        Ok(())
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
        if this.part == LoopPart::Else {
            self.push_tag("{% endwith %}");
        }
        self.write(tag, "endfor");
        if this.assigned.is_empty() {
            return Ok(());
        }
        let read = this.condition.unwrap_or_default();
        if let Some(name) = this.assigned.intersection(&read).next() {
            return Err(Fail::new(
                tag.start,
                format!("this loop changes `{name}`, which its own condition reads"),
                "put an `{% if %}` in the loop instead",
            ));
        }
        let store = format!("twig_loop{}", this.id);
        let (mut before, mut start) = (Vec::new(), String::new());
        for name in &this.assigned {
            self.reads_outside(name);
            before.push(format!("{name}={name}"));
            start += &format!("{{% set {name} = {store}.{name} %}}");
            let value = format!("({store}.{name} if {name} is defined else {name})");
            self.push_tag(format!("{{% set {name} = {value} %}}"));
            self.carry(name);
        }
        let before = before.join(", ");
        self.out[this.before] = format!("{{% set {store} = namespace({before}) %}}");
        self.out[this.start] = start;
        Ok(())
    }

    /// Passes a variable's new value on to the next round of the loop.
    pub(super) fn carry(&mut self, name: &str) {
        for open in self.open.iter_mut().rev() {
            match &mut open.block {
                Block::For(this) => {
                    // After the loop this has the value from before it.
                    if this.targets.iter().any(|t| t == name) {
                        return;
                    }
                    this.assigned.insert(name.into());
                    let store = format!("twig_loop{}", this.id);
                    self.push_tag(format!("{{% set {store}.{name} = {name} %}}"));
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
                    return match this.part {
                        LoopPart::Condition => fail("`loop` in the condition of a loop", hint),
                        LoopPart::Else => fail("`loop` in the `else` of a loop", hint),
                        LoopPart::Body if needs_length && this.condition.is_some() => fail(
                            "this is not known in a loop with a condition",
                            "put an `{% if %}` in the loop instead",
                        ),
                        LoopPart::Body => Ok(atom(format!("loop.{name}"))),
                    };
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
        Ok(atom(format!("loop.{name}")))
    }
}
