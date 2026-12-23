//! Writes the template out again as minijinja source.
//!
//! This follows the tags with a stack, in one pass. A few lines can only be
//! written once a later tag is known, so the output is kept in pieces. Where a
//! later tag changes more than that, there is a second pass: see [`Plan`].

mod loops;
mod macros;
mod names;
mod tags;
mod values;

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use super::lexer::{Piece, Tag, Tok, Token, is_space};
use super::{Fail, LoopUse, OddLoop, Shown};
use tags::outside_blocks;
use values::ATOM;

/// How many tags can be open at once.
const MAX_OPEN: usize = 40;

/// How deep one expression can go, counted as minijinja does. Its own limit
/// is 150, for the open tags and the expression together.
const MAX_DEPTH: usize = 140;

/// Undefined, as a value.
const UNDEFINED: &str = "('' if false)";

/// What became of a template. The places are bytes of the source.
pub(super) struct Emitted {
    pub(super) source: String,
    pub(super) named: Vec<FileTag>,
    pub(super) loop_uses: Vec<(usize, LoopUse)>,
    pub(super) odd_loops: Vec<(usize, OddLoop, Shown)>,
    pub(super) odd_maps: Vec<usize>,
}

/// The template as minijinja source. `code` is what `pieces` were read from.
pub(super) fn emit(code: &str, pieces: &[Piece]) -> Result<Emitted, Fail> {
    let child = pieces
        .iter()
        .any(|piece| tag_name(piece) == Some("extends"));
    let pages_is_bound = pieces.iter().any(binds_pages);
    let mut hasher = DefaultHasher::new();
    code.hash(&mut hasher);
    let id = format!("{:016x}", hasher.finish());
    let mut plan = Plan::default();
    loop {
        let mut emitter = Emitter {
            child,
            pages_is_bound,
            id: id.clone(),
            plan: plan.clone(),
            scopes: vec![Scope::default()],
            ..Emitter::default()
        };
        emitter.declare_macros();
        for piece in pieces {
            emitter.piece(piece)?;
        }
        emitter.check_closed()?;
        let next = emitter.next_plan();
        if next == plan {
            emitter.odd_loops.sort_by_key(|(at, kind, _)| (*at, *kind));
            return Ok(Emitted {
                source: emitter.out.concat(),
                named: emitter.named,
                loop_uses: emitter.loop_uses,
                odd_loops: emitter.odd_loops,
                odd_maps: emitter.odd_maps,
            });
        }
        // It only ever grows, and one pass finds all there is.
        plan = next;
    }
}

/// What has to be known before the first tag is written, but shows only later.
/// The first pass has an empty one.
#[derive(Debug, Default, Clone, PartialEq)]
struct Plan {
    /// The file's own macros, if they have to be there before the first tag.
    early_macros: Option<Vec<String>>,
    /// Macros which the file calls with `_self` but doesn't have.
    missing_macros: BTreeSet<String>,
    /// The loops which check their condition in each round. See [`Loop`].
    checked_loops: BTreeSet<usize>,
}

/// The files which one tag or `source()` names in the source, not with a
/// variable.
#[derive(Debug)]
pub(super) struct FileTag {
    pub(super) at: usize,
    pub(super) files: Vec<String>,
    /// Whether the page fails if none of them is there.
    pub(super) is_needed: bool,
    /// Whether it wants their text, and not a template.
    pub(super) is_text: bool,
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
///
/// minijinja goes through all conditions before the first round. If a condition
/// reads what the loop sets, it has to be an `if` in the loop, and the rounds
/// are counted in the namespace. That is a checked loop.
#[derive(Debug)]
struct Loop {
    id: usize,
    targets: Vec<String>,
    /// Where in the output to add what goes before the loop, and at the start
    /// of each round.
    before: usize,
    start: usize,
    /// The variables of the output, each with the name in the source which it
    /// goes with.
    assigned: BTreeMap<String, String>,
    part: LoopPart,
    /// The variables which the condition reads.
    condition: Option<BTreeSet<String>>,
    is_checked: bool,
    /// Whether Twig makes the variable `loop`. It only does so for a loop where
    /// it finds a use of that. Without it, there still is that of a loop around
    /// this one, if that has one.
    has_loop: bool,
    /// The places with `parent()`, and whether that is in the `else`.
    parents: Vec<(usize, bool)>,
    /// Where the list of an inner loop reads `loop`. Twig takes that for a use
    /// of the inner one.
    in_lists: Vec<usize>,
}

impl Loop {
    /// The name of its namespace.
    fn store(&self) -> String {
        format!("twig_loop{}", self.id)
    }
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
    name: String,
    parameters: Vec<String>,
    start: usize,
    /// Variables which it reads and which aren't its arguments.
    outside: BTreeSet<String>,
}

/// An arrow function that is being written. Its body can't see the variables
/// of the template, so it gets those which it reads.
#[derive(Debug)]
struct Arrow {
    params: Vec<String>,
    captured: BTreeSet<String>,
}

/// What `import` and `from` made available, until the end of the block.
#[derive(Debug, Default)]
struct Scope {
    /// The names of `import` tags, with whether no `set` tag had the same name.
    files: BTreeMap<String, bool>,
    /// The variable in the output with the file of each macro, and its name
    /// there.
    macros: BTreeMap<String, (String, String)>,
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
    /// Stands for the file in names which no other file may have.
    id: String,
    plan: Plan,
    /// The file's own macros so far, in order, and those which were called
    /// before. Their names are in lower case, as PHP ignores it.
    macros: Vec<String>,
    early_calls: BTreeSet<String>,
    /// Whether the file imports `_self`.
    imports_self: bool,
    /// How many `from` tags there were.
    froms: usize,
    /// The loops which turned out to need [`Plan::checked_loops`].
    checked_loops: BTreeSet<usize>,
    arrows: Vec<Arrow>,
    named: Vec<FileTag>,
    /// Whether the list of a `for` tag reads `loop`, while that is written.
    in_list: Option<bool>,
    loop_uses: Vec<(usize, LoopUse)>,
    odd_loops: Vec<(usize, OddLoop, Shown)>,
    odd_maps: Vec<usize>,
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

    fn check_closed(&self) -> Result<(), Fail> {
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
        Ok(())
    }

    fn next_plan(&self) -> Plan {
        let is_own = |name: &String| self.macros.contains(name);
        let (early, missing): (BTreeSet<_>, BTreeSet<_>) =
            self.early_calls.iter().cloned().partition(is_own);
        // A parent's macros would replace those of the same name.
        let needs_early = self.child && !self.macros.is_empty() || !early.is_empty();
        Plan {
            early_macros: (needs_early || self.imports_self).then(|| self.macros.clone()),
            missing_macros: missing,
            checked_loops: self
                .plan
                .checked_loops
                .union(&self.checked_loops)
                .copied()
                .collect(),
        }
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
            Block::Filter { .. } => 2,
            Block::For(this) => 2 + usize::from(this.is_checked),
            // With the `if` and the block around an early one.
            Block::Macro(_) => 3,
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
}

fn lines(count: usize) -> String {
    "\n".repeat(count)
}
