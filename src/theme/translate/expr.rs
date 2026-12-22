//! Reads Twig 1.x expressions into a tree.

use super::Fail;
use super::lexer::{Tok, Token};

/// How deep brackets and other nested parts can go.
const MAX_NESTING: usize = 40;
/// How tall the tree can get. `a + b + c` is one step for each sign.
const MAX_HEIGHT: usize = 100;

#[derive(Debug, Clone)]
pub(super) struct Expr {
    pub kind: Kind,
    pub at: usize,
    height: usize,
}

impl Expr {
    /// Stands for the text which a `filter` tag works on.
    pub fn empty(at: usize) -> Self {
        let kind = Kind::Null;
        Expr {
            kind,
            at,
            height: 1,
        }
    }
}

/// Arguments, some of them with a name.
pub(super) type Args = Vec<(Option<String>, Expr)>;

#[derive(Debug, Clone)]
pub(super) enum Kind {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Name(String),
    /// `node.key` or `node[key]`. With arguments it is `node.key(…)`.
    Attr {
        node: Box<Expr>,
        key: Box<Expr>,
        args: Option<Args>,
        in_brackets: bool,
    },
    Filter {
        node: Box<Expr>,
        name: String,
        args: Args,
    },
    Call {
        name: String,
        args: Args,
    },
    Not(Box<Expr>),
    /// `-x` when true, `+x` when false.
    Sign(bool, Box<Expr>),
    Binary {
        op: &'static str,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Test {
        node: Box<Expr>,
        name: &'static str,
        args: Args,
    },
    /// `test ? yes : no`. With no `yes` it is `test ?: no`.
    If {
        test: Box<Expr>,
        yes: Option<Box<Expr>>,
        no: Box<Expr>,
    },
    List(Vec<Expr>),
    Map(Vec<(Expr, Expr)>),
    /// `(a, b) => body`, with where each name is. Only an argument of a filter
    /// can be one.
    Arrow {
        params: Vec<(String, usize)>,
        body: Box<Expr>,
    },
}

/// Twig 1.44's binary operators: name, precedence, right to left.
const BINARY: [(&str, u16, bool); 27] = [
    ("or", 10, false),
    ("and", 15, false),
    ("b-or", 16, false),
    ("b-xor", 17, false),
    ("b-and", 18, false),
    ("==", 20, false),
    ("!=", 20, false),
    ("<", 20, false),
    (">", 20, false),
    (">=", 20, false),
    ("<=", 20, false),
    ("not in", 20, false),
    ("in", 20, false),
    ("matches", 20, false),
    ("starts with", 20, false),
    ("ends with", 20, false),
    ("..", 25, false),
    ("+", 30, false),
    ("-", 30, false),
    ("~", 40, false),
    ("*", 60, false),
    ("/", 60, false),
    ("//", 60, false),
    ("%", 60, false),
    ("is", 100, false),
    ("is not", 100, false),
    ("**", 200, true),
];
/// `??` binds tighter than all of them, from right to left.
const COALESCE: u16 = 300;
const NOT: u16 = 50;
const SIGN: u16 = 500;

/// Twig's tests: the name, whether it needs an argument in every form, and
/// the name used from here on.
const TESTS: [(&str, bool, &str); 11] = [
    ("even", false, "even"),
    ("odd", false, "odd"),
    ("defined", false, "defined"),
    ("sameas", false, "same_as"),
    ("same as", true, "same_as"),
    ("none", false, "none"),
    ("null", false, "none"),
    ("divisibleby", false, "divisible_by"),
    ("divisible by", true, "divisible_by"),
    ("empty", false, "empty"),
    ("iterable", false, "iterable"),
];

/// Reads the tokens of one tag.
pub(super) struct Parser<'a> {
    tokens: &'a [Token],
    next: usize,
    /// Where the tag's content ends, for errors there.
    end: usize,
    nesting: usize,
}

impl<'a> Parser<'a> {
    pub fn new(tokens: &'a [Token], end: usize) -> Self {
        Parser {
            tokens,
            next: 0,
            end,
            nesting: 0,
        }
    }

