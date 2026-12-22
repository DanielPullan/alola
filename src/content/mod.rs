//! The content folder: its files, which one a URL means, and what a page says
//! about itself.

mod front_matter;
mod markdown;
mod markdown_gaps;
mod page;
mod placeholders;
mod tree;

pub use front_matter::{ContentError, MetaOptions, ParsedPage, parse_page};
pub(crate) use markdown::{MISSING_CELLS, missing_cells};
pub use markdown::{MarkdownOptions, render_markdown, render_markdown_with};
pub(crate) use markdown_gaps::{find_gaps, gap_warnings};
pub use page::{Page, build_pages, page_url};
pub(crate) use page::{URL_ENCODED, encoded_url};
pub use placeholders::{PlaceholderCtx, substitute};
pub(crate) use tree::is_ignored;
pub use tree::{ContentTree, PageFile, Resolution, safe_url_segments};
