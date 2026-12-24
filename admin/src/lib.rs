//! Alola Admin: writes and publishes a site from the person's own computer.

pub mod api;
pub mod embedded;
pub mod faults;
pub mod files;
pub mod guard;
pub mod headers;
pub mod leftovers;
pub mod library;
pub mod offers;
pub mod pages;
pub mod pictures;
pub mod plugins;
pub mod preview;
pub mod public_key;
pub mod publish;
pub mod publishing;
pub mod readers;
pub mod remarks;
pub mod reveal;
pub mod running;
pub mod security;
pub mod serve;
pub mod settings;
pub mod sites;
pub mod state;
pub mod themes;
pub mod trouble;
pub mod updating;

/// The name of the app, which may change.
pub const NAME: &str = "Alola Admin";
