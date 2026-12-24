//! What a theme offers for the site, a page and a post.
//!
//! The listed themes are described in `offers/list.txt`, by hand. Of any other theme the
//! templates are read, and what they ask for is offered as a guess.

use std::path::Path;
use std::sync::LazyLock;

use serde_json::{Value, json};

mod guess;
#[cfg(test)]
mod tests;

pub use guess::read;

/// The form of the file is told at its top.
const LIST: &str = include_str!("offers/list.txt");

/// Where the person looks for an option.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Place {
    /// With the theme, for the whole site.
    Site,
    Page,
    Post,
}

/// Where an option is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Store {
    /// Below `theme_config` in the settings.
    ThemeConfig,
    /// At the top of the settings.
    Config,
    /// In the header of the page or post itself.
    Header,
    /// In the header of one file in `content/`, named without `.md`, for the whole site.
    HeaderOf(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Text,
    Long,
    Number {
        min: Option<f64>,
        max: Option<f64>,
    },
    Choice(Vec<String>),
    Colour,
    Picture,
    YesNo,
    Link,
    Date,
    /// More than one value, each made of `fields`.
    List {
        shape: Shape,
        fields: Vec<Field>,
    },
}

/// How a list is written in YAML.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// A list of maps, one key for each field.
    Rows,
    /// A map. The first field is the key. With two fields the value is the second, with
    /// more it is a map of the others.
    Map,
    /// A list of values. There is one field.
    Values,
    /// A list of lists, the fields in order.
    Table,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    /// What the template reads. A dot goes into a map.
    pub name: String,
    pub label: String,
    pub help: String,
    pub kind: Kind,
}

/// One thing that a theme offers.
#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    pub field: Field,
    /// Other names of a header that Pico takes for this one, as the theme registers
    /// them. A file may already use one.
    pub also: Vec<String>,
    pub store: Store,
    /// `Site` alone, or `Page`, `Post` or both.
    pub places: Vec<Place>,
    /// Only for pages with one of these as their `Template`. Empty: for all.
    pub templates: Vec<String>,
    /// A yes or no that is yes when nothing is written.
    pub on_by_default: bool,
}

/// What a theme offers, in the order to show it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Offers {
    pub options: Vec<Offer>,
    /// Found in the templates of a theme that isn't listed. Some may do nothing, and
    /// some may be missing.
    pub guessed: bool,
}

impl Offers {
    pub fn at(&self, place: Place) -> impl Iterator<Item = &Offer> {
        self.options
            .iter()
            .filter(move |offer| offer.places.contains(&place))
    }
}

static LISTED: LazyLock<Vec<(String, Offers)>> = LazyLock::new(|| parse(LIST).unwrap_or_default());

/// Those of a listed theme, by its name.
pub fn listed(name: &str) -> Option<Offers> {
    let found = LISTED.iter().find(|(theme, _)| theme == name)?;
    Some(found.1.clone())
}

/// Those of the theme `name` whose folder is `theme`. Of a listed one that is there, only
/// what its templates read.
pub fn offers(name: &str, theme: &Path) -> Offers {
    let Some(mut offers) = listed(name) else {
        return read(theme);
    };
    guess::keep_read(&mut offers.options, theme);
    offers
}

/// The files in `content/` that a listed theme reads for the whole site and that are no
/// pages, such as `_meta.md`.
pub fn parts() -> impl Iterator<Item = String> {
    let all = LISTED.iter().flat_map(|(_, offers)| &offers.options);
    all.filter_map(Offer::part)
}

impl Offer {
    /// The same for this option.
    pub fn part(&self) -> Option<String> {
        match &self.store {
            Store::HeaderOf(file) if file.starts_with('_') => Some(format!("{file}.md")),
            _ => None,
        }
    }
}

