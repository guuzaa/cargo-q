//! Resolving cargo subcommand names.
//!
//! cargo-q has to decide whether a token that does not start with `-` starts a
//! new command or is an argument to the previous one. The `-` prefix makes
//! arguments unambiguous; a bare token is only accepted as a command when
//! cargo knows a subcommand by that name, so a mistyped argument fails loudly
//! instead of silently spawning the wrong cargo command.

use std::collections::HashSet;
use std::ffi::OsStr;
#[cfg(not(target_arch = "wasm32"))]
use std::process::Command;
use std::sync::OnceLock;

#[cfg(not(target_arch = "wasm32"))]
use crate::process;

// Keep the public list and the compiler's string match in sync. Matching
// literals lets it skip names of the wrong length without scanning the list.
macro_rules! well_known {
    ($($name:literal),+ $(,)?) => {
        const WELL_KNOWN: &[&str] = &[$($name),+];

        fn is_well_known(name: &str) -> bool {
            matches!(name, $($name)|+)
        }
    };
}

// Include Cargo's default aliases but pass their spelling through so Cargo
// can still apply local overrides.
well_known![
    "add",
    "b",
    "bench",
    "build",
    "c",
    "check",
    "clean",
    "clippy",
    "config",
    "d",
    "doc",
    "fetch",
    "fix",
    "fmt",
    "generate-lockfile",
    "help",
    "info",
    "init",
    "install",
    "locate-project",
    "login",
    "logout",
    "metadata",
    "new",
    "owner",
    "package",
    "pkgid",
    "publish",
    "r",
    "remove",
    "report",
    "rm",
    "run",
    "rustc",
    "rustdoc",
    "search",
    "t",
    "test",
    "tree",
    "uninstall",
    "update",
    "vendor",
    "verify-project",
    "version",
    "yank",
];

/// Names cargo accepts as a subcommand.
///
/// Built-in names are recognized without any work. Anything else — third-party
/// `cargo-*` binaries and user aliases from `.cargo/config.toml` — is resolved
/// once through `cargo --list`, and only when a bare token actually needs to be
/// checked.
#[derive(Debug, Default)]
pub struct Subcommands {
    discovered: OnceLock<Option<HashSet<String>>>,
}

impl Subcommands {
    /// Use local Cargo discovery on demand. On wasm32 only built-ins are known.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The names cargo-q knows without asking cargo.
    ///
    /// Cargo's built-ins and default aliases, plus `clippy` and `fmt`. A caller that
    /// cannot ask cargo can still say these are commands.
    #[must_use]
    pub fn well_known() -> &'static [&'static str] {
        WELL_KNOWN
    }

    /// A lookup over an explicit set of names.
    ///
    /// For a caller that cannot ask cargo: one that has no cargo to ask, or
    /// one that runs where cargo cannot be started. The names in
    /// [`Self::well_known`] are always commands; besides those, a name in
    /// the set is a command and every other name is not. That is the answer
    /// a cargo would give whose extra subcommands are exactly these.
    #[must_use]
    pub fn with_names(names: &[&str]) -> Self {
        Self::lookup(Some(names))
    }

    /// A lookup that knows no name beyond the well-known ones, for tests.
    ///
    /// It never consults cargo, so it cannot answer for any other name:
    /// that is what a lookup over a cargo that could not be started says.
    #[cfg(test)]
    pub fn undetermined() -> Self {
        Self::lookup(None)
    }

    /// A lookup over an explicit set of names, or one that never consulted
    /// cargo when there is no set.
    fn lookup(names: Option<&[&str]>) -> Self {
        let discovered = OnceLock::new();
        let _ =
            discovered.set(names.map(|names| names.iter().copied().map(str::to_owned).collect()));
        Self { discovered }
    }

    /// Whether `name` names a cargo subcommand.
    ///
    /// `None` means cargo could not be consulted — it is missing, failed to
    /// start, or its `--list` run was killed — so no conclusion can be drawn
    /// and callers must not reject the token on the strength of a missing
    /// answer. A subcommand name is always valid UTF-8, so anything else is
    /// `Some(false)` without asking cargo.
    pub fn is_known(&self, name: &OsStr) -> Option<bool> {
        let Some(name) = name.to_str() else {
            return Some(false);
        };
        if is_well_known(name) {
            return Some(true);
        }
        self.discovered
            .get_or_init(discover)
            .as_ref()
            .map(|names| names.contains(name))
    }
}

