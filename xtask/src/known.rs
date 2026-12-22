//! Differences that are meant to be there, from `corpus/known-differences.json`.
//! Their pages have no part in the score. They are checked once, apart from it.

use anyhow::{Context, Result, anyhow, bail};
use serde_json::Value;

use crate::compare::Difference;

/// One difference on one page, with Pico's default theme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    pub page: String,
    pub pico: Vec<String>,
    pub alola: Vec<String>,
    pub reason: String,
}

impl Known {
    /// Whether this is all that differs, and exactly so.
    pub fn is_all_of(&self, differences: &[Difference]) -> bool {
        matches!(differences, [only] if only.pico == self.pico && only.alola == self.alola)
    }
}

const FIELDS: [&str; 4] = ["page", "pico", "alola", "reason"];

pub fn parse_known(text: &str) -> Result<Vec<Known>> {
    let list: Vec<Value> = serde_json::from_str(text)?;
    let mut all: Vec<Known> = Vec::new();
    for (at, entry) in list.iter().enumerate() {
        let known = read(entry).with_context(|| format!("entry {}", at + 1))?;
        if all.iter().any(|other| other.page == known.page) {
            bail!("the page {} is there twice", known.page);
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
    let side = |name: &str| -> Result<Vec<String>> {
        let wrong = || anyhow!("\"{name}\" must be a list of texts");
        let lines = entry[name].as_array().ok_or_else(wrong)?;
        let lines = lines.iter().map(|line| line.as_str().map(str::to_owned));
        lines.collect::<Option<_>>().ok_or_else(wrong)
    };
    let known = Known {
        page: text("page")?,
        pico: side("pico")?,
        alola: side("alola")?,
        reason: text("reason")?,
    };
    if known.pico == known.alola {
        bail!("both sides are the same");
    }
    Ok(known)
}
