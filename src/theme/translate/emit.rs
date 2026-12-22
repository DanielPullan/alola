//! Writes the template out again as minijinja source.
//!
//! This follows the tags with a stack, in one pass. A few lines can only be
//! written once a later tag is known, so the output is kept in pieces.

use std::collections::{BTreeMap, BTreeSet};

use super::expr::{Args, Expr, Kind, Parser};
use super::lexer::{Piece, Tag, Tok, Token, is_space};
use super::{FILTERS, FUNCTIONS, Fail, Rule};

/// How many tags can be open at once.
const MAX_OPEN: usize = 40;
/// How many `elseif` the open tags can have between them. minijinja goes one
/// call deeper for each.
const MAX_ELSEIFS: usize = 150;
/// How deep one expression can go, counted as minijinja does. Its own limit
/// is 150, for the open tags and the expression together.
const MAX_DEPTH: usize = 140;
/// `a ?: b` writes `a` twice, so nested ones could grow without end.
const MAX_EXPRESSION: usize = 64 * 1024;

/// Undefined, as a value.
const UNDEFINED: &str = "('' if false)";

/// The variables which Pico gives every template.
const PICO_VARIABLES: [&str; 15] = [
    "assets_url",
    "base_url",
    "config",
    "content",
    "current_page",
    "is_front_page",
    "meta",
    "next_page",
    "pages",
    "plugins_url",
    "previous_page",
    "site_title",
    "theme_url",
    "themes_url",
    "version",
];

pub(super) fn emit(pieces: &[Piece]) -> Result<String, Fail> {
    let mut emitter = Emitter {
        child: pieces
            .iter()
            .any(|piece| tag_name(piece) == Some("extends")),
        pages_is_bound: pieces.iter().any(binds_pages),
        scopes: vec![Scope::default()],
        ..Emitter::default()
    };
    for piece in pieces {
        emitter.piece(piece)?;
    }
    emitter.finish()
}

fn tag_name(piece: &Piece) -> Option<&str> {
    match piece {
        Piece::Tag(tag) if !tag.print => match &tag.tokens.first()?.kind {
            Tok::Name(name) => Some(name),
            _ => None,
        },
        _ => None,
    }
}

/// Whether a macro calls one of its arguments `pages`. Elsewhere that name is
/// always Pico's.
fn binds_pages(piece: &Piece) -> bool {
    let is_pages = |token: &Token| token.kind == Tok::Name("pages".into());
    tag_name(piece) == Some("macro")
        && matches!(piece, Piece::Tag(tag) if tag.tokens.iter().any(is_pages))
}

/// How tightly the last operator of some output binds.
type Level = u8;
const OR: Level = 1;
const AND: Level = 2;
const NOT: Level = 3;
const COMPARE: Level = 4;
const ADD: Level = 5;
const MOD: Level = 6;
const SIGN: Level = 7;
const TEST: Level = 8;
/// Filters, and numbers.
const FILTER: Level = 9;
/// Can be followed by `.name`.
const ATOM: Level = 10;

#[derive(Debug, Clone)]
struct Out {
    text: String,
    level: Level,
}

impl Out {
    /// In brackets, if it binds less tightly than this.
    fn at_least(self, level: Level) -> String {
        if self.level < level {
            return format!("({})", self.text);
        }
        self.text
    }
}

fn atom(text: impl Into<String>) -> Out {
    let text = text.into();
    Out { text, level: ATOM }
}

/// Which escaping an `autoescape` tag asks for.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Escape {
    /// No tag: whatever the site's config says.
    Default,
    Html,
    Off,
}

/// A tag which waits for its end.
#[derive(Debug)]
struct Open {
    block: Block,
    at: usize,
}

#[derive(Debug)]
enum Block {
    If {
        elseifs: usize,
        has_else: bool,
    },
    For(Loop),
    Set(String, usize),
    /// A `block` tag.
    Named(String),
    Macro(Macro),
    /// `filter`, `apply` and `spaceless`.
    Filter {
        end: &'static str,
        /// Variables set inside are gone afterwards.
        scoped: bool,
        start: usize,
        sets: bool,
    },
    With(Vec<String>),
    Autoescape(Escape),
}