#[cfg(target_arch = "wasm32")]
fn discover() -> Option<HashSet<String>> {
    None
}

/// Ask cargo for every subcommand it can see: built-ins, aliases, and
/// `cargo-*` binaries on `PATH`.
///
/// `None` when cargo cannot be consulted; a name must not be rejected on the
/// strength of a missing answer.
#[cfg(not(target_arch = "wasm32"))]
fn discover() -> Option<HashSet<String>> {
    list_from_cargo(Command::new(process::cargo_bin()))
}

#[cfg(not(target_arch = "wasm32"))]
fn list_from_cargo(mut cargo: Command) -> Option<HashSet<String>> {
    // Force a plain listing. `CARGO_TERM_COLOR=always` (or `term.color =
    // "always"`) colorizes `cargo --list` even when stdout is a pipe, and the
    // CSI sequences would then be parsed as part of the name.
    cargo
        .args(["--color", "never", "--list"])
        .env("CARGO_TERM_COLOR", "never");
    let stdout = process::command_listing(cargo).ok()??;

    Some(
        String::from_utf8_lossy(&stdout)
            .lines()
            .filter(|line| line.starts_with(char::is_whitespace))
            .filter_map(|line| line.split_whitespace().next())
            .map(str::to_owned)
            .collect(),
    )
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn well_known_names_need_no_discovery() {
        let known = Subcommands::new();
        assert_eq!(known.is_known(OsStr::new("check")), Some(true));
        assert_eq!(known.is_known(OsStr::new("clippy")), Some(true));
    }

    #[test]
    fn with_names_is_a_plain_lookup() {
        let known = Subcommands::with_names(&["nextest"]);
        assert_eq!(known.is_known(OsStr::new("nextest")), Some(true));
        assert_eq!(known.is_known(OsStr::new("check")), Some(true));
        assert_eq!(known.is_known(OsStr::new("f1")), Some(false));
    }

    #[test]
    fn undetermined_lookup_answers_nothing() {
        let known = Subcommands::undetermined();
        assert_eq!(known.is_known(OsStr::new("nextest")), None);
        assert_eq!(known.is_known(OsStr::new("f1")), None);
        // Built-ins are still recognized without cargo.
        assert_eq!(known.is_known(OsStr::new("check")), Some(true));
    }

    #[test]
    fn discovery_includes_cargo_builtins() {
        let names = discover().expect("cargo --list");
        assert!(names.contains("build"), "{names:?}");
        assert!(names.contains("test"), "{names:?}");
    }

    #[test]
    fn discovery_overrides_forced_color() {
        let mut cargo = Command::new(process::cargo_bin());
        cargo.env("CARGO_TERM_COLOR", "always");
        let names = list_from_cargo(cargo).expect("cargo --list");
        assert!(names.contains("build"), "{names:?}");
        assert!(names.contains("test"), "{names:?}");
        assert!(
            names.iter().all(|name| !name.contains('\u{1b}')),
            "{names:?}"
        );
    }

    #[test]
    fn discovery_reports_nothing_when_cargo_cannot_run() {
        assert_eq!(
            list_from_cargo(Command::new("cargo-q-no-such-binary")),
            None
        );
    }

    #[cfg(unix)]
    #[test]
    fn discovery_reports_nothing_when_the_listing_fails() {
        // `sh` does not understand cargo's flags, so it exits non-zero.
        assert_eq!(list_from_cargo(Command::new("sh")), None);
    }

    #[cfg(unix)]
    #[test]
    fn non_utf8_names_are_never_known() {
        use std::os::unix::ffi::OsStrExt;
        let name = OsStr::from_bytes(&[0xff]);
        assert_eq!(Subcommands::new().is_known(name), Some(false));
    }
}
