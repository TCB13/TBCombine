pub mod app;
mod caption;
pub mod error;
pub mod io;
pub mod language;
pub mod layout;
pub mod model;
pub mod render;
pub mod settings;
mod ui;
pub mod update;

// Builds the translations in locales/ into the program, for `t!`.
rust_i18n::i18n!("locales");

/// This copy's version, from Cargo.toml.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
