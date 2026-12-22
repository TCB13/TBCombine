pub mod app;
mod caption;
pub mod error;
pub mod io;
pub mod layout;
pub mod model;
pub mod render;
mod ui;
pub mod update;

/// This copy's version, from Cargo.toml.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
