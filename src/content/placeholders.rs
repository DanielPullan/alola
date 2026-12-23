//! Fills in `%...%` placeholders, as Pico's `substituteFileContent` does.

use memchr::memmem;
use serde_json::{Map, Value};

use super::page::without_index;
use crate::php;

/// How many bytes placeholders may add to a page. Values can hold other
/// placeholders, so without this a short page could fill the memory.
const GROWTH_LIMIT: usize = 1024 * 1024;

/// What placeholders stand for.
pub struct PlaceholderCtx<'a> {
    /// Ends with `/`.
    pub base_url: &'a str,
    /// Whether page URLs are rewritten. If not, `%base_url%?` keeps its `?`.
    pub rewrite: bool,
    pub plugins_url: &'a str,
    pub themes_url: &'a str,
    /// The folder of the theme in use, without a `/` at the end.
    pub theme_url: &'a str,
    pub assets_url: &'a str,
    pub site_title: &'a str,
    /// The page that the text is of, if it is of one.
    pub page_id: Option<&'a str>,
    pub meta: &'a Map<String, Value>,
    /// The site's settings, as a map.
    pub config: &'a Value,
    pub version: &'a str,
}

/// Replaces the placeholders in `body`.
///
/// They are replaced one after another in Pico's order. So a value may hold a
/// placeholder, which is filled in too if its turn is still to come. Unknown
/// names, and names of lists and maps, are left as they are.
///
/// So is a placeholder which would make the page grow by more than
/// `GROWTH_LIMIT`. The second value is then a warning which names it.
pub fn substitute(body: &str, ctx: &PlaceholderCtx) -> (String, Option<String>) {
    let mut page = Substitution {
        text: body.to_owned(),
        limit: body.len() + GROWTH_LIMIT,
        skipped: Vec::new(),
    };
    let trim = |url: &str| url.trim_end_matches('/').to_owned();
    let query = if ctx.rewrite { "" } else { "?" };

    page.replace("%version%", ctx.version);
    page.replace("%site_title%", ctx.site_title);
    page.replace("%base_url%?", &format!("{}{query}", ctx.base_url));
    page.replace("%base_url%", &trim(ctx.base_url));
    page.replace("%plugins_url%", &trim(ctx.plugins_url));
    page.replace("%themes_url%", &trim(ctx.themes_url));
    page.replace("%assets_url%", &trim(ctx.assets_url));
    page.replace("%theme_url%", ctx.theme_url);
    // These are new in Pico 3.
    if let Some(id) = ctx.page_id {
        page.replace("%page_id%", id);
        page.replace("%page_url%", without_index(id));
        page.replace(
            "%page_path%",
            id.rsplit_once('/').map_or("", |(path, _)| path),
        );
    }
    page.replace_all("%meta.", ctx.meta);
    if let Value::Object(config) = ctx.config {
        page.replace_all("%config.", config);
    }
    let warning = page.warning();
    (page.text, warning)
}

struct Substitution {
    text: String,
    limit: usize,
    /// Placeholders which would have gone over the limit.
    skipped: Vec<String>,
}

impl Substitution {
    fn replace(&mut self, name: &str, value: &str) {
        // A page can have thousands of names, so the search must be fast.
        let found: Vec<usize> = memmem::find_iter(self.text.as_bytes(), name).collect();
        if found.is_empty() {
            return;
        }
        let length = self.text.len() - found.len() * name.len() + found.len() * value.len();
        if length > self.limit {
            self.skipped.push(name.to_owned());
            return;
        }
        let mut text = String::with_capacity(length);
        let mut done = 0;
        for at in found {
            text.push_str(&self.text[done..at]);
            text.push_str(value);
            done = at + name.len();
        }
        text.push_str(&self.text[done..]);
        self.text = text;
    }

    fn replace_all(&mut self, prefix: &str, values: &Map<String, Value>) {
        // Most pages have none, so don't look for each name.
        if !self.text.contains(prefix) {
            return;
        }
        let mut name = prefix.to_owned();
        for (key, value) in values {
            name.truncate(prefix.len());
            name.push_str(key);
            name.push('%');
            if memmem::find(self.text.as_bytes(), name.as_bytes()).is_some()
                && let Some(value) = php::to_text(value)
            {
                self.replace(&name, &value);
            }
        }
    }

    fn warning(&self) -> Option<String> {
        let first = self.skipped.first()?;
        let others = match self.skipped.len() - 1 {
            0 => String::new(),
            count => format!(" and {count} more"),
        };
        Some(format!(
            "placeholder {first}{others} left as it is, because its value would make the page \
             more than {} KiB longer",
            GROWTH_LIMIT / 1024
        ))
    }
}
