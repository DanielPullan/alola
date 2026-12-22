//! Compares Alola's Markdown with what Pico's Parsedown Extra made of the same
//! texts. Its answers were recorded, so this needs no PHP.

use std::fmt::Write;
use std::fs;
use std::path::Path;

use alola::content::{MarkdownOptions, render_markdown_with};
use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Map, Value};

use crate::normalise::normalise_html;

/// Where the texts and answers are, from Alola's folder.
const DIR: &str = "corpus/markdown";

pub struct Case {
    pub name: String,
    pub markdown: String,
    pub options: Value,
    pub pico: String,
    pub alola: String,
}

impl Case {
    pub fn is_exact(&self) -> bool {
        self.pico == self.alola
    }

    /// The measure of the first comparison: white space next to tags and the
    /// slash of `<br />` don't count. It hides spaces that can be seen, so it
    /// is only here to go on with the same score.
    pub fn is_close(&self) -> bool {
        without_spaces(&self.pico) == without_spaces(&self.alola)
    }

    /// Whether the check of whole pages takes the two for the same.
    pub fn is_same_page(&self) -> bool {
        normalise_html(&self.pico) == normalise_html(&self.alola)
    }
}

fn without_spaces(html: &str) -> String {
    let words: Vec<&str> = html.split_whitespace().collect();
    words
        .join(" ")
        .replace(" <", "<")
        .replace("> ", ">")
        .replace(" />", ">")
        .replace("/>", ">")
}

pub fn load(root: &Path) -> Result<Vec<Case>> {
    let read = |name: &str| -> Result<Map<String, Value>> {
        let path = root.join(DIR).join(name);
        let text = fs::read_to_string(&path);
        let text = text.with_context(|| format!("cannot read {}", path.display()))?;
        serde_json::from_str(&text).with_context(|| path.display().to_string())
    };
    let pico = read("pico.json")?;
    let cases = read("cases.json")?.into_iter().map(|(name, case)| {
        let markdown = case["md"].as_str().context("a case needs \"md\"")?;
        let pico = pico.get(&name).and_then(Value::as_str);
        let pico = pico.with_context(|| format!("pico.json has no answer for \"{name}\""))?;
        let alola = render_markdown_with(markdown, &options(&case["opts"])?);
        Ok(Case {
            markdown: markdown.to_owned(),
            pico: pico.to_owned(),
            alola: alola.map_err(|e| anyhow!("{name}: {e}"))?,
            options: case["opts"].clone(),
            name,
        })
    });
    cases.collect()
}

fn options(changes: &Value) -> Result<MarkdownOptions> {
    let mut options = MarkdownOptions::default();
    for (name, value) in changes.as_object().context("\"opts\" must be a map")? {
        let value = value.as_bool().context("an option must be true or false")?;
        match name.as_str() {
            "extra" => options.extra = value,
            "breaks" => options.breaks = value,
            "escape" => options.escape = value,
            "auto_urls" => options.auto_urls = value,
            "single_line" => options.single_line = value,
            _ => bail!("unknown option \"{name}\""),
        }
    }
    Ok(options)
}

/// One line with the score.
pub fn score(cases: &[Case]) -> String {
    let count = |is: fn(&Case) -> bool| cases.iter().filter(|case| is(case)).count();
    format!(
        "{} of {} the same as in Pico, {} of them exactly. By the rules for whole pages: {}.",
        count(Case::is_close),
        cases.len(),
        count(Case::is_exact),
        count(Case::is_same_page),
    )
}

/// The score, and each case that differs.
fn result(cases: &[Case]) -> Result<String> {
    let mut out = format!("Written by `cargo xtask markdown`.\n\n{}\n", score(cases));
    for case in cases.iter().filter(|case| !case.is_close()) {
        writeln!(out, "\n## {}", case.name)?;
        if case.markdown.len() > 1000 {
            writeln!(out, "(long)")?;
            continue;
        }
        writeln!(out, "text:  {:?}", case.markdown)?;
        if case.options.as_object().is_some_and(|map| !map.is_empty()) {
            writeln!(out, "with:  {}", case.options)?;
        }
        writeln!(out, "pico:  {:?}\nalola: {:?}", case.pico, case.alola)?;
    }
    Ok(out)
}

pub fn write(root: &Path) -> Result<()> {
    let cases = load(root)?;
    fs::write(root.join(DIR).join("result.txt"), result(&cases)?)?;
    println!("{}\nWrote {DIR}/result.txt", score(&cases));
    Ok(())
}
