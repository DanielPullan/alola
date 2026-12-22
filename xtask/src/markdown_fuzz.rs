//! Compares Alola's Markdown with Pico's for random texts, made out of pieces
//! that are awkward next to each other.

use std::cell::Cell;
use std::ffi::OsString;
use std::io::Write;
use std::panic::catch_unwind;
use std::path::Path;
use std::process::{Command, Stdio};

use alola::content::{Converter, MarkdownOptions};
use anyhow::{Context, Result, bail};
use serde_json::{Map, Value, json};

/// Prints Pico's HTML for the texts it is given. It goes along with each call,
/// so the container needs no new files.
const RUN: &str = include_str!("../../corpus/markdown/run.php");

/// How many texts the container gets at once.
const BATCH: usize = 400;

/// How long PHP may work on them, and the memory it may take, which is less than
/// the container has.
const PHP_LIMITS: [&str; 4] = ["-d", "max_execution_time=20", "-d", "memory_limit=128M"];

/// Stands for the answer if PHP took too much time or memory. Alola may do better.
const NO_ANSWER: &str = "(no answer)";

/// Starts Alola's answer if it has none, as for too many quotes in each other.
const ERROR: &str = "(error) ";

/// How PHP ends when it stops at an error or crashes.
const STOPPED: [i32; 2] = [255, 139];

/// Goes between texts that one parser reads after each other.
const NEXT_TEXT: &str = "\u{1e}";

/// Pieces of plain Markdown.
const PIECES: &[&str] = &[
    // Words and spaces.
    "a",
    "b",
    "0",
    "1",
    "é",
    "👍",
    "word ",
    " ",
    "  ",
    "    ",
    "\t",
    "\u{a0}",
    "\u{c}",
    "\0",
    "\u{b}",
    "\u{85}",
    "\u{2028}",
    "\u{3000}",
    "\u{200b}",
    // A mark that belongs to the letter before it.
    "\u{301}",
    "漢",
    "ſ",
    // Line ends, and what lines start with.
    "\n",
    "\n",
    "\n",
    "\n\n",
    "  \n",
    "\\\n",
    "\r\n",
    "\r",
    "\n    ",
    "\n  ",
    "\n\t",
    "\n- ",
    "\n* ",
    "\n+ ",
    "\n-",
    "\n1. ",
    "\n2) ",
    "\n10. ",
    "\n0. ",
    "\n  - ",
    "\n    - ",
    "\n   1. ",
    "\n> ",
    "\n>",
    "\n> > ",
    "\n> - ",
    "\n# ",
    "\n## ",
    "\n#",
    " #",
    "\n===",
    "\n---",
    "\n--",
    "\n=",
    "\n***",
    "\n_ _ _",
    "\n```",
    "\n````",
    "\n~~~",
    "\n``` a b\n",
    "\n|",
    "\n|-|",
    "\n|-|-|",
    "\n-|-",
    "\n|:-|-:|\n",
    "\n|a|b|\n|-|-|\n|",
    "\n:-:",
    "|",
    "|a",
    "\\|",
    "\n<!--",
    "\n<div>",
    "\n<DIV>",
    "\n1234567890. ",
    "\n-\t",
    "\n</div>\n",
    "\n<p a=\"b\">",
    "\n<my-tag>",
    "\n<b>",
    "\n[a]: /b",
    "\n[b]: <c> \"t\"",
    "\n[é]: d (e)\n",
    "\n\n[a]:",
    // Marks in a line.
    "*",
    "*",
    "**",
    "**",
    "***",
    "_",
    "_",
    "__",
    "___",
    "`",
    "`",
    "``",
    "```",
    "~",
    "~~",
    "~~",
    "\\",
    "\\*",
    "\\_",
    "\\`",
    "\\[",
    "!",
    "[",
    "[",
    "]",
    "]",
    "(",
    ")",
    "[a]",
    "[b]",
    "[é]",
    "[]",
    "[a][b]",
    "](",
    "](b)",
    "](c \"t\")",
    "](<",
    "![",
    "![a](b)",
    "[a](b)",
    "\"",
    "'",
    "<",
    ">",
    "/",
    "=",
    "-",
    "<a",
    "</b>",
    "<b>",
    "<b c=\"",
    "<i d='e'",
    "/>",
    "<!--",
    "-->",
    "--",
    "<br>",
    "<a@b.c>",
    "<mailto:",
    "@",
    ".",
    "<x://y>",
    "&",
    "&amp;",
    "&#1;",
    ";",
    "#",
    ":",
    "://",
    "http",
    "http://",
    "https://a.b/c",
    "HTTP://d",
    "http://a_b*c*",
    "{",
    "}",
    "+",
];

