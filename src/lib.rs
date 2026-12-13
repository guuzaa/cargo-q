//! Parse a cargo-q invocation and inspect its execution plan.
//!
//! [`Cli::try_parse_from`] reads the complete argument list. Use
//! [`Subcommands::with_names`] for a deterministic lookup without spawning
//! Cargo, or [`Subcommands::new`] for local discovery on native targets.
//!
//! ```
//! use cargo_q::{Cli, Outcome, Subcommands, plan};
//!
//! let argv = ["cargo", "q", "run -- 'hello world'", "check"];
//! let Outcome::Run(cli) = Cli::try_parse_from(argv)? else {
//!     unreachable!()
//! };
//! let commands = cli.routines_with(&Subcommands::with_names(&[]))?;
//! assert_eq!(commands[0].args(), ["--", "hello world"]);
//! assert_eq!(commands.len(), 2);
//! let preview = plan(&commands, cli.options());
//! assert!(preview.contains("cargo check"));
//! # Ok::<(), String>(())
//! ```
//!
//! On native targets, `Cli::run` executes a parsed invocation. The
//! `process`, `progress` and `strategy` modules provide lower-level execution
//! interfaces. WebAssembly builds expose parsing and planning only.

pub mod cli;
pub mod options;
mod plan;
pub mod routine;
pub mod subcommand;

#[doc(inline)]
pub use cli::{Cli, Help, Outcome, USAGE_EXIT_CODE};
#[doc(inline)]
pub use options::Options;
pub use plan::plan;
#[doc(inline)]
pub use routine::Routine;
#[doc(inline)]
pub use subcommand::Subcommands;

#[cfg(not(target_arch = "wasm32"))]
#[doc(inline)]
pub use process::Termination;

#[cfg(not(target_arch = "wasm32"))]
/// Compatibility path for [`Options`].
pub mod executor;
#[cfg(not(target_arch = "wasm32"))]
pub mod process;
#[cfg(not(target_arch = "wasm32"))]
pub mod progress;
#[cfg(not(target_arch = "wasm32"))]
pub mod strategy;

/// The version of cargo-q this crate was built from.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