    pub fn peek(&self) -> Option<&'a Tok> {
        self.tokens.get(self.next).map(|t| &t.kind)
    }

    /// Where the next token is.
    pub fn at(&self) -> usize {
        self.tokens.get(self.next).map_or(self.end, |t| t.at)
    }

    pub fn is_done(&self) -> bool {
        self.next == self.tokens.len()
    }

    fn eat(&mut self, wanted: &Tok) -> bool {
        let found = self.peek() == Some(wanted);
        self.next += usize::from(found);
        found
    }

    pub fn eat_punct(&mut self, wanted: char) -> bool {
        self.eat(&Tok::Punct(wanted))
    }

    pub fn eat_op(&mut self, wanted: &'static str) -> bool {
        self.eat(&Tok::Op(wanted))
    }

    /// Eats a word such as `only`, which isn't an operator.
    pub fn eat_word(&mut self, wanted: &str) -> bool {
        let found = matches!(self.peek(), Some(Tok::Name(name)) if name == wanted);
        self.next += usize::from(found);
        found
    }

    pub fn unexpected(&self, wanted: &str) -> Fail {
        let found = match self.peek() {
            None => "the tag ends too early".to_string(),
            Some(token) => format!("unexpected {}", describe(token)),
        };
        Fail::new(self.at(), found, format!("Twig expects {wanted} here"))
    }

    fn expect_punct(&mut self, wanted: char) -> Result<(), Fail> {
        if self.eat_punct(wanted) {
            return Ok(());
        }
        Err(self.unexpected(&format!("`{wanted}`")))
    }

    pub fn expect_done(&self) -> Result<(), Fail> {
        if self.is_done() {
            return Ok(());
        }
        Err(self.unexpected("the end of the tag"))
    }

    pub fn expect_name(&mut self) -> Result<(String, usize), Fail> {
        let at = self.at();
        if let Some(Tok::Name(name)) = self.peek() {
            self.next += 1;
            return Ok((name.clone(), at));
        }
        Err(self.unexpected("a name"))
    }

    /// The variables which `set` or `for` fills.
    pub fn targets(&mut self) -> Result<Vec<(String, usize)>, Fail> {
        let mut targets = Vec::new();
        loop {
            let at = self.at();
            targets.push(match self.peek() {
                // Here a word such as `is` is a variable.
                Some(Tok::Op(op)) if is_word(op) => {
                    self.next += 1;
                    (op.to_string(), at)
                }
                _ => self.expect_name()?,
            });
            if !self.eat_punct(',') {
                return Ok(targets);
            }
        }
    }

    pub fn expression(&mut self) -> Result<Expr, Fail> {
        self.climb(0)
    }

    fn climb(&mut self, least: u16) -> Result<Expr, Fail> {
        self.nesting += 1;
        if self.nesting > MAX_NESTING {
            return Err(too_deep(self.at()));
        }
        let expr = self.climb_inner(least);
        self.nesting -= 1;
        expr
    }

    fn climb_inner(&mut self, least: u16) -> Result<Expr, Fail> {
        let mut left = self.operand()?;
        while let Some(Tok::Op(op)) = self.peek() {
            let at = self.at();
            let found = BINARY.iter().find(|b| b.0 == *op);
            let (precedence, from_right) = match found {
                Some((_, precedence, from_right)) => (*precedence, *from_right),
                None if *op == "??" => (COALESCE, true),
                None => break,
            };
            if precedence < least {
                break;
            }
            self.next += 1;
            if matches!(*op, "is" | "is not") {
                left = self.test(left)?;
                if *op == "is not" {
                    left = node(Kind::Not(Box::new(left)), at)?;
                }
                continue;
            }
            let right = self.climb(precedence + u16::from(!from_right))?;
            let kind = Kind::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
            left = node(kind, at)?;
        }
        if least == 0 {
            return self.conditional(left);
        }
        Ok(left)
    }

    fn conditional(&mut self, mut expr: Expr) -> Result<Expr, Fail> {
        while self.peek() == Some(&Tok::Punct('?')) {
            let at = self.at();
            self.next += 1;
            let (yes, no) = if self.eat_punct(':') {
                (None, self.climb(0)?)
            } else {
                let yes = self.climb(0)?;
                let no = if self.eat_punct(':') {
                    self.climb(0)?
                } else {
                    node(Kind::Str(String::new()), at)?
                };
                (Some(Box::new(yes)), no)
            };
            let kind = Kind::If {
                test: Box::new(expr),
                yes,
                no: Box::new(no),
            };
            expr = node(kind, at)?;
        }
        Ok(expr)
    }

    fn operand(&mut self) -> Result<Expr, Fail> {
        let at = self.at();
        let expr = match self.peek() {
            Some(Tok::Op("not")) => {
                self.next += 1;
                node(Kind::Not(Box::new(self.climb(NOT)?)), at)?
            }
            Some(Tok::Op(sign @ ("-" | "+"))) => {
                self.next += 1;
                let inner = Box::new(self.climb(SIGN)?);
                node(Kind::Sign(*sign == "-", inner), at)?
            }
            Some(Tok::Punct('(')) => {
                self.next += 1;
                let inner = self.climb(0)?;
                self.expect_punct(')')?;
                inner
            }
            _ => return self.primary(),
        };
        self.postfix(expr)
    }

    /// A value with no operator before it, but for a sign.
    fn primary(&mut self) -> Result<Expr, Fail> {
        let at = self.at();
        let kind = match self.peek() {
            Some(Tok::Name(name)) => {
                self.next += 1;
                match name.as_str() {
                    "true" | "TRUE" => Kind::Bool(true),
                    "false" | "FALSE" => Kind::Bool(false),
                    "none" | "NONE" | "null" | "NULL" => Kind::Null,
                    _ if self.peek() == Some(&Tok::Punct('(')) => Kind::Call {
                        name: name.clone(),
                        args: self.arguments(false)?,
                    },
                    _ => Kind::Name(name.clone()),
                }
            }
            Some(Tok::Int(number)) => {
                self.next += 1;
                Kind::Int(*number)
            }
            Some(Tok::Float(number)) => {
                self.next += 1;
                Kind::Float(*number)
            }
            Some(Tok::Str(_) | Tok::InterpolationStart) => {
                let text = self.string()?;
                return self.postfix(text);
            }
            // Here a word such as `is` is a variable.
            Some(Tok::Op(op)) if is_word(op) => {
                self.next += 1;
                Kind::Name((*op).into())
            }
            Some(Tok::Op(sign @ ("-" | "+"))) => {
                self.next += 1;
                self.nesting += 1;
                if self.nesting > MAX_NESTING {
                    return Err(too_deep(at));
                }
                let inner = Box::new(self.primary()?);
                self.nesting -= 1;
                Kind::Sign(*sign == "-", inner)
            }
            Some(Tok::Punct('[')) => self.list()?,
            Some(Tok::Punct('{')) => self.map()?,
            _ => return Err(self.unexpected("a value")),
        };
        self.postfix(node(kind, at)?)
    }

    /// A string, with the parts in `#{ }` joined on.
    fn string(&mut self) -> Result<Expr, Fail> {
        let mut whole: Option<Expr> = None;
        let mut can_be_text = true;
        loop {
            let at = self.at();
            let part = match self.peek() {
                Some(Tok::Str(text)) if can_be_text => {
                    self.next += 1;
                    can_be_text = false;
                    node(Kind::Str(text.clone()), at)?
                }
                Some(Tok::InterpolationStart) => {
                    self.next += 1;
                    let part = self.climb(0)?;
                    if !self.eat(&Tok::InterpolationEnd) {
                        return Err(self.unexpected("`}`"));
                    }
                    can_be_text = true;
                    part
                }
                _ => break,
            };
            whole = Some(match whole {
                None => part,
                Some(left) => {
                    let (left, right) = (Box::new(left), Box::new(part));
                    let op = "~";
                    node(Kind::Binary { op, left, right }, at)?
                }
            });
        }
        whole.ok_or_else(|| self.unexpected("a string"))
    }

    fn list(&mut self) -> Result<Kind, Fail> {
        self.expect_punct('[')?;
        let mut items = Vec::new();
        while !self.eat_punct(']') {
            if !items.is_empty() {
                self.expect_punct(',')?;
                if self.eat_punct(']') {
                    break;
                }
            }
            items.push(self.climb(0)?);
        }
        Ok(Kind::List(items))
    }

    fn map(&mut self) -> Result<Kind, Fail> {
        self.expect_punct('{')?;
        let mut items = Vec::new();
        while !self.eat_punct('}') {
            if !items.is_empty() {
                self.expect_punct(',')?;
                if self.eat_punct('}') {
                    break;
                }
            }
            let at = self.at();
            let key = match self.peek() {
                Some(Tok::Name(name)) => {
                    self.next += 1;
                    let key = node(Kind::Str(name.clone()), at)?;
                    // `{a}` is short for `{a: a}`.
                    if matches!(self.peek(), Some(Tok::Punct(',' | '}'))) {
                        items.push((key, node(Kind::Name(name.clone()), at)?));
                        continue;
                    }
                    key
                }
                Some(Tok::Str(text)) => {
                    self.next += 1;
                    node(Kind::Str(text.clone()), at)?
                }
                Some(Tok::Int(number)) => {
                    self.next += 1;
                    node(Kind::Int(*number), at)?
                }
                Some(Tok::Float(number)) => {
                    self.next += 1;
                    node(Kind::Float(*number), at)?
                }
                Some(Tok::Punct('(')) => self.climb(0)?,
                _ => return Err(self.unexpected("a key: a name, a string or a number")),
            };
            self.expect_punct(':')?;
            items.push((key, self.climb(0)?));
        }
        Ok(Kind::Map(items))
    }

    fn postfix(&mut self, mut expr: Expr) -> Result<Expr, Fail> {
        loop {
            let at = self.at();
            if self.eat_punct('.') {
                expr = self.dot(expr)?;
            } else if self.eat_punct('[') {
                expr = self.subscript(expr, at)?;
            } else if self.eat_punct('|') {
                expr = self.filter(expr)?;
            } else {
                return Ok(expr);
            }
        }
    }

    fn dot(&mut self, expr: Expr) -> Result<Expr, Fail> {
        let at = self.at();
        let key = match self.peek() {
            Some(Tok::Name(name)) => Kind::Str(name.clone()),
            Some(Tok::Op(op)) if is_word(op) => Kind::Str((*op).into()),
            Some(Tok::Int(number)) => Kind::Int(*number),
            // Twig reads `a.1.2` as `a[1.2]`, and so as `a[1]`.
            Some(Tok::Float(_)) => {
                let hint = "use brackets, such as `a[1][2]`";
                return Err(Fail::new(at, "Twig reads this as one number", hint));
            }
            _ => return Err(self.unexpected("a name or a number")),
        };
        self.next += 1;
        let key = Box::new(node(key, at)?);
        let args = match self.peek() {
            Some(Tok::Punct('(')) => Some(self.arguments(false)?),
            _ => None,
        };
        let kind = Kind::Attr {
            node: Box::new(expr),
            key,
            args,
            in_brackets: false,
        };
        node(kind, at)
    }

    /// `[key]`, or `[start:length]`, which is the `slice` filter.
    fn subscript(&mut self, expr: Expr, at: usize) -> Result<Expr, Fail> {
        let expr = Box::new(expr);
        let start = if self.peek() == Some(&Tok::Punct(':')) {
            node(Kind::Int(0), at)?
        } else {
            self.climb(0)?
        };
        if !self.eat_punct(':') {
            self.expect_punct(']')?;
            let kind = Kind::Attr {
                node: expr,
                key: Box::new(start),
                args: None,
                in_brackets: true,
            };
            return node(kind, at);
        }
        let mut args = vec![(None, start)];
        if !self.eat_punct(']') {
            args.push((None, self.climb(0)?));
            self.expect_punct(']')?;
        }
        let kind = Kind::Filter {
            node: expr,
            name: "slice".into(),
            args,
        };
        node(kind, at)
    }

    /// The name and arguments after `|`, and in a `filter` tag.
    pub fn filter(&mut self, expr: Expr) -> Result<Expr, Fail> {
        let (name, at) = self.expect_name()?;
        let args = match self.peek() {
            Some(Tok::Punct('(')) => self.arguments(true)?,
            _ => Vec::new(),
        };
        let kind = Kind::Filter {
            node: Box::new(expr),
            name,
            args,
        };
        node(kind, at)
    }

    /// `allow_arrow` is for filters. Twig reads an arrow function nowhere else.
    fn arguments(&mut self, allow_arrow: bool) -> Result<Args, Fail> {
        self.expect_punct('(')?;
        let mut args: Args = Vec::new();
        while !self.eat_punct(')') {
            if !args.is_empty() {
                self.expect_punct(',')?;
                if self.eat_punct(')') {
                    break;
                }
            }
            let value = self.argument(allow_arrow)?;
            let at = self.at();
            if !self.eat_op("=") {
                args.push((None, value));
                continue;
            }
            let Kind::Name(name) = value.kind else {
                let hint = "write the argument's name before `=`";
                return Err(Fail::new(at, "unexpected `=`", hint));
            };
            args.push((Some(name), self.argument(allow_arrow)?));
        }
        Ok(args)
    }

    fn argument(&mut self, allow_arrow: bool) -> Result<Expr, Fail> {
        if allow_arrow && self.is_arrow() {
            return self.arrow();
        }
        let value = self.climb(0)?;
        if self.peek() == Some(&Tok::Arrow) {
            let hint = "only `filter`, `map` and `reduce` take an arrow function, such as \
                        `list|filter(v => v.title)`";
            return Err(Fail::new(self.at(), "unexpected `=>`", hint));
        }
        Ok(value)
    }

    /// Whether `name =>` or `(name, name) =>` comes next.
    fn is_arrow(&self) -> bool {
        let rest = &self.tokens[self.next..];
        let is = |at: usize, wanted: &Tok| rest.get(at).is_some_and(|t| t.kind == *wanted);
        if !is(0, &Tok::Punct('(')) {
            return is(1, &Tok::Arrow);
        }
        let mut at = 2;
        while is(at, &Tok::Punct(',')) {
            at += 2;
        }
        is(at, &Tok::Punct(')')) && is(at + 1, &Tok::Arrow)
    }

    fn arrow(&mut self) -> Result<Expr, Fail> {
        let at = self.at();
        let mut params = Vec::new();
        if self.eat_punct('(') {
            loop {
                params.push(self.expect_name()?);
                if !self.eat_punct(',') {
                    break;
                }
            }
            self.expect_punct(')')?;
        } else {
            params.push(self.expect_name()?);
        }
        if !self.eat(&Tok::Arrow) {
            return Err(self.unexpected("`=>`"));
        }
        let body = Box::new(self.climb(0)?);
        node(Kind::Arrow { params, body }, at)
    }

    fn test(&mut self, expr: Expr) -> Result<Expr, Fail> {
        let (word, at) = self.expect_name()?;
        let mut found = TESTS.iter().find(|t| t.0 == word);
        if found.is_none()
            && let Some(Tok::Name(second)) = self.peek()
        {
            let both = format!("{word} {second}");
            found = TESTS.iter().find(|t| t.0 == both);
            self.next += usize::from(found.is_some());
        }
        let Some((_, needs_argument, name)) = found else {
            return Err(unknown_test(&word, at));
        };
        let args = if self.peek() == Some(&Tok::Punct('(')) {
            self.arguments(false)?
        } else if *needs_argument {
            vec![(None, self.primary()?)]
        } else {
            Vec::new()
        };
        let wanted = usize::from(matches!(*name, "same_as" | "divisible_by"));
        if args.len() != wanted || args.iter().any(|a| a.0.is_some()) {
            return Err(Fail::new(
                at,
                format!("the wrong arguments for the test `{word}`"),
                format!("it takes {wanted}"),
            ));
        }
        let kind = Kind::Test {
            node: Box::new(expr),
            name,
            args,
        };
        node(kind, at)
    }

    /// The arguments in a macro's definition, with their default values.
    pub fn parameters(&mut self) -> Result<Vec<(String, usize, Option<Expr>)>, Fail> {
        self.expect_punct('(')?;
        let mut parameters = Vec::new();
        while !self.eat_punct(')') {
            if !parameters.is_empty() {
                self.expect_punct(',')?;
                if self.eat_punct(')') {
                    break;
                }
            }
            let (name, at) = self.expect_name()?;
            let default = if self.eat_op("=") {
                let value = self.primary()?;
                if !is_constant(&value) {
                    let hint = "use a number, a string, a boolean or a list of these";
                    return Err(Fail::new(value.at, "a default value must be fixed", hint));
                }
                Some(value)
            } else {
                None
            };
            parameters.push((name, at, default));
        }
        Ok(parameters)
    }
}

