//! The content folder: its files, which one a URL means, and what a page says
//! about itself.

mod front_matter;
mod tree;

pub use front_matter::{ContentError, MetaOptions, ParsedPage, parse_page};
pub use tree::{ContentTree, PageFile, Resolution, safe_url_segments};
