// Reloading a site is only for the server.
#![cfg_attr(not(feature = "server"), allow(dead_code))]

pub mod config;
pub mod content;
mod date;
pub mod export;
#[cfg(not(target_os = "wasi"))]
pub mod fetch;
mod htaccess;
mod left_out;
#[cfg(feature = "server")]
mod log;
#[cfg(not(target_os = "wasi"))]
mod owner;
mod php;
#[cfg(not(target_os = "wasi"))]
pub mod post;
pub mod private_names;
mod real_path;
pub mod security;
#[cfg(feature = "server")]
pub mod server;
pub mod site;
mod stand_ins;
#[cfg(not(target_os = "wasi"))]
pub mod starter;
mod static_files;
pub mod theme;
mod theme_choice;
#[cfg(not(target_os = "wasi"))]
pub mod themes;
#[cfg(not(target_os = "wasi"))]
pub mod update;
#[cfg(feature = "server")]
pub mod watch;
mod windows;
mod yaml;

pub use htaccess::above as htaccess_above;
pub use real_path::{real_path, shown as shown_path};
pub use stand_ins::{Because, SETTING as PLUGINS_SETTING, plugins, unknown_plugins};
pub use windows::{is_odd_here, is_plain_name, quoted as quoted_for_windows};
pub use yaml::text as yaml_text;