impl Block {
    fn end(&self) -> &'static str {
        match self {
            Block::If { .. } => "endif",
            Block::For(_) => "endfor",
            Block::Set(..) => "endset",
            Block::Named(_) => "endblock",
            Block::Macro(_) => "endmacro",
            Block::Filter { end, .. } => end,
            Block::With(_) => "endwith",
            Block::Autoescape(_) => "endautoescape",
        }
    }
}

/// A `for` tag. In Twig a variable which is set in a loop keeps its value in
/// the next round. If it was there before the loop, it also keeps it after.
/// minijinja forgets it both times, so such variables are carried in a
/// namespace.
#[derive(Debug)]
struct Loop {
    id: usize,
    targets: Vec<String>,
    /// Where in the output to add what goes before the loop, and at the start
    /// of each round.
    before: usize,
    start: usize,
    assigned: BTreeSet<String>,
    part: LoopPart,
    /// The variables which the condition reads.
    condition: Option<BTreeSet<String>>,
}

#[derive(Debug, PartialEq)]
enum LoopPart {
    Condition,
    Body,
    Else,
}

/// A `macro` tag. Twig's macros see their arguments only, but minijinja's
/// also see the variables around them.
#[derive(Debug)]
struct Macro {
    at: usize,
    parameters: Vec<String>,
    start: usize,
    /// Variables which it reads and which aren't its arguments.
    outside: BTreeSet<String>,
    /// All variables, and all macros and functions it calls as a variable.
    names: BTreeSet<String>,
    calls: BTreeMap<String, usize>,
    /// Where in the output to list its variables, for a file it includes, and
    /// those which are listed there already.
    includes: Vec<(usize, Vec<String>)>,
}

#[derive(Debug, Clone)]
enum Import {
    /// `_self`: its macros are called by name.
    Own,
    /// Another file.
    File,
}

/// What `import` and `from` made available, until the end of the block.
#[derive(Debug, Default)]
struct Scope {
    files: BTreeMap<String, Import>,
    /// The name each macro is called by in the output.
    macros: BTreeMap<String, (Import, String)>,
}

/// What was written last, which matters for line ends and braces.
#[derive(Debug, Default, PartialEq)]
enum Last {
    #[default]
    Other,
    Text,
    /// `%}` or `#}`, which would take the next line end.
    Close,
    /// As above, but more tags could still be added.
    Slot,
}

#[derive(Default)]
struct Emitter {
    out: Vec<String>,
    last: Last,
    /// Twig drops the line end after the tag being written.
    newline: bool,
    open: Vec<Open>,
    scopes: Vec<Scope>,
    /// The file has an `extends` tag.
    child: bool,
    /// The `extends` tag has been written, and has no fixed name.
    extended: bool,
    dynamic_parent: bool,
    pages_is_bound: bool,
    loops: usize,
    blocks: BTreeSet<String>,
    /// The file's own macros so far, and those called too early.
    macros: BTreeSet<String>,
    imported_macros: BTreeSet<String>,
    early_calls: BTreeMap<String, usize>,
    /// Names which hold a macro, and which hold a variable.
    macro_names: BTreeMap<String, usize>,
    variables: BTreeMap<String, usize>,
}

/// Text, comments and the outside of tags.
impl Emitter {
    fn piece(&mut self, piece: &Piece) -> Result<(), Fail> {
        match piece {
            Piece::Text(text, at) => self.text(text, *at),
            Piece::Comment {
                lead,
                body,
                tail,
                newline,
            } => {
                // `+` and `-` mean something here, but not in Twig.
                let is_sign = |c: char| matches!(c, '+' | '-');
                let left = if body.starts_with(is_sign) { " " } else { "" };
                let right = if body.ends_with(is_sign) { " " } else { "" };
                let (lead, tail) = (lines(*lead), lines(*tail));
                self.push_tag(format!("{{#{lead}{left}{body}{right}{tail}#}}"));
                self.end_tag(*newline);
                Ok(())
            }
            Piece::Raw {
                lead,
                open,
                body,
                close,
                tail,
            } => {
                self.raw(lead + open, body, close + tail);
                Ok(())
            }
            Piece::Tag(tag) if tag.print => self.print_tag(tag),
            Piece::Tag(tag) => self.block_tag(tag),
        }
    }

