//! What is wrong, and what the person can do about it.

use std::fmt::Display;
use std::io::{self, ErrorKind};
use std::path::Path;

use alola::shown_path;
use serde_json::{Map, Value, json};

#[derive(Debug, Clone, PartialEq)]
pub struct Trouble {
    /// That of HTTP.
    pub status: u16,
    pub error: String,
    pub hint: String,
    /// What else the page of the app has to know, such as the present text of a file.
    pub more: Box<Map<String, Value>>,
}

impl Trouble {
    pub fn new(status: u16, error: impl Into<String>, hint: impl Into<String>) -> Trouble {
        Trouble {
            status,
            error: error.into(),
            hint: hint.into(),
            more: Box::default(),
        }
    }

    pub fn with(mut self, name: &str, value: impl Into<Value>) -> Trouble {
        self.more.insert(name.to_owned(), value.into());
        self
    }

    /// For `doing` something to a file, such as "save".
    pub fn io(doing: &str, path: &Path, error: &io::Error) -> Trouble {
        let hint = match error.kind() {
            ErrorKind::PermissionDenied => {
                "Look at the rights of the file and its folder, and whether another program has it open."
            }
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => {
                "Make some room on the disk first."
            }
            ErrorKind::ReadOnlyFilesystem => "This disk can only be read.",
            ErrorKind::NotFound => "It may have been moved or renamed.",
            _ => "Try it again.",
        };
        let error = format!("Can't {doing} {}: {error}", shown_path(path));
        Trouble::new(500, error, hint)
    }

    pub fn to_json(&self) -> Value {
        let mut all = json!({ "error": self.error, "hint": self.hint });
        if let Value::Object(all) = &mut all {
            all.extend((*self.more).clone());
        }
        all
    }
}

impl From<crate::pictures::Trouble> for Trouble {
    fn from(trouble: crate::pictures::Trouble) -> Trouble {
        Trouble::new(422, trouble.text, trouble.hint)
    }
}

impl From<crate::publish::Trouble> for Trouble {
    fn from(trouble: crate::publish::Trouble) -> Trouble {
        use crate::publish::{BY_HAND, CHANGED_SERVER, NEW_SERVER, OLD_PLAN};
        // These need an answer, and then it goes on.
        let is_question = [BY_HAND, CHANGED_SERVER, NEW_SERVER, OLD_PLAN, "busy"];
        let status = if is_question.contains(&trouble.code) {
            409
        } else {
            422
        };
        let all = Trouble::new(status, trouble.text, trouble.hint).with("code", trouble.code);
        match trouble.fingerprint {
            Some(fingerprint) => all.with("fingerprint", fingerprint),
            None => all,
        }
    }
}

/// Messages of Alola have their hint in brackets.
impl From<anyhow::Error> for Trouble {
    fn from(error: anyhow::Error) -> Trouble {
        Trouble::of_alola(&format!("{error:#}"))
    }
}

impl Trouble {
    pub fn of_alola(message: &str) -> Trouble {
        let (error, hint) = match message.split_once(" (hint: ") {
            Some((error, hint)) => (error, hint.strip_suffix(')').unwrap_or(hint)),
            None => (message, ""),
        };
        Trouble::new(422, first_large(error), first_large(hint))
    }
}

/// With a capital at the start, but for the name of a file.
fn first_large(text: &str) -> String {
    let word = text.split_whitespace().next().unwrap_or("");
    let mut chars = text.chars();
    match chars.next() {
        Some(first) if !word.contains(['/', '.', '`', '-', '_']) => {
            first.to_uppercase().chain(chars).collect()
        }
        _ => text.to_owned(),
    }
}

/// For a request that no page of the app sends.
pub fn odd_request(what: impl Display) -> Trouble {
    Trouble::new(400, format!("The request is wrong: {what}."), "")
}
