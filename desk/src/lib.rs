//! Alola Desk: writes and publishes a site from the person's own computer.

pub mod api;
pub mod files;
pub mod guard;
pub mod headers;
pub mod offers;
pub mod pages;
pub mod pictures;
pub mod plugins;
pub mod preview;
pub mod publish;
pub mod publishing;
pub mod settings;
pub mod sites;
pub mod state;
pub mod trouble;

/// The name of the app, which may change.
pub const NAME: &str = "Alola Desk";