/// More for Markdown Extra.
const EXTRA_PIECES: &[&str] = &[
    "[^1]",
    "[^a]",
    "[^1]",
    "\n[^1]: ",
    "\n[^a]: b",
    "\n\n[^1]: c\n    d",
    "\n: ",
    "\n:",
    "\n\n: ",
    "\n*[a]: b",
    "\n*[word]: c d",
    "\n*[é]: ",
    " {#a}",
    "{.b}",
    "{#a .b}",
    "{.a.b #c}",
    "{",
    "}",
    " {",
    "\n<div markdown=\"1\">",
    "\n<div markdown=\"1\">\n",
    " markdown=\"1\"",
    "\n<hr>",
    "\n<img a>",
    "</p>",
    "\n<p>",
    "<p>",
    "</div>",
    "\n</p>",
    "\n<ul><li>",
    "</dl>",
    "\n<dl>\n",
    "</dl>\n<dl> ",
    NEXT_TEXT,
    "\n*[a b]: c",
    "\n*[-]: e",
    "\n*[a-b]: f",
    "\n*[b]:  ",
    "a b",
    "a-b",
    "-",
    "\n[^-]:",
    "[^-]",
    "\n    [^1]: ",
    "\n    : ",
    "\n  c",
    "\n<div>",
    "<div>",
    "\n</div>",
    "\n</div>\n",
    "<span>",
    "</span>",
    "\n<section markdown='1' a=b>",
    "</section>",
    "<p markdown=1>",
    "<li>",
    "</li>",
    "<ul>",
    "</ul>",
    "\n<table><tr><td>",
    "</td>",
    "</tr>",
    "</table>",
    "<td markdown=\"1\">",
    "<a href=\"/b c?d=é&e={\" name='f g'>",
    "</a>",
    "<img src=a.b alt='\"'>",
    " disabled",
    " c=\"&quot;'&é\"",
    "\n<script>",
    "</script>",
    "<style>",
    "</style>\n",
    "\n<my-tag a:b>",
    "</my-tag>",
    "<svg viewBox='0'>",
    "</svg>",
    "&nbsp;",
    "&eacute;",
    "&foo;",
    "&#233;",
    "&#x",
    "<h2>",
    "</h2>",
    "\n<H2>",
    "<!-- é -->",
    "<body>",
    "\n<?php a ?>",
    "<pre>",
    "</pre>",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Case {
    pub markdown: String,
    pub options: MarkdownOptions,
}

/// A case, and what the two made of it.
#[derive(Debug, PartialEq, Eq)]
pub struct Difference {
    pub case: Case,
    pub pico: String,
    pub alola: String,
}

/// What Alola made of a case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub html: String,
    /// Whether there was a warning that the page may differ. Then it may.
    pub is_warned: bool,
}

/// SplitMix64, which any seed is good for.
#[derive(Default)]
pub(crate) struct Random(pub(crate) u64);

impl Random {
    pub(crate) fn below(&mut self, count: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((mixed ^ (mixed >> 31)) % count.max(1) as u64) as usize
    }

    /// A text out of a few kinds of pieces, so that they come together often.
    fn case(&mut self, pieces: &[&str], extra: bool) -> Case {
        let kinds = 2 + self.below(14);
        let kinds: Vec<&str> = (0..kinds)
            .map(|_| pieces[self.below(pieces.len())])
            .collect();
        let longest = if self.below(20) == 0 { 400 } else { 40 };
        let length = 1 + self.below(longest);
        let markdown = (0..length).map(|_| kinds[self.below(kinds.len())]);
        Case {
            markdown: markdown.collect(),
            options: MarkdownOptions {
                extra,
                breaks: self.below(5) == 0,
                escape: self.below(8) == 0,
                auto_urls: self.below(8) != 0,
                single_line: self.below(8) == 0,
            },
        }
    }
}

