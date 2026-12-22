//! Markdown to HTML, as Pico does it.

use serde_json::Value;

use super::parsedown::{Doubt, Parser, Refused};
use crate::config::{Config, is_truthy};

/// How Markdown is read, from Pico's `content_config`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkdownOptions {
    /// Parsedown Extra: footnotes, definition lists, abbreviations, attributes such as
    /// `{#id .class}`, and Markdown inside of HTML.
    pub extra: bool,
    /// Every line end is a break.
    pub breaks: bool,
    /// Raw HTML is shown as text.
    pub escape: bool,
    /// Bare addresses become links.
    pub auto_urls: bool,
    /// Only inline markup is read, and there is no `<p>` around the result.
    pub single_line: bool,
}

impl Default for MarkdownOptions {
    fn default() -> Self {
        MarkdownOptions {
            extra: true,
            breaks: false,
            escape: false,
            auto_urls: true,
            single_line: false,
        }
    }
}

impl MarkdownOptions {
    /// The site's `content_config`.
    pub fn from_config(cfg: &Config) -> Self {
        let defaults = MarkdownOptions::default();
        let setting = |name: &str, default: bool| match &cfg.raw["content_config"][name] {
            Value::Null => default,
            value => is_truthy(value),
        };
        MarkdownOptions {
            extra: setting("extra", defaults.extra),
            breaks: setting("breaks", defaults.breaks),
            escape: setting("escape", defaults.escape),
            auto_urls: setting("auto_urls", defaults.auto_urls),
            single_line: false,
        }
    }
}

/// Pico's converter. It has one for a whole request, and what it read before counts
/// for the next text: footnotes are numbered on, and a single line can use the
/// definitions of the text before it.
#[derive(Debug)]
pub struct Converter(Parser);

/// The HTML of a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Html {
    /// Without a line end after it.
    pub html: String,
    /// Set if it may differ from Pico's.
    pub doubt: Option<Doubt>,
    /// How many bytes were read again, as those inside of `*` are.
    pub(crate) read_again: usize,
}

impl Converter {
    /// Whether there can be a doubt about the HTML of `md`, or none at all. It is
    /// quicker than to make the HTML. Those few that it misses get their warning when
    /// the page is asked for.
    pub(crate) fn can_doubt(options: &MarkdownOptions, md: &str) -> bool {
        // The budgets are far too large for a text this short, unless it is deep.
        // Each level takes at least a column, and a tab has four.
        const SHORT: usize = 4096;
        const DEEP: usize = 25;
        let is_deep = |line: &[u8]| {
            let start = line.iter().take(DEEP);
            start.filter(|b| !b.is_ascii_alphabetic()).count() == DEEP
        };
        options.extra && !options.escape && md.contains('<')
            || md.contains("\\*")
            || md.contains("\\_")
            || md.len() > SHORT
            || md
                .as_bytes()
                .split(|b| matches!(b, b'\n' | b'\r'))
                .any(is_deep)
    }

    /// `single_line` in `options` has no effect here.
    pub fn new(options: &MarkdownOptions) -> Self {
        Converter(Parser::new(options))
    }

    /// Fails with the line if `md` would take far too much memory or time.
    pub fn html(&mut self, md: &str, single_line: bool) -> Result<Html, Refused> {
        Ok(Html {
            html: self.0.html(md, single_line)?,
            doubt: self.0.take_doubt(),
            read_again: self.0.read_again(),
        })
    }
}

/// Renders a page's text with Pico's default settings.
pub fn render_markdown(md: &str) -> Result<String, String> {
    render_markdown_with(md, &MarkdownOptions::default())
}

/// Renders one text that nothing else belongs to.
pub fn render_markdown_with(md: &str, options: &MarkdownOptions) -> Result<String, String> {
    let html = Converter::new(options).html(md, options.single_line);
    html.map(|html| html.html).map_err(|e| e.to_string())
}