    /// Whether the output here is the child's own, outside all blocks. Twig
    /// allows only blank text there.
    fn is_between_blocks(&self) -> bool {
        let captures = |open: &Open| {
            matches!(
                open.block,
                Block::Named(_) | Block::Set(..) | Block::Macro(_) | Block::Filter { .. }
            )
        };
        self.child && !self.open.iter().any(captures)
    }

    fn text(&mut self, text: &str, at: usize) -> Result<(), Fail> {
        if self.is_between_blocks() {
            let content = text.strip_prefix('\u{feff}').unwrap_or(text);
            let first = content.find(|c: char| !(c.is_ascii() && is_space(c as u8)));
            if let Some(first) = first {
                let at = at + (text.len() - content.len()) + first;
                return Err(outside_blocks(at));
            }
            if !self.extended {
                // It would be printed before the parent.
                self.dropped(content.matches('\n').count());
                return Ok(());
            }
        }
        self.plain_text(text);
        Ok(())
    }

    fn plain_text(&mut self, text: &str) {
        if text.starts_with('\n') {
            self.keep_newline();
        }
        if self.last == Last::Text && text.starts_with(['{', '%', '#']) {
            self.guard_brace();
        }
        self.out.push(text.into());
        self.last = Last::Text;
    }

    /// minijinja drops a line end after `%}`. Where Twig doesn't, a `+` keeps
    /// it.
    fn keep_newline(&mut self) {
        match self.last {
            Last::Close => {
                if let Some(last) = self.out.last_mut() {
                    last.insert(last.len() - 2, '+');
                }
            }
            Last::Slot => self.out.push("{# +#}".into()),
            Last::Other | Last::Text => {}
        }
    }

    /// Text which ends in `{` would join with a tag straight after it. That
    /// happens where whitespace between the two was dropped.
    fn guard_brace(&mut self) {
        if self.last == Last::Text
            && let Some(last) = self.out.last_mut()
            && last.ends_with('{')
        {
            last.pop();
            last.push_str("{{ '{' }}");
        }
    }

    /// Adds one or more whole tags.
    fn push_tag(&mut self, tag: impl Into<String>) {
        self.guard_brace();
        self.out.push(tag.into());
        self.last = Last::Close;
    }

    /// A place to add tags later.
    fn slot(&mut self) -> usize {
        self.guard_brace();
        self.out.push(String::new());
        self.last = Last::Slot;
        self.out.len() - 1
    }

    /// Adds the line end which Twig drops, and minijinja too.
    fn end_tag(&mut self, newline: bool) {
        if newline {
            // After a `}}` minijinja would keep it, so it goes before.
            self.out.push("\n".into());
            self.last = Last::Other;
        }
    }

    /// Stands for a tag which has no output, but line ends to keep.
    fn dropped(&mut self, line_ends: usize) {
        if line_ends > 0 {
            self.push_tag(format!("{{#{}#}}", lines(line_ends)));
        }
    }

    fn raw(&mut self, before: usize, body: &str, after: usize) {
        let plus = |text: &str| if text.starts_with('\n') { " +" } else { " " };
        self.push_tag(format!("{{% raw{}{}%}}", lines(before), plus(body)));
        let mut from = 0;
        for (i, _) in body.match_indices("{%") {
            let inside = body[i + 2..].trim_start_matches(['-', '+']);
            let end = inside.trim_start().strip_prefix("endraw");
            let end = end.map(|rest| rest.trim_start().trim_start_matches(['-', '+']));
            if end.is_some_and(|rest| rest.starts_with("%}")) {
                // Only `verbatim` can hold this. It would end the block here.
                self.out.push(body[from..i].into());
                from = i + 2;
                let plus = plus(&body[from..]);
                let split = format!("{{% endraw %}}{{{{ '{{%' }}}}{{% raw{plus}%}}");
                self.out.push(split);
            }
        }
        self.out.push(body[from..].into());
        self.push_tag(format!("{{%{} endraw %}}", lines(after)));
    }

    fn write(&mut self, tag: &Tag, body: &str) {
        self.newline = tag.newline;
        let (lead, tail) = (lines(tag.lead), lines(tag.inner + tag.tail));
        self.push_tag(format!("{{%{lead} {body} {tail}%}}"));
    }