/// Tries random cases until the two differ. `pico` answers many at once.
pub fn find_difference(
    seed: u64,
    count: usize,
    extra: bool,
    pico: impl Fn(&[Case]) -> Result<Vec<String>>,
    alola: impl Fn(&Case) -> Answer,
) -> Result<Option<Difference>> {
    let mut pieces = PIECES.to_vec();
    if extra {
        // Twice, as there are fewer.
        pieces.extend(EXTRA_PIECES.repeat(2));
    }
    let mut random = Random(seed);
    // The shortest of those that differ.
    let first = |cases: Vec<Case>| -> Result<Option<Difference>> {
        let answers = pico(&cases)?;
        if answers.len() != cases.len() {
            bail!("{} answers for {} texts", answers.len(), cases.len());
        }
        let different = cases.into_iter().zip(answers).filter_map(|(case, pico)| {
            let Answer { html, is_warned } = alola(&case);
            let alola = html;
            (alola != pico && !is_warned && pico != NO_ANSWER).then_some(Difference {
                case,
                pico,
                alola,
            })
        });
        Ok(different.min_by_key(|result| result.case.markdown.len()))
    };
    let mut left = count;
    while left > 0 {
        let size = left.min(BATCH);
        left -= size;
        let cases = (0..size).map(|_| random.case(&pieces, extra)).collect();
        if let Some(mut found) = first(cases)? {
            eprintln!("cutting down {:?}", found.case.markdown);
            while let Some(smaller) = first_of_batches(smaller(&found.case), first)? {
                found = smaller;
            }
            return Ok(Some(found));
        }
    }
    Ok(None)
}

