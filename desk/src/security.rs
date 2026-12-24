//! What the strict security setting would stop, before anybody turns it on.

use alola::export::{Blocked, check_with};
use serde_json::{Map, Value, json};

use crate::pages::Content;
use crate::settings;
use crate::sites::Open;
use crate::trouble::Trouble;

/// The list for the site as it would be with the changes in `set`, which are those of
/// `PUT /api/settings`. It writes nothing.
pub fn look(site: &Open, wanted: &Value) -> Result<Value, Trouble> {
    let content = Content::of(site)?;
    let instead = settings::plan(site, &content, &wanted["set"])?.instead();
    let checked = check_with(&site.root, &instead, true)?;
    let all: Vec<Value> = checked.blocked().iter().map(of).collect();
    Ok(json!({ "pages": checked.pages(), "blocked": all }))
}

fn of(one: &Blocked) -> Value {
    let mut allow = Map::new();
    for (kind, name) in &one.allow {
        allow.insert((*kind).to_owned(), name.as_str().into());
    }
    json!({
        "file": one.file,
        "line": one.line,
        "kind": one.kind,
        "what": one.what,
        "hint": one.hint,
        "allow": allow,
        "pages": one.pages,
    })
}
