//! What a reader would find wrong, each with the page and line to put it right in. The
//! engine finds it, and this says where it is.

use alola::content::split;
use alola::export::check;
use percent_encoding::percent_decode_str;
use serde_json::{Value, json};

use crate::pages::Content;
use crate::sites::Open;
use crate::trouble::Trouble;
use crate::{library, pictures};

/// How pages name a picture of the site.
const ASSETS: &str = "%assets_url%/";

struct Text {
    file: String,
    /// The lines as the page of the app counts them: below the head and the empty lines
    /// that follow it.
    lines: Vec<String>,
    /// How many are above.
    above: usize,
}

impl Text {
    fn new(file: String, text: &str) -> Text {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let body = split(&text).1;
        // Without a head, empty lines at the start belong to the text.
        let body = match body.len() == text.len() {
            true => body,
            false => body.trim_start_matches('\n'),
        };
        let above = text[..text.len() - body.len()].matches('\n').count();
        let lines = body.split('\n').map(str::to_owned).collect();
        Text { file, lines, above }
    }

    /// The first line that names this picture.
    fn line_with(&self, name: &str) -> Option<usize> {
        self.lines
            .iter()
            .position(|line| named(line).any(|other| other == name))
    }
}

/// The pictures that a line names.
fn named(line: &str) -> impl Iterator<Item = String> {
    line.split(ASSETS).skip(1).map(|rest| {
        let end = rest.find(|c: char| c.is_whitespace() || ")\"'<>?#".contains(c));
        let name = &rest[..end.unwrap_or(rest.len())];
        percent_decode_str(name).decode_utf8_lossy().into_owned()
    })
}

/// `the picture /assets/a.png isn't there: why` as its parts.
fn missing(fault: &str) -> Option<(&str, &str)> {
    let rest = fault.strip_prefix("the picture /assets/")?;
    rest.split_once(" isn't there")
}

/// A fault in the words of the engine, for a person. What to do comes after a colon.
fn worded(fault: &str) -> (String, String) {
    let is_plain = ["the link to", "the picture", "it has no"]
        .iter()
        .any(|start| fault.starts_with(start));
    let fault = match fault.split_once(": ") {
        Some((what, hint)) if is_plain => format!("{what} (hint: {hint})"),
        _ => fault.to_owned(),
    };
    let trouble = Trouble::of_alola(&fault);
    let end = |text: String| match text.ends_with(['.', '!', '?']) || text.is_empty() {
        true => text,
        false => text + ".",
    };
    (end(trouble.error), end(trouble.hint))
}

fn problem(
    (file, line): (Option<&str>, Option<usize>),
    kind: &str,
    grave: bool,
    fault: &str,
) -> Value {
    let (text, hint) = worded(fault);
    json!({
        "file": file, "line": line, "kind": kind, "grave": grave, "text": text, "hint": hint,
    })
}

pub fn look(site: &Open) -> Result<Value, Trouble> {
    let content = Content::of(site)?;
    let mut problems = Vec::new();
    let mut texts = Vec::new();
    for (file, _, page) in content.all()? {
        // Nobody gets the others with the next publishing.
        if ["draft", "scheduled", "part"].contains(&content.standing(&file, &page).state) {
            continue;
        }
        let is_post = page.time.is_some() && !page.id.ends_with("index");
        let has_none = crate::headers::fields(&page.raw_content)
            .description
            .trim()
            .is_empty();
        if is_post && has_none {
            let text = "It has no description, so lists and search engines show only its title.";
            problems.push(json!({
                "file": file, "line": null, "kind": "description", "grave": false, "text": text,
            }));
        }
        texts.push(Text::new(file, &page.raw_content));
    }
    let there = library::names(site);
    let mut said: Vec<String> = Vec::new();
    for (group, faults) in check(&site.root)?.groups() {
        // `/about (content/about.md)`, or a name without a file.
        let file = group.rsplit_once(" (content/");
        let file = file.and_then(|(_, file)| file.strip_suffix(')'));
        for fault in faults {
            if let Some((name, _)) = missing(fault) {
                // A list shows the picture too, but only one page names it.
                let mut in_pages = texts
                    .iter()
                    .filter_map(|text| Some((text, text.line_with(name)?)))
                    .peekable();
                if in_pages.peek().is_some() {
                    if said.iter().any(|other| other == name) {
                        continue;
                    }
                    said.push(name.to_owned());
                    let alike = there
                        .iter()
                        .find(|own| own.to_lowercase() == name.to_lowercase());
                    let text = format!(
                        "The picture {name} isn't in your site's folder. Readers would see a gap."
                    );
                    let hint = alike
                        .map(|own| format!("There is {own}, but capitals have to be the same."));
                    problems.extend(in_pages.map(|(page, line)| {
                        json!({
                            "file": page.file, "line": line, "kind": "picture", "name": name,
                            "grave": true, "text": text, "hint": hint,
                        })
                    }));
                    continue;
                }
            }
            let (line, fault) = match fault.strip_prefix("line ").and_then(|f| f.split_once(": ")) {
                Some((line, rest)) => (line.parse::<usize>().ok(), rest),
                None => (None, &**fault),
            };
            let text = texts.iter().find(|text| Some(&*text.file) == file);
            let line = line.and_then(|line| line.checked_sub(text?.above + 1));
            let is_grave = file.is_some()
                && (fault.starts_with("it can't be shown")
                    || fault.contains("leads nowhere")
                    || fault.contains("can't work"));
            problems.push(problem((file, line), "other", is_grave, fault));
        }
    }
    let beside = pictures::look(&site.root)?.into_iter();
    // Those in `assets/` have a page of their own in the app.
    for found in beside.filter(|found| found.file.starts_with("content/")) {
        if found.holds.contains(&"place") {
            problems.push(json!({
                "file": null, "line": null, "kind": "other", "grave": false,
                "text": format!("The picture {} says where it was taken.", found.file),
                "hint": "Add it again here, which takes that out, and use the new one.",
            }));
        }
    }
    Ok(json!({ "problems": problems }))
}