fn first_of_batches(
    cases: Vec<Case>,
    first: impl Fn(Vec<Case>) -> Result<Option<Difference>>,
) -> Result<Option<Difference>> {
    for batch in cases.chunks(BATCH) {
        if let Some(found) = first(batch.to_vec())? {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

/// The same case with a part of the text or a changed option left out.
fn smaller(case: &Case) -> Vec<Case> {
    let mut cases = Vec::new();
    let chars: Vec<char> = case.markdown.chars().collect();
    let mut size = chars.len();
    while size > 0 {
        for start in (0..chars.len()).step_by(size) {
            let end = (start + size).min(chars.len());
            cases.push(Case {
                markdown: chars[..start].iter().chain(&chars[end..]).collect(),
                options: case.options.clone(),
            });
        }
        size /= 2;
    }
    let usual = MarkdownOptions {
        extra: case.options.extra,
        ..MarkdownOptions::default()
    };
    let changes: [fn(&mut MarkdownOptions, &MarkdownOptions); 4] = [
        |options, usual| options.breaks = usual.breaks,
        |options, usual| options.escape = usual.escape,
        |options, usual| options.auto_urls = usual.auto_urls,
        |options, usual| options.single_line = usual.single_line,
    ];
    for change in changes {
        let mut options = case.options.clone();
        change(&mut options, &usual);
        if options != case.options {
            cases.push(Case {
                markdown: case.markdown.clone(),
                options,
            });
        }
    }
    cases
}

fn options(options: &MarkdownOptions) -> Value {
    json!({
        "extra": options.extra,
        "breaks": options.breaks,
        "escape": options.escape,
        "auto_urls": options.auto_urls,
        "single_line": options.single_line,
    })
}

/// Where PHP runs: the start of the command for it.
pub struct Pico(Vec<OsString>);

impl Pico {
    /// The container that runs from `docker-compose.yml` below `root`, or the one
    /// with this name.
    pub fn new(root: &Path, container: Option<&str>) -> Pico {
        Pico(match container {
            Some(name) => ["exec", "-i", name].map(OsString::from).to_vec(),
            None => {
                let file = root.join("corpus/docker-compose.yml").into_os_string();
                let mut args = vec!["compose".into(), "-f".into(), file];
                args.extend(["exec", "-T", "pico"].map(OsString::from));
                args
            }
        })
    }
}

/// Runs a script in the container that runs from this folder's
/// `docker-compose.yml`, or in the one of this name. Gives what it printed.
pub(crate) fn run_php(
    root: &Path,
    container: Option<&str>,
    script: &str,
    args: &[&str],
    input: &Value,
) -> Result<Vec<u8>> {
    let code = script.strip_prefix("<?php").context("this is no PHP")?;
    let mut command = Command::new("docker");
    match container {
        Some(name) => command.args(["exec", "-i", name]),
        None => command
            .args(["compose", "-f"])
            .arg(root.join("corpus/docker-compose.yml"))
            .args(["exec", "-T", "pico"]),
    };
    let mut child = command
        .arg("php")
        .args(PHP_LIMITS)
        .args(["-d", "display_errors=stderr"])
        .args(["-r", code, "--"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("can't run docker")?;
    // PHP reads everything before it prints anything. If it ends early, the
    // reason is in its output.
    let input = serde_json::to_vec(input)?;
    let sent = child.stdin.take().context("no input")?.write_all(&input);
    let output = child.wait_with_output()?;
    if !output.status.success() || sent.is_err() {
        let error = [output.stderr, output.stdout].concat();
        let error = String::from_utf8_lossy(&error);
        let error = error.trim().replace(|c: char| c.is_control(), " ");
        let error: String = error.chars().take(500).collect();
        bail!("Pico's container gave no answer; see corpus/README.md for how to start it: {error}");
    }
    Ok(output.stdout)
}

fn ask_pico(pico: &Pico, cases: &[Case]) -> Result<Vec<String>> {
    let code = RUN.strip_prefix("<?php").context("run.php is no PHP")?;
    let texts: Map<String, Value> = cases
        .iter()
        .enumerate()
        .map(|(at, case)| {
            let text = json!({ "md": case.markdown, "opts": options(&case.options) });
            (format!("case {at}"), text)
        })
        .collect();
    let mut child = Command::new("docker")
        .args(&pico.0)
        .arg("php")
        .args(PHP_LIMITS)
        .args(["-r", code])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("can't run docker")?;
    // PHP reads everything before it prints anything. If it ends early, the
    // reason is in its output.
    let texts = serde_json::to_vec(&texts)?;
    let sent = child.stdin.take().context("no input")?.write_all(&texts);
    let output = child.wait_with_output()?;
    if output
        .status
        .code()
        .is_some_and(|code| STOPPED.contains(&code))
    {
        // Some texts take too much memory, or make PHP itself crash. Find which.
        let (first, second) = cases.split_at(cases.len() / 2);
        if first.is_empty() {
            eprintln!("Pico has no answer for {:?}", cases[0].markdown);
            return Ok(vec![NO_ANSWER.to_owned()]);
        }
        let mut answers = ask_pico(pico, first)?;
        answers.extend(ask_pico(pico, second)?);
        return Ok(answers);
    }
    if !output.status.success() || sent.is_err() {
        let error = [output.stderr, output.stdout].concat();
        let error = String::from_utf8_lossy(&error);
        let error = error.trim().replace(|c: char| c.is_control(), " ");
        let error: String = error.chars().take(500).collect();
        let status = output.status;
        bail!(
            "Pico's container gave no answer ({status}); see corpus/README.md for how to start it: {error}"
        );
    }
    let answers: Map<String, Value> =
        serde_json::from_slice(&output.stdout).context("the container's answer is no JSON")?;
    let answers = answers.into_iter().map(|(name, html)| match html {
        Value::String(html) => Ok(html),
        other => bail!("the container gave {other} for {name}"),
    });
    answers.collect()
}

/// Alola's HTML. A crash is a difference like any other.
fn ask_alola(case: &Case) -> Answer {
    let convert = || {
        let mut converter = Converter::new(&case.options);
        let mut is_warned = false;
        let mut answers = Vec::new();
        for (at, text) in case.markdown.split(NEXT_TEXT).enumerate() {
            let is_only = !case.markdown.contains(NEXT_TEXT);
            let single_line = case.options.single_line && (at > 0 || is_only);
            match converter.html(text, single_line) {
                Ok(html) => {
                    is_warned |= html.doubt.is_some();
                    answers.push(html.html);
                }
                // It says so itself, and so it counts like a warning.
                Err(e) => return (format!("{ERROR}{e}"), true),
            }
        }
        (answers.join(NEXT_TEXT), is_warned)
    };
    let (html, is_warned) = catch_unwind(convert).unwrap_or(("(crash)".into(), false));
    Answer { html, is_warned }
}

/// With `strict`, HTML that gave a warning has to be the same as well.
pub fn run(pico: &Pico, seed: u64, count: usize, extra: bool, strict: bool) -> Result<()> {
    let pico = |cases: &[Case]| ask_pico(pico, cases);
    let (warned, errors) = (Cell::new(0), Cell::new(0));
    let alola = |case: &Case| {
        let answer = ask_alola(case);
        let is_error = answer.html.starts_with(ERROR);
        let count = if is_error { &errors } else { &warned };
        count.set(count.get() + usize::from(answer.is_warned));
        // Pico often has no page at all for them, which nobody wants to match.
        let has_page = !["<body", "<html", "<head", "<frame", "<noframes"]
            .iter()
            .any(|tag| case.markdown.contains(tag));
        Answer {
            is_warned: answer.is_warned && (is_error || !strict || !has_page),
            ..answer
        }
    };
    let Some(found) = find_difference(seed, count, extra, pico, alola)? else {
        let (warned, errors) = (warned.get(), errors.get());
        println!(
            "seed {seed}: {count} texts, no difference; {warned} gave a warning, {errors} an error"
        );
        return Ok(());
    };
    println!("text:  {:?}", found.case.markdown);
    println!("with:  {}", options(&found.case.options));
    println!("pico:  {:?}\nalola: {:?}", found.pico, found.alola);
    bail!("seed {seed}: Alola's HTML differs from Pico's");
}
