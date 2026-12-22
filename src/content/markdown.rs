//! Markdown to HTML, with the features of Parsedown Extra that Pico uses.

use comrak::nodes::{Attributes, NodeValue};
use comrak::{Arena, Node, Options, format_html, parse_document};
use serde_json::Value;

use crate::config::{Config, is_truthy};

/// Stands for a line end when reading a single line. The tabs count as space
/// on both sides, so an address stops or starts there. The form feed tells it
/// from tabs in the page, and is never in the page itself by then.
const LINE_END: &str = "\t\u{c}\t";

/// How Markdown is read, from Pico's `content_config`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkdownOptions {
    /// Footnotes, definition lists and header attributes.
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

    pub(super) fn for_comrak(&self) -> Options<'static> {
        let extra = self.extra && !self.single_line;
        let mut options = Options::default();
        options.extension.table = true;
        options.extension.strikethrough = true;
        options.extension.autolink = self.auto_urls;
        options.extension.footnotes = extra;
        options.extension.description_lists = extra;
        options.render.hardbreaks = self.breaks;
        options.render.escape = self.escape;
        // Pico passes raw HTML and any link through. `escape` still wins.
        options.render.r#unsafe = true;
        options.render.attributes = true;
        options
    }
}

/// Renders a page's text with Pico's default settings.
pub fn render_markdown(md: &str) -> Result<String, String> {
    render_markdown_with(md, &MarkdownOptions::default())
}

/// The most cells that short rows may leave out in all the tables of a text.
/// Each is made, and takes about 250 bytes until the page is done.
pub(crate) const MISSING_CELLS: usize = 500_000;

/// How many cells rows leave out, at most a few more than there are. comrak
/// adds them all, however short the text is.
///
/// It goes by the lines alone, so it may take other text for a table, but
/// never the other way round.
pub(crate) fn missing_cells(md: &str) -> usize {
    let mut missing: usize = 0;
    // The columns of the widest table which can be open here.
    let mut columns = 0;
    let lines = md
        .split('\n')
        .flat_map(|line| line.strip_suffix('\r').unwrap_or(line).split('\r'));
    for line in lines {
        if line.bytes().all(|b| b == b' ' || b == b'\t') {
            columns = 0;
            continue;
        }
        if columns > 0 {
            let bytes = line.as_bytes();
            let is_pipe = |at: &usize| bytes[*at] == b'|' && (*at == 0 || bytes[at - 1] != b'\\');
            let pipes = (0..bytes.len()).filter(is_pipe).count();
            // A row may start and end with one.
            missing = missing.saturating_add(columns - pipes.saturating_sub(1).clamp(1, columns));
        }
        // The line below the header, such as `|---|:-:|`. A quote or a list
        // may come before it.
        let is_part = |c: char| "|:- \t\u{b}\u{c}".contains(c);
        let cells = line[line.trim_end_matches(is_part).len()..].split('|');
        columns = columns.max(cells.filter(|cell| cell.contains('-')).count());
    }
    missing
}

/// Renders Markdown. The result has no line end after it. Fails if its tables
/// would take far too much memory.
pub fn render_markdown_with(md: &str, options: &MarkdownOptions) -> Result<String, String> {
    // A page without front matter may still have its byte order mark.
    let md = md.strip_prefix('\u{feff}').unwrap_or(md);
    if options.single_line {
        return Ok(render_line(md, options));
    }
    if missing_cells(md) > MISSING_CELLS {
        return Err(format!(
            "the rows of the tables have more than {MISSING_CELLS} missing cells; make the \
             tables narrower, or fill in the rows"
        ));
    }
    let arena = Arena::new();
    let comrak_options = options.for_comrak();
    let root = parse_document(&arena, md, &comrak_options);
    if options.extra {
        for node in root.descendants() {
            read_header_attributes(node);
        }
    }
    let html = to_html(root, &comrak_options);
    Ok(html.trim_matches('\n').to_owned())
}

fn to_html(root: Node<'_>, options: &Options) -> String {
    let mut html = String::new();
    // Writing to a string can't fail.
    let _ = format_html(root, options, &mut html);
    html
}

/// Reads `md` as the text of one heading, where no block markup counts.
/// A heading ends with its line, so line ends are swapped out and back.
fn render_line(md: &str, options: &MarkdownOptions) -> String {
    let text = md
        .trim()
        .replace('\u{c}', " ")
        .replace("\r\n", "\n")
        .replace(['\n', '\r'], LINE_END);
    let arena = Arena::new();
    let comrak_options = options.for_comrak();
    // The last `#` closes the heading, so one in the text is kept.
    let root = parse_document(&arena, &format!("# {text} #"), &comrak_options);
    let nodes: Vec<Node> = root.descendants().collect();
    for node in nodes {
        restore_line_ends(node, &arena, options.breaks);
    }
    let html = to_html(root, &comrak_options);
    let html = html.trim_end_matches('\n');
    let inner = html
        .strip_prefix("<h1>")
        .and_then(|html| html.strip_suffix("</h1>"));
    inner.unwrap_or(html).to_owned()
}

