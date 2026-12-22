//! Differences that are meant to be there, from `corpus/known-differences.json`.
//! They are never counted as passes.

use anyhow::{Context, Result, anyhow, bail};
use serde_json::Value;

use crate::compare::Difference;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    pub id: String,
    /// `None` for any theme.
    pub theme: Option<String>,
    /// `None` for any page.
    pub page: Option<String>,
    pub pico: Vec<String>,
    pub alola: Vec<String>,
    pub reason: String,
}

impl Known {
    /// Both sides must be exactly as they were agreed to.
    pub fn covers(&self, theme: &str, page: &str, difference: &Difference) -> bool {
        self.theme.as_deref().is_none_or(|name| name == theme)
            && self.page.as_deref().is_none_or(|url| url == page)
            && self.pico == difference.pico
            && self.alola == difference.alola
    }
}

const FIELDS: [&str; 6] = ["id", "theme", "page", "pico", "alola", "reason"];

pub fn parse_known(text: &str) -> Result<Vec<Known>> {
    let list: Vec<Value> = serde_json::from_str(text)?;
    let mut all: Vec<Known> = Vec::new();
    for (at, entry) in list.iter().enumerate() {
        let known = read(entry).with_context(|| format!("entry {}", at + 1))?;
        if all.iter().any(|other| other.id == known.id) {
            bail!("the id \"{}\" is there twice", known.id);
        }
        all.push(known);
    }
    Ok(all)
}

fn read(entry: &Value) -> Result<Known> {
    let map = entry.as_object().context("must be a map")?;
    if let Some(name) = map.keys().find(|name| !FIELDS.contains(&name.as_str())) {
        bail!("unknown field \"{name}\"");
    }
    let text = |name: &str| {
        let text = entry[name].as_str().map(str::trim);
        text.filter(|text| !text.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| anyhow!("\"{name}\" must be a text"))
    };
    let any = |name: &str| text(name).map(|text| (text != "*").then_some(text));
    let side = |name: &str| -> Result<Vec<String>> {
        let wrong = || anyhow!("\"{name}\" must be a list of texts");
        let lines = entry[name].as_array().ok_or_else(wrong)?;
        let lines = lines.iter().map(|line| line.as_str().map(str::to_owned));
        lines.collect::<Option<_>>().ok_or_else(wrong)
    };
    let known = Known {
        id: text("id")?,
        theme: any("theme")?,
        page: any("page")?,
        pico: side("pico")?,
        alola: side("alola")?,
        reason: text("reason")?,
    };
    if known.pico == known.alola {
        bail!("both sides are the same");
    }
    Ok(known)
}
