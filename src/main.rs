#[cfg(not(target_arch = "wasm32"))]
use cargo_q::Termination;
#[cfg(not(target_arch = "wasm32"))]
use std::process::ExitCode;

#[cfg(not(target_arch = "wasm32"))]
fn main() -> ExitCode {
    use cargo_q::Cli;
    use std::io::{self, ErrorKind, Write};

    match Cli::parse().run() {
        Ok(term) => exit_code(term),
        Err(e) if e.kind() == ErrorKind::Interrupted => ExitCode::from(130),
        Err(e) => {
            let _ = writeln!(io::stderr().lock(), "{e}");
            ExitCode::FAILURE
        }
    }
}

/// Map an outcome to a process exit code.
///
/// `ExitCode` carries a `u8`, while a child's status is a full `i32` on
/// Windows. Unix statuses always fit; anything wider degrades to a plain
/// failure rather than wrapping into a bogus small code.
#[cfg(not(target_arch = "wasm32"))]
fn exit_code(term: Termination) -> ExitCode {
    u8::try_from(term.exit_code())
        .map(ExitCode::from)
        .unwrap_or(ExitCode::FAILURE)
}

// Only the parser library is used in the browser.
#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    /// `ExitCode: PartialEq` is 1.81+; MSRV is 1.75, so compare Debug.
    fn assert_code(term: Termination, expected: ExitCode) {
        assert_eq!(format!("{:?}", exit_code(term)), format!("{:?}", expected));
    }

    #[test]
    fn maps_outcomes_to_exit_codes() {
        assert_code(Termination::Success, ExitCode::SUCCESS);
        assert_code(Termination::Interrupted, ExitCode::from(130));
        assert_code(Termination::Failure(101), ExitCode::from(101));
        // Out of `u8` range, e.g. a Windows status code: a plain failure.
        assert_code(Termination::Failure(1000), ExitCode::FAILURE);
    }
}
