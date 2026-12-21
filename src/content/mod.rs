//! The content folder: its files and which one a URL means.

mod tree;

pub use tree::{ContentTree, PageFile, Resolution, safe_url_segments};
