//! Writes the templates of Alola's tests as data for `corpus/twig/run.php`,
//! which renders them with the real Twig.

use std::fs;
use std::path::Path;

use anyhow::Result;
use serde_json::{Map, Value, json};

/// The very file that Alola's tests use, so the two can't drift apart.
#[path = "../../tests/support/twig_cases.rs"]
mod cases;

use cases::{BASE_SITE, FILES, PRINTS, SMALL_SITE, UNESCAPED, VARIABLES};

/// Where the cases go, from Alola's folder.
pub const FILE: &str = "corpus/twig/cases.json";

/// The text of the file.
pub fn export() -> Result<String> {
    let one = |escapes: bool| {
        move |(source, wanted): &(&str, &str)| case(&[("a.twig", source)], wanted, escapes)
    };
    let cases: Vec<Value> = PRINTS
        .iter()
        .map(one(true))
        .chain(UNESCAPED.iter().map(one(false)))
        .chain(
            FILES
                .iter()
                .map(|(files, wanted)| case(files, wanted, true)),
        )
        .collect();
    let all = json!({
        "about": "Written by `cargo xtask twig-cases` from tests/support/twig_cases.rs. Change that file.",
        "site": site(),
        "variables": serde_json::from_str::<Value>(VARIABLES)?,
        "cases": cases,
    });
    Ok(serde_json::to_string_pretty(&all)? + "\n")
}

/// The first file is the one to render.
pub(crate) fn case<T: AsRef<str>>(files: &[(&str, T)], wanted: &str, escapes: bool) -> Value {
    json!({
        "template": files[0].0,
        "files": texts(files),
        "autoescape": escapes,
        "wanted": wanted,
    })
}

/// The files of the site which the cases need.
pub(crate) fn site() -> Map<String, Value> {
    texts(BASE_SITE.iter().chain(SMALL_SITE))
}

fn texts<'a, T: AsRef<str> + 'a>(
    files: impl IntoIterator<Item = &'a (&'a str, T)>,
) -> Map<String, Value> {
    let pairs = files.into_iter();
    pairs
        .map(|(name, text)| ((*name).to_owned(), text.as_ref().into()))
        .collect()
}

pub fn write(root: &Path) -> Result<()> {
    fs::write(root.join(FILE), export()?)?;
    println!("Wrote {FILE}");
    Ok(())
}