fn is_constant(expr: &Expr) -> bool {
    match &expr.kind {
        Kind::Null | Kind::Bool(_) | Kind::Int(_) | Kind::Float(_) | Kind::Str(_) => true,
        Kind::Sign(_, inner) => is_constant(inner),
        Kind::List(items) => items.iter().all(is_constant),
        Kind::Map(items) => items.iter().all(|(k, v)| is_constant(k) && is_constant(v)),
        _ => false,
    }
}

fn unknown_test(name: &str, at: usize) -> Fail {
    let hint = "these work: defined, empty, null, even, odd, iterable, same as, divisible by";
    Fail::new(at, format!("the test `{name}` is not supported"), hint)
}

fn too_deep(at: usize) -> Fail {
    let hint = "split it up with `{% set %}`";
    Fail::new(at, "this expression is nested too deeply", hint)
}

fn is_word(op: &str) -> bool {
    op.starts_with(|c: char| c.is_ascii_lowercase()) && !op.contains(' ')
}

fn node(kind: Kind, at: usize) -> Result<Expr, Fail> {
    let of_args = |args: &Args| args.iter().map(|a| a.1.height).max().unwrap_or(0);
    let below = match &kind {
        Kind::Null
        | Kind::Bool(_)
        | Kind::Int(_)
        | Kind::Float(_)
        | Kind::Str(_)
        | Kind::Name(_) => 0,
        Kind::Attr {
            node, key, args, ..
        } => node
            .height
            .max(key.height)
            .max(args.as_ref().map_or(0, of_args)),
        Kind::Filter { node, args, .. } | Kind::Test { node, args, .. } => {
            node.height.max(of_args(args))
        }
        Kind::Call { args, .. } => of_args(args),
        Kind::Not(inner) | Kind::Sign(_, inner) => inner.height,
        Kind::Binary { left, right, .. } => left.height.max(right.height),
        Kind::If { test, yes, no } => {
            let yes = yes.as_ref().map_or(0, |yes| yes.height);
            test.height.max(yes).max(no.height)
        }
        Kind::List(items) => items.iter().map(|i| i.height).max().unwrap_or(0),
        Kind::Map(items) => {
            let each = items.iter().map(|(k, v)| k.height.max(v.height));
            each.max().unwrap_or(0)
        }
        Kind::Arrow { body, .. } => body.height,
    };
    let height = below + 1;
    if height > MAX_HEIGHT {
        return Err(too_deep(at));
    }
    Ok(Expr { kind, at, height })
}

fn describe(token: &Tok) -> String {
    match token {
        Tok::Name(name) => format!("`{name}`"),
        Tok::Int(number) => format!("`{number}`"),
        Tok::Float(number) => format!("`{number}`"),
        Tok::Str(_) => "string".into(),
        Tok::Op(op) => format!("`{op}`"),
        Tok::Punct(mark) => format!("`{mark}`"),
        Tok::InterpolationStart => "`#{`".into(),
        Tok::InterpolationEnd => "`}`".into(),
        Tok::Arrow => "`=>`".into(),
    }
}