    fn write_print(&mut self, tag: &Tag, body: &str) {
        let after = tag.inner + tag.tail + usize::from(tag.newline);
        let (lead, tail) = (lines(tag.lead), lines(after));
        self.push_tag(format!("{{{{{lead} {body} {tail}}}}}"));
        self.last = Last::Other;
    }

    fn drop_tag(&mut self, tag: &Tag) {
        let line_ends = tag.lead + tag.inner + tag.tail;
        self.dropped(line_ends + usize::from(tag.newline));
    }

    fn finish(self) -> Result<String, Fail> {
        // The plan wants a lone `for` tag translated. minijinja refuses it.
        if let Some(open) = self.open.last()
            && !matches!(open.block, Block::For(_))
        {
            let end = open.block.end();
            return Err(Fail::new(
                open.at,
                "this tag is never closed",
                format!("add `{{% {end} %}}` where it ends"),
            ));
        }
        for (name, at) in &self.macro_names {
            if let Some(variable) = self.variables.get(name) {
                return Err(same_name(name, *variable.max(at)));
            }
        }
        Ok(self.out.concat())
    }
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

fn lines(count: usize) -> String {
    "\n".repeat(count)
}

fn outside_blocks(at: usize) -> Fail {
    Fail::new(
        at,
        "a template which extends another can't print outside a block",
        "move this into a `{% block %}`",
    )
}

fn two_macros(name: &str, at: usize) -> Fail {
    let hint = "each macro needs its own name; `as` can rename an import";
    Fail::new(at, format!("a second macro `{name}`"), hint)
}

fn same_name(name: &str, at: usize) -> Fail {
    Fail::new(
        at,
        format!("`{name}` is both a variable and a macro or function"),
        "give one of them another name",
    )
}

/// Tags.
impl Emitter {
    fn print_tag(&mut self, tag: &Tag) -> Result<(), Fail> {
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

    fn block_tag(&mut self, tag: &Tag) -> Result<(), Fail> {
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

    fn push(&mut self, tag: &Tag, block: Block) -> Result<(), Fail> {
        if self.open.len() >= MAX_OPEN {
            let hint = "move some of it to another file, and include that";
            return Err(Fail::new(tag.start, "too many tags are open here", hint));
        }
        let at = tag.start;
        self.open.push(Open { block, at });
        Ok(())
    }

    /// How deep minijinja's parser is inside the open tags.
    fn open_depth(&self) -> usize {
        let depth = |open: &Open| match &open.block {
            Block::Autoescape(_) => 0,
            Block::Filter { .. } | Block::For(_) => 2,
            _ => 1,
        };
        self.open.iter().map(depth).sum()
    }

    /// Refuses what minijinja would find too deep, with a better error.
    fn check_depth(&self, out: &Out, at: usize) -> Result<(), Fail> {
        let (mut depth, mut deepest) = (0_usize, 0);
        let mut chars = out.text.chars();
        while let Some(c) = chars.next() {
            match c {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth = depth.saturating_sub(1),
                '\'' => {
                    while let Some(c) = chars.next() {
                        match c {
                            '\\' => {
                                chars.next();
                            }
                            '\'' => break,
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
            deepest = deepest.max(depth);
        }
        if 2 * deepest + self.open_depth() + 6 > MAX_DEPTH {
            let hint = "split it up with `{% set %}`";
            return Err(Fail::new(at, "this expression is nested too deeply", hint));
        }
        Ok(())
    }

    fn start_if(&mut self, tag: &Tag, p: &mut Parser) -> Result<(), Fail> {
        let test = self.condition(p)?;
        self.write(tag, &format!("if {test}"));
        let (elseifs, has_else) = (0, false);
        self.push(tag, Block::If { elseifs, has_else })
    }

    fn condition(&mut self, p: &mut Parser) -> Result<String, Fail> {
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
            Some(Block::For(Loop { part, .. })) if *part != LoopPart::Else => {
                *part = LoopPart::Else;
                self.write(tag, "else");
                // Twig forgets what is set here, as in the loop itself.
                self.push_tag("{% with %}");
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

    fn start_for(&mut self, tag: &Tag, p: &mut Parser) -> Result<(), Fail> {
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

    fn end_for(&mut self, tag: &Tag, this: Loop) -> Result<(), Fail> {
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

    /// Checks a variable which gets a value here, and notes its name.
    fn bind(&mut self, name: &str, at: usize) -> Result<(), Fail> {
        check_target(name, at)?;
        self.note_variable(name, at);
        Ok(())
    }

    fn note_variable(&mut self, name: &str, at: usize) {
        match self.macro_mut() {
            Some(this) => {
                this.names.insert(name.into());
            }
            None => {
                self.variables.entry(name.into()).or_insert(at);
            }
        }
    }

    /// The macro this is in. It can only be the outermost tag.
    fn macro_mut(&mut self) -> Option<&mut Macro> {
        match self.open.first_mut().map(|open| &mut open.block) {
            Some(Block::Macro(this)) => Some(this),
            _ => None,
        }
    }

    /// Notes that a macro reads this name from around it.
    fn reads_outside(&mut self, name: &str) {
        if let Some(this) = self.macro_mut()
            && !this.parameters.iter().any(|p| p == name)
        {
            this.outside.insert(name.into());
        }
    }

    /// Passes a variable's new value on to the next round of the loop.
    fn carry(&mut self, name: &str) {
        for open in self.open.iter_mut().rev() {
            match &mut open.block {
                Block::For(this) => {
                    if this.part != LoopPart::Else && this.targets.iter().any(|t| t == name) {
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
            self.bind(name, *at)?;
        }
        let names: Vec<_> = targets.iter().map(|t| t.0.as_str()).collect();
        let (names, values) = (names.join(", "), values.join(", "));
        self.write(tag, &format!("set {names} = {values}"));
        for (name, _) in &targets {
            self.carry(name);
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
        if self.macro_mut().is_some() {
            let hint = "move it out of the macro";
            return Err(Fail::new(tag.start, "a block in a macro", hint));
        }
        if !self.blocks.insert(name.clone()) {
            let hint = "each block needs its own name";
            return Err(Fail::new(at, format!("a second block `{name}`"), hint));
        }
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
        const RULE: Rule = super::rule(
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
        let file = file.text;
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
        let (names, values) = match with {
            Some(with) => self.bindings(with)?,
            None => (Vec::new(), Vec::new()),
        };
        if self.macro_mut().is_some() {
            self.include_in_macro(tag, &file, names, values, ignore);
            return Ok(());
        }
        // The `with` also keeps what the file sets out of this one.
        let bindings = with_bindings(&names, &values);
        self.write(tag, format!("with {bindings}").trim_end());
        let ignore = if ignore { " ignore missing" } else { "" };
        self.push_tag(format!("{{% include {file}{ignore} %}}{{% endwith %}}"));
        Ok(())
    }

    /// minijinja would show the file all of the template's variables, and not
    /// only the macro's.
    fn include_in_macro(
        &mut self,
        tag: &Tag,
        file: &str,
        names: Vec<String>,
        values: Vec<String>,
        ignore: bool,
    ) {
        let lead = lines(tag.lead);
        self.push_tag(format!("{{{{{lead} twig_include({file}, {{"));
        self.out.push(String::new());
        let slot = self.out.len() - 1;
        let mut listed = String::new();
        for (name, value) in names.iter().zip(values) {
            listed += &format!("'{name}': {value}, ");
        }
        if self
            .open
            .iter()
            .any(|open| matches!(open.block, Block::For(_)))
        {
            listed += "'loop': loop";
        }
        let tail = lines(tag.inner + tag.tail + usize::from(tag.newline));
        self.out.push(format!("{listed}}}, {ignore}) {tail}}}}}"));
        self.last = Last::Other;
        if let Some(this) = self.macro_mut() {
            this.includes.push((slot, names));
        }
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
            let found = self.bindings(&map)?;
            for name in &found.0 {
                self.note_variable(name, map.at);
            }
            found
        };
        let bindings = with_bindings(&names, &values);
        self.write(tag, format!("with {bindings}").trim_end());
        self.push(tag, Block::With(names))
    }

    fn start_macro(&mut self, tag: &Tag, p: &mut Parser) -> Result<(), Fail> {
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

    fn end_macro(&mut self, this: Macro) -> Result<(), Fail> {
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

    fn import(&mut self, tag: &Tag, p: &mut Parser) -> Result<(), Fail> {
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

    fn import_macros(&mut self, tag: &Tag, p: &mut Parser) -> Result<(), Fail> {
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

    /// `filter`, `apply` and `spaceless`.
    fn start_filter(&mut self, tag: &Tag, p: &mut Parser, name: &str) -> Result<(), Fail> {
        if self.is_between_blocks() {
            return Err(outside_blocks(tag.start));
        }
        // Each filter, with whether Twig counts what goes in as safe.
        let mut chain = Vec::new();
        let mut safe = name != "apply";
        if name == "spaceless" {
            chain.push("spaceless".to_string());
        } else {
            loop {
                let nothing = Expr::empty(p.at());
                let filter = p.filter(nothing)?;
                let Kind::Filter { name, args, .. } = &filter.kind else {
                    return Err(p.unexpected("a filter"));
                };
                let rule = filter_rule(name, filter.at)?;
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
        let end = match name {
            "filter" => "endfilter",
            "apply" => "endapply",
            _ => "endspaceless",
        };
        let (scoped, sets) = (name == "filter", false);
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
                self.bind(&name, at)?;
                self.carry(&name);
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
                self.end_macro(this)?;
                self.write(tag, "endmacro");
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

    /// The name which can follow `endblock`.
    fn end_name(&self, p: &mut Parser, name: &str) -> Result<(), Fail> {
        if p.is_done() || p.eat_word(name) {
            return Ok(());
        }
        Err(p.unexpected(&format!("`{name}`")))
    }
}

/// Expressions.
impl Emitter {
    fn escape(&self) -> Escape {
        let found = self.open.iter().rev().find_map(|open| match open.block {
            Block::Autoescape(escape) => Some(escape),
            _ => None,
        });
        found.unwrap_or(Escape::Default)
    }

    /// An expression in `{{ }}`. Twig decides from the source what it escapes:
    /// not constants, nor what a filter such as `raw` gives.
    fn print(&mut self, expr: &Expr) -> Result<Out, Fail> {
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
            Kind::Filter { name, .. } => FILTERS.iter().any(|f| f.name == *name && f.safe),
            Kind::Call { name, .. } if name == "include" => true,
            _ => self.is_ready(expr),
        }
    }

    /// An expression for its value.
    fn expr(&mut self, expr: &Expr) -> Result<Out, Fail> {
        let out = match &expr.kind {
            Kind::Null => atom("none"),
            Kind::Bool(value) => atom(value.to_string()),
            Kind::Int(number) => number_out(number.to_string()),
            Kind::Float(number) => number_out(format!("{number:?}")),
            Kind::Str(text) => atom(quote(text)),
            Kind::Name(name) => atom(self.name(name, expr.at)?),
            Kind::Attr { node, key, args } => self.attribute(node, key, args.as_ref())?,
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
                let items = items.iter().map(|i| Ok(self.expr(i)?.text));
                let items: Result<Vec<_>, Fail> = items.collect();
                atom(format!("[{}]", items?.join(", ")))
            }
            Kind::Map(items) => {
                let mut parts = Vec::new();
                for (key, value) in items {
                    let key = self.key(key)?;
                    parts.push(format!("{key}: {}", self.expr(value)?.text));
                }
                atom(format!("{{{}}}", parts.join(", ")))
            }
        };
        if out.text.len() > MAX_EXPRESSION {
            let hint = "split it up with `{% set %}`";
            return Err(Fail::new(expr.at, "this expression is too large", hint));
        }
        Ok(out)
    }

    /// An expression as a condition. `and` and `or` give one of their sides
    /// here, not true or false as in Twig.
    fn truth(&mut self, expr: &Expr) -> Result<Out, Fail> {
        match &expr.kind {
            // minijinja takes this as true.
            Kind::Str(text) if text == "0" => Ok(atom("false")),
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
            Kind::Call { name, args } if name == "block" || name == "parent" => {
                self.block_call(name, args, expr.at)
            }
            _ => self.expr(expr),
        }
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
        let value = self.expr(test)?.at_least(FILTER);
        Ok(format!("{value} is defined and {value} is not none"))
    }

    /// A value which is null if there is none. In Twig a variable set to
    /// something missing is still defined.
    fn known(&mut self, expr: &Expr) -> Result<Out, Fail> {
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
        if self.files(name).is_some() {
            let hint = "only its macros can be used, such as `name.macro()`";
            return Err(Fail::new(at, format!("`{name}` is an import"), hint));
        }
        if name == "loop" {
            let hint = "use one of its values, such as `loop.index`";
            return Err(Fail::new(at, "`loop` on its own is not supported", hint));
        }
        check_variable(name, at)?;
        self.note_variable(name, at);
        let mut bound = false;
        for open in self.open.iter_mut().rev() {
            match &mut open.block {
                Block::For(this) => {
                    if this.part == LoopPart::Condition
                        && let Some(read) = &mut this.condition
                    {
                        read.insert(name.into());
                    }
                    bound |= this.part != LoopPart::Else && this.targets.iter().any(|t| t == name);
                }
                Block::With(names) => bound |= names.iter().any(|n| n == name),
                _ => {}
            }
        }
        if !bound {
            self.reads_outside(name);
        }
        Ok(name.into())
    }

    /// What an `import` made, if it can be seen here.
    fn files(&self, name: &str) -> Option<&Import> {
        self.visible_scopes()
            .find_map(|scope| scope.files.get(name))
    }

    /// What a macro from a `from` tag is called.
    fn imported(&self, name: &str) -> Option<&(Import, String)> {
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

    fn is_import(&self, node: &Expr) -> bool {
        is_self(node) || matches!(&node.kind, Kind::Name(name) if self.files(name).is_some())
    }

    fn attribute(&mut self, node: &Expr, key: &Expr, args: Option<&Args>) -> Result<Out, Fail> {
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
        let key = match (&key.kind, array_key(key)) {
            (_, Some(whole)) => whole.to_string(),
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
        Ok(atom(format!("twig_get({node}, {key})")))
    }

    fn loop_value(&mut self, key: &Expr) -> Result<Out, Fail> {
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

    fn macro_call(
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
    fn own_macro(&mut self, name: &str, args: Option<&Args>, at: usize) -> Result<Out, Fail> {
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

    fn macro_arguments(&mut self, args: Option<&Args>) -> Result<String, Fail> {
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

    fn filter(&mut self, node: &Expr, name: &str, args: &Args, at: usize) -> Result<Out, Fail> {
        let rule = filter_rule(name, at)?;
        let call = self.filter_call(rule, args, at)?;
        let mut out = match &node.kind {
            // These give text which is marked as safe. That mustn't get out,
            // but does no harm where only the text is read.
            Kind::Call { name, args }
                if rule.text && matches!(name.as_str(), "block" | "parent") =>
            {
                self.block_call(name, args, node.at)?
            }
            _ => self.expr(node)?,
        };
        if rule.name == "raw" {
            // It only matters in `{{ }}`.
            return Ok(out);
        }
        if rule.name == "nl2br" && !self.is_safe(node) {
            out = filtered(out, "twig_escape")?;
        }
        filtered(out, &call)
    }

    /// A filter's name and arguments.
    fn filter_call(&mut self, rule: &Rule, args: &Args, at: usize) -> Result<String, Fail> {
        let args = match_arguments(rule, args, at)?;
        if rule.output == "escape" {
            if let Some((_, how)) = args.first()
                && !matches!(&how.kind, Kind::Str(how) if how == "html")
            {
                let hint = "only `html` works";
                let msg = "this kind of escaping is not supported";
                return Err(Fail::new(how.at, msg, hint));
            }
            return Ok(rule.output.into());
        }
        if args.is_empty() {
            return Ok(rule.output.into());
        }
        Ok(format!("{}({})", rule.output, self.arguments(rule, &args)?))
    }

    fn arguments(&mut self, rule: &Rule, args: &[(Option<usize>, &Expr)]) -> Result<String, Fail> {
        let mut parts = Vec::new();
        for (index, value) in args {
            let value = self.expr(value)?.text;
            parts.push(match index {
                Some(index) => format!("{}={value}", rule.params[*index]),
                None => value,
            });
        }
        Ok(parts.join(", "))
    }

    fn call(&mut self, name: &str, args: &Args, at: usize) -> Result<Out, Fail> {
        match self.imported(name).cloned() {
            Some((Import::Own, target)) => return self.own_macro(&target, Some(args), at),
            Some((Import::File, target)) => {
                if let Some(this) = self.macro_mut() {
                    this.calls.entry(target.clone()).or_insert(at);
                }
                let args = self.macro_arguments(Some(args))?;
                return Ok(atom(format!("{target}({args})")));
            }
            None => {}
        }
        if matches!(name, "block" | "parent" | "include") {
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
            return self.attribute(node, key, None);
        }
        let Some(rule) = FUNCTIONS.iter().find(|f| f.name == name) else {
            return Err(unknown_function(name, at));
        };
        let args = match_arguments(rule, args, at)?;
        if let Some(this) = self.macro_mut() {
            this.calls.entry(name.into()).or_insert(at);
        }
        let args = self.arguments(rule, &args)?;
        Ok(atom(format!("{}({args})", rule.output)))
    }

    /// `block('name')` and `parent()`.
    fn block_call(&mut self, name: &str, args: &Args, at: usize) -> Result<Out, Fail> {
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
            ] if is_identifier(block) => Ok(atom(format!("self.{block}()"))),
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
            "and" | "or" => {
                let truth = self.truth(expr)?;
                if gives_boolean(left) && gives_boolean(right) {
                    return Ok(truth);
                }
                return Ok(atom(format!("(true if {} else false)", truth.text)));
            }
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
        let small = self.is_small(left) && self.is_small(right);
        let (a, b) = (self.expr(left)?, self.expr(right)?);
        let native = |level: Level, next: Level| Out {
            text: format!(
                "{} {op} {}",
                a.clone().at_least(level),
                b.clone().at_least(next)
            ),
            level,
        };
        Ok(match op {
            "==" | "!=" | "<" | ">" | "<=" | ">=" if small => native(COMPARE, ADD),
            "+" if small => native(ADD, MOD),
            "%" if small && !matches!(right.kind, Kind::Int(0)) && whole(right).is_some() => {
                native(MOD, SIGN)
            }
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

    /// Whether it is surely a small whole number which isn't negative. For
    /// those, minijinja counts and compares as PHP does.
    fn is_small(&self, expr: &Expr) -> bool {
        match &expr.kind {
            Kind::Int(number) => (0..=1_000_000).contains(number),
            Kind::Attr {
                node,
                key,
                args: None,
            } => {
                let is_loop = matches!(&node.kind, Kind::Name(name) if name == "loop");
                let counts = ["index", "index0", "revindex", "revindex0", "length"];
                let is_count = matches!(&key.kind, Kind::Str(k) if counts.contains(&k.as_str()));
                let blocks = self.open.iter().rev().map(|open| &open.block);
                let mut around = blocks.take_while(|b| !matches!(b, Block::Named(_)));
                is_loop && is_count && around.any(|b| matches!(b, Block::For(_)))
            }
            Kind::Binary { op, left, right } => {
                matches!(*op, "+" | "%")
                    && self.is_small(left)
                    && self.is_small(right)
                    && (*op == "+" || whole(right).is_some_and(|n| n != 0))
            }
            _ => false,
        }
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

fn whole(expr: &Expr) -> Option<i64> {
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

fn is_self(expr: &Expr) -> bool {
    matches!(&expr.kind, Kind::Name(name) if name == "_self")
}

fn is_identifier(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Refuses names which can't be a variable here.
fn check_variable(name: &str, at: usize) -> Result<(), Fail> {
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
fn check_target(name: &str, at: usize) -> Result<(), Fail> {
    let hint = "give it another name";
    match name {
        "loop" => Err(Fail::new(at, "`loop` belongs to the `for` tag", hint)),
        // A `for` treats these as pages, also in files which this one includes.
        "pages" => Err(Fail::new(at, "`pages` always holds Pico's pages", hint)),
        _ => check_variable(name, at),
    }
}

fn quote(text: &str) -> String {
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

fn filter_rule(name: &str, at: usize) -> Result<&'static Rule, Fail> {
    if let Some(rule) = FILTERS.iter().find(|f| f.name == name) {
        return Ok(rule);
    }
    let hint = match name {
        "format" => "join the parts with `~`".into(),
        "filter" | "reduce" => "use a `for` loop".into(),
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

fn unknown_function(name: &str, at: usize) -> Fail {
    let hint = match name {
        "source" | "constant" | "template_from_string" => "there is nothing like it here".into(),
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

fn unknown_tag(name: &str, at: usize) -> Fail {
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
fn match_arguments<'a>(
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
