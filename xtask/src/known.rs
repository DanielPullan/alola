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
    pub what: What,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    /// Exactly this on both sides.
    Sides {
        pico: Vec<String>,
        alola: Vec<String>,
    },
    /// Whatever comes from Pico having a hidden page as `current_page` of the
    /// 404 page. The harness finds out by making the page that way.
    HiddenPage,
}

impl Known {
    /// `by_hidden_page` is whether the harness found that cause.
    pub fn covers(
        &self,
        theme: &str,
        page: &str,
        difference: &Difference,
        by_hidden_page: bool,
    ) -> bool {
        self.theme.as_deref().is_none_or(|name| name == theme)
            && self.page.as_deref().is_none_or(|url| url == page)
            && match &self.what {
                What::Sides { pico, alola } => {
                    *pico == difference.pico && *alola == difference.alola
                }
                What::HiddenPage => by_hidden_page,
            }
    }
}

const FIELDS: [&str; 7] = ["id", "theme", "page", "pico", "alola", "cause", "reason"];

/// The value of `cause` for [`What::HiddenPage`].
const HIDDEN_PAGE: &str = "hidden-page-as-current";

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
    let what = if map.contains_key("cause") {
        if map.contains_key("pico") || map.contains_key("alola") {
            bail!("it has a cause, so it can't have sides");
        }
        match &*text("cause")? {
            HIDDEN_PAGE => What::HiddenPage,
            cause => bail!("unknown cause \"{cause}\""),
        }
    } else {
        let (pico, alola) = (side("pico")?, side("alola")?);
        if pico == alola {
            bail!("both sides are the same");
        }
        What::Sides { pico, alola }
    };
    Ok(Known {
        id: text("id")?,
        theme: any("theme")?,
        page: any("page")?,
        what,
        reason: text("reason")?,
    })
}