/// Turns `LINE_END` back into line ends, or into breaks where the text before
/// it or the site asks for them.
fn restore_line_ends<'a>(node: Node<'a>, arena: &'a Arena<'a>, breaks: bool) {
    let mut ast = node.data_mut();
    let text = match &mut ast.value {
        NodeValue::Text(text) => text,
        NodeValue::Code(code) => {
            // Markdown turns a line end in code into a space.
            code.literal = code.literal.replace(LINE_END, " ");
            return;
        }
        NodeValue::HtmlInline(html) => {
            *html = html.replace(LINE_END, "\n");
            return;
        }
        NodeValue::Link(link) | NodeValue::Image(link) => {
            link.url = link.url.replace(LINE_END, "\n");
            link.title = link.title.replace(LINE_END, "\n");
            return;
        }
        _ => return,
    };
    // The node keeps the last line, and the others go in front of it.
    let Some((lines, last)) = text.rsplit_once(LINE_END) else {
        return;
    };
    let (lines, last) = (lines.to_owned(), last.to_owned());
    *text = last.into();
    drop(ast);
    let insert = |value: NodeValue| node.insert_before(arena.alloc(value.into()));
    for line in lines.split(LINE_END) {
        let trimmed = line.trim_end_matches(' ');
        let (line, end) = if let Some(line) = line.strip_suffix('\\') {
            (line, NodeValue::LineBreak)
        } else if breaks || line.len() - trimmed.len() >= 2 {
            (trimmed, NodeValue::LineBreak)
        } else {
            (trimmed, NodeValue::SoftBreak)
        };
        insert(NodeValue::Text(line.to_owned().into()));
        insert(end);
    }
}

/// Moves `{#id .class}` from the end of a heading's text to its attributes.
///
/// comrak can do this itself, but it also accepts names such as `onclick`,
/// which Parsedown Extra leaves as text.
fn read_header_attributes(heading: Node<'_>) {
    let setext = match &heading.data().value {
        NodeValue::Heading(heading) => heading.setext,
        _ => return,
    };
    let Some(last) = heading.last_child() else {
        return;
    };
    let mut ast = last.data_mut();
    let NodeValue::Text(text) = &mut ast.value else {
        return;
    };
    let Some((before, attributes)) = split_attributes(text) else {
        return;
    };
    let mut before = before.trim_end_matches(' ');
    if !setext {
        // The closing `#`s may come before the attributes.
        let open = before.trim_end_matches('#');
        if open.is_empty() || open.ends_with(' ') {
            before = open.trim_end_matches(' ');
        }
    }
    let before = before.to_owned();
    *text = before.into();
    drop(ast);
    heading.data_mut().attrs = Some(Box::new(attributes));
}

/// Splits `Text {#id .class}`. `None` if the text does not end that way.
fn split_attributes(text: &str) -> Option<(&str, Attributes)> {
    let (before, list) = text
        .trim_end_matches(' ')
        .strip_suffix('}')?
        .rsplit_once('{')?;
    if !list.starts_with(['#', '.']) {
        return None;
    }
    let is_name = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    let mut attributes = Attributes::default();
    for word in list.split(' ').filter(|word| !word.is_empty()) {
        // As in Parsedown Extra, `.a.b` is one class called `a.b`.
        let name = word.strip_prefix(['#', '.'])?;
        let mut parts = name.split(['#', '.']);
        if !parts.all(|part| !part.is_empty() && part.chars().all(is_name)) {
            return None;
        }
        if word.starts_with('#') {
            attributes.id = Some(name.into());
        } else {
            attributes.classes.push(name.into());
        }
    }
    Some((before, attributes))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Random text with tables in it never gets more added cells than
    /// `missing_cells` finds.
    #[test]
    fn missing_cells_finds_every_table() {
        let mut seed = 7_u64;
        let mut roll = |count: usize| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize % count
        };
        let starts = [
            "", "", "", "> ", "- ", "  ", "1. ", "[^é]: ", ": ", "    ", "\t", "é",
        ];
        let ends = ["\n", "\n", "\r\n", "\r", "  \n", "\u{b}\n", "\n\n", " \n"];
        let mut tables = 0;
        for _ in 0..20_000 {
            let mut text = String::from("[^é]\n\n");
            for _ in 0..8 {
                let start = starts[roll(starts.len())];
                let columns = 8 + roll(2);
                let line = match roll(8) {
                    0 | 1 => "|a".repeat(columns) + "|",
                    2 => "a|".repeat(columns - 1) + "a",
                    3 => "|-".repeat(columns) + "|",
                    4 => ":-:|".repeat(columns - 1) + "-",
                    5 => "| --- ".repeat(columns),
                    6 => "x\\|y|\\\\|z".into(),
                    _ => "b".into(),
                };
                text += &format!("{start}{line}{}", ends[roll(ends.len())]);
            }
            let html = render_markdown(&text).unwrap();
            // The cells of `|a|` and the like aren't empty.
            let added = html.matches("<td></td>").count();
            tables += usize::from(added > 0);
            assert!(added <= missing_cells(&text), "{added} {text:?}");
        }
        assert!(tables > 200, "{tables}");
    }
}
