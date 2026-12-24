//! The content folder: its files, which one a URL means, and what a page says
//! about itself.

mod front_matter;
pub(crate) mod line_ends;
mod markdown;
mod page;
mod parsedown;
mod placeholders;
mod tree;

pub use crate::yaml::Count as YamlCount;
pub use front_matter::{ContentError, MetaOptions, ParsedPage, parse_page, split};
pub use markdown::{Converter, Html, MarkdownOptions, render_markdown, render_markdown_with};
pub use page::{Page, build_pages, page_url};
pub(crate) use page::{URL_ENCODED, encoded_url, without_index};
pub use parsedown::{Doubt, Refused};
pub use placeholders::{PlaceholderCtx, substitute};
pub(crate) use tree::safe_segments;
pub use tree::{ContentTree, PageFile, Resolution, is_ignored, safe_url_segments};