fn parse(text: &str) -> Result<Vec<(String, Offers)>, String> {
    let mut themes: Vec<(String, Offers)> = Vec::new();
    for (number, line) in text.lines().enumerate() {
        if line.is_empty() || line.starts_with('#') || line == "nothing" {
            continue;
        }
        let theme = line
            .strip_prefix("theme ")
            .filter(|rest| !rest.starts_with('|'));
        if let Some(name) = theme {
            themes.push((name.to_owned(), Offers::default()));
            continue;
        }
        let wrong = || format!("line {}: {line}", number + 1);
        let offers = &mut themes.last_mut().ok_or_else(wrong)?.1;
        if line.starts_with('.') {
            let (dots, rest) = line.split_once(' ').ok_or_else(wrong)?;
            let parts: Vec<&str> = rest.split(" | ").collect();
            let [name, kind, label, help] = parts[..] else {
                return Err(wrong());
            };
            let (field, _) = field(name, kind, label, help).ok_or_else(wrong)?;
            let mut above = &mut offers.options.last_mut().ok_or_else(wrong)?.field;
            for _ in 1..dots.len() {
                let Kind::List { fields, .. } = &mut above.kind else {
                    return Err(wrong());
                };
                above = fields.last_mut().ok_or_else(wrong)?;
            }
            let Kind::List { fields, .. } = &mut above.kind else {
                return Err(wrong());
            };
            fields.push(field);
            continue;
        }
        let parts: Vec<&str> = line.split(" | ").collect();
        let [place, name, kind, label, help] = parts[..] else {
            return Err(wrong());
        };
        let (name, also) = match name.split_once(" (") {
            Some((name, also)) => (name, also.strip_suffix(')').ok_or_else(wrong)?),
            None => (name, ""),
        };
        let (field, on_by_default) = field(name, kind, label, help).ok_or_else(wrong)?;
        let (place, rest) = place.split_once(':').unwrap_or((place, ""));
        let in_header = [Place::Page, Place::Post];
        let (store, places): (Store, &[Place]) = match place {
            "theme" => (Store::ThemeConfig, &[Place::Site]),
            "config" => (Store::Config, &[Place::Site]),
            "header" => (Store::HeaderOf(rest.to_owned()), &[Place::Site]),
            "page" => (Store::Header, &in_header[..1]),
            "post" => (Store::Header, &in_header[1..]),
            "both" => (Store::Header, &in_header[..]),
            _ => return Err(wrong()),
        };
        let templates = match store {
            Store::Header => rest.split(',').filter(|name| !name.is_empty()).collect(),
            _ => Vec::new(),
        };
        offers.options.push(Offer {
            field,
            also: also
                .split(", ")
                .filter(|a| !a.is_empty())
                .map(Into::into)
                .collect(),
            store,
            places: places.to_vec(),
            templates: templates.into_iter().map(Into::into).collect(),
            on_by_default,
        });
    }
    Ok(themes)
}

/// The field, and whether it is a yes or no that starts as yes.
fn field(name: &str, kind: &str, label: &str, help: &str) -> Option<(Field, bool)> {
    let (word, rest) = kind.split_once(' ').unwrap_or((kind, ""));
    let list = |shape| Kind::List {
        shape,
        fields: Vec::new(),
    };
    let kind = match word {
        "text" => Kind::Text,
        "long" => Kind::Long,
        "link" => Kind::Link,
        "date" => Kind::Date,
        "colour" => Kind::Colour,
        "picture" => Kind::Picture,
        "yesno" | "yesno=on" => Kind::YesNo,
        "number" if rest.is_empty() => Kind::Number {
            min: None,
            max: None,
        },
        "number" => {
            let (min, max) = rest.split_once("..")?;
            let limit = |text: &str| match text {
                "" => Some(None),
                text => text.parse().ok().map(Some),
            };
            Kind::Number {
                min: limit(min)?,
                max: limit(max)?,
            }
        }
        "choice" => Kind::Choice(rest.split(',').map(Into::into).collect()),
        "rows" => list(Shape::Rows),
        "map" => list(Shape::Map),
        "values" => list(Shape::Values),
        "table" => list(Shape::Table),
        _ => return None,
    };
    let field = Field {
        name: name.to_owned(),
        label: label.to_owned(),
        help: help.to_owned(),
        kind,
    };
    Some((field, word == "yesno=on"))
}

/// For the page of the app.
pub fn to_json(offers: &Offers) -> Value {
    let options: Vec<Value> = offers.options.iter().map(offer_json).collect();
    json!({ "guessed": offers.guessed, "options": options })
}

fn offer_json(offer: &Offer) -> Value {
    let mut value = field_json(&offer.field);
    let (store, file) = match &offer.store {
        Store::ThemeConfig => ("theme_config", None),
        Store::Config => ("config", None),
        Store::Header => ("header", None),
        Store::HeaderOf(file) => ("header", Some(file)),
    };
    value["store"] = json!(store);
    if let Some(file) = file {
        value["file"] = json!(format!("{file}.md"));
    }
    let places = offer.places.iter().map(|place| match place {
        Place::Site => "site",
        Place::Page => "page",
        Place::Post => "post",
    });
    value["places"] = places.collect();
    value["also"] = json!(offer.also);
    value["templates"] = json!(offer.templates);
    if offer.on_by_default {
        value["default"] = json!(true);
    }
    value
}

fn field_json(field: &Field) -> Value {
    let kind = match &field.kind {
        Kind::Text => "text",
        Kind::Long => "long",
        Kind::Number { .. } => "number",
        Kind::Choice(_) => "choice",
        Kind::Colour => "colour",
        Kind::Picture => "picture",
        Kind::YesNo => "yesno",
        Kind::Link => "link",
        Kind::Date => "date",
        Kind::List { shape, .. } => match shape {
            Shape::Rows => "rows",
            Shape::Map => "map",
            Shape::Values => "values",
            Shape::Table => "table",
        },
    };
    let mut value = json!({
        "name": field.name, "label": field.label, "help": field.help, "kind": kind,
    });
    match &field.kind {
        Kind::Number { min, max } => {
            value["min"] = json!(min);
            value["max"] = json!(max);
        }
        Kind::Choice(choices) => value["choices"] = json!(choices),
        Kind::List { fields, .. } => value["fields"] = fields.iter().map(field_json).collect(),
        _ => {}
    }
    value
}
