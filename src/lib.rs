//! Library entry point for cargo-q.
//!
//! The `cargo-q` binary (see `src/main.rs`) is a thin wrapper around this
//! crate. Splitting the logic out into a library target also lets
//! `benches/` and integration tests exercise internal pieces (process
//! spawning, execution strategies) directly.

pub mod cli;
pub mod options;
mod plan;
pub mod routine;
pub mod subcommand;

pub use plan::plan;

#[cfg(not(target_arch = "wasm32"))]
pub mod executor;
#[cfg(not(target_arch = "wasm32"))]
pub mod process;
#[cfg(not(target_arch = "wasm32"))]
pub mod progress;
#[cfg(not(target_arch = "wasm32"))]
pub mod strategy;

/// The version of cargo-q this crate was built from.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
