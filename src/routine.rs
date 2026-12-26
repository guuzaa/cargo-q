//! Split Cargo commands and inspect their argument boundaries.

mod words;

#[cfg(not(target_arch = "wasm32"))]
use crate::process::{self, Termination};
use crate::subcommand::Subcommands;
use std::borrow::Cow;
use std::ffi::{OsStr, OsString};
use std::fmt;
#[cfg(not(target_arch = "wasm32"))]
use std::io;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::Arc;

/// A Cargo subcommand and its arguments, kept in their native OS encoding.
#[derive(Debug, Default, Clone)]
pub struct Routine {
    #[cfg(not(target_arch = "wasm32"))]
    bin: Arc<OsString>,
    name: OsString,
    args: Vec<OsString>,
}

impl fmt::Display for Routine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "cargo {}", self.name.to_string_lossy())?;
        for arg in &self.args {
            let value = arg.to_string_lossy();
            if value.is_empty() || value.contains(char::is_whitespace) {
                write!(f, " {value:?}")?;
            } else {
                write!(f, " {value}")?;
            }
        }
        Ok(())
    }
}

impl Routine {
    /// The name of the cargo subcommand.
    #[must_use]
    pub fn name(&self) -> &OsStr {
        &self.name
    }

    /// The arguments that go with the command.
    #[must_use]
    pub fn args(&self) -> &[OsString] {
        &self.args
    }

    /// Likely argument/command collisions in an already split list.
    ///
    /// The CLI warns by default and rejects the first such split with
    /// `--strict`. This deliberately covers only common value flags and a
    /// trailing `--`. Cargo aliases and plugins can have arbitrary syntax.
    pub fn ambiguities(routines: &[Self]) -> impl Iterator<Item = String> + '_ {
        routines.windows(2).filter_map(|pair| {
            let (previous, next) = (&pair[0], &pair[1]);
            let flag = previous.args.last()?.to_str()?;
            let name = next.name.to_string_lossy();
            let hint = match flag {
                "--" => {
                    let mut args = previous.args.clone();
                    args.push(next.name.clone());
                    format!("group the command as {}", previous.as_group(&args))
                }
                "--features" | "-F" | "--package" | "-p" | "--bin" | "--test"
                | "--bench" | "--example" | "--profile" | "--target" | "--target-dir"
                | "--manifest-path" | "--jobs" | "-j" => {
                    format!("use {flag}={}", shell_quote(&name))
                }
                _ => return None,
            };
            Some(format!(
                "'{name}' after '{flag}' starts a separate cargo command\nhelp: to pass it as an argument, {hint}"
            ))
        })
    }

    /// Parse one or more routines from command-line tokens.
    ///
    /// A bare word starts a new command. Tokens starting with `-` and
    /// the standalone word `q` are arguments to the preceding command.
    ///
    /// A bare token is only accepted as a new command when cargo knows a
    /// subcommand by that name. Anything else is most likely an argument the
    /// parser cannot tell apart from a command, so it is rejected with a hint
    /// rather than silently running the wrong command. When cargo cannot be
    /// consulted the token is passed through instead. The first command is
    /// exempt: there it is unambiguous, and cargo reports a bad name itself.
    /// A token that matches a known subcommand still starts a new command, so
    /// an argument that collides with a name like `test` must be quoted or
    /// attached with `=`.
    ///
    /// A token that contains whitespace is split into words. If the first word
    /// starts with `-`, every word is an argument to the preceding command
    /// (e.g. `cargo q build "--features test"`). Otherwise the token is a
    /// complete command, matching quoted CLI arguments such as
    /// `"test --features f1"`. Inside such a group, quote a value containing
    /// spaces, e.g. `'run -- "hello world"'`. An argv token starting with
    /// `-flag=` or `--flag=` keeps its entire value, including whitespace.
    pub fn parse_many<I, S>(tokens: I) -> Result<Vec<Self>, String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        Self::parse_many_with(tokens, &Subcommands::new())
    }

    /// [`Self::parse_many`] with an explicit subcommand lookup.
    pub(crate) fn parse_many_with<I, S>(tokens: I, known: &Subcommands) -> Result<Vec<Self>, String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        Self::parse(
            tokens
                .into_iter()
                .map(|token| words::split(Cow::Borrowed(token.as_ref()))),
            known,
        )
    }

    pub(crate) fn parse_owned(
        tokens: Vec<OsString>,
        known: &Subcommands,
    ) -> Result<Vec<Self>, String> {
        Self::parse(
            tokens
                .into_iter()
                .map(|token| words::split(Cow::Owned(token))),
            known,
        )
    }

    fn parse(
        tokens: impl Iterator<Item = Result<(OsString, Vec<OsString>), String>>,
        known: &Subcommands,
    ) -> Result<Vec<Self>, String> {
        let mut routines: Vec<Routine> = Vec::new();
        // All commands in a single invocation use the same Cargo executable.
        #[cfg(not(target_arch = "wasm32"))]
        let bin = Arc::new(process::cargo_bin());
        for token in tokens {
            let (name, args) = token?;
            if name.as_encoded_bytes().starts_with(b"-") || (name == "q" && args.is_empty()) {
                match routines.last_mut() {
                    Some(routine) => {
                        routine.args.push(name);
                        routine.args.extend(args);
                    }
                    None => {
                        return Err(match name.to_str() {
                            Some(s) => {
                                format!("unexpected argument '{s}': a command must come first")
                            }
                            None => "unexpected non-UTF-8 argument: a command must come first"
                                .to_string(),
                        });
                    }
                }
            } else {
                Self::check_subcommand(&name, &args, &routines, known)?;
                routines.push(Self {
                    #[cfg(not(target_arch = "wasm32"))]
                    bin: Arc::clone(&bin),
                    name,
                    args,
                });
            }
        }

        if routines.is_empty() {
            return Err("command must not be empty".to_string());
        }

        Ok(routines)
    }

    /// Reject a bare token that would start a new command but names no cargo
    /// subcommand.
    ///
    /// Only a definite answer rejects the token: when cargo could not be
    /// consulted (`None`) the token is passed through and cargo reports it
    /// itself. The first command is exempt: there the token is unambiguous,
    /// and cargo gives a better error for a bad name anyway.
    fn check_subcommand(
        name: &OsStr,
        extra: &[OsString],
        routines: &[Self],
        known: &Subcommands,
    ) -> Result<(), String> {
        let Some((last, earlier)) = routines.split_last() else {
            return Ok(());
        };
        if !matches!(known.is_known(name), Some(false)) {
            return Ok(());
        }

        let mut prefix = String::from("cargo q ");
        for routine in earlier {
            prefix.push_str(&routine.as_group(&routine.args));
            prefix.push(' ');
        }

        let mut args = last.args.clone();
        args.push(name.to_owned());
        args.extend_from_slice(extra);
        let quoted = last.as_group(&args);
        let mut message = format!(
            "error: '{}' is not a cargo subcommand\n\
             help: quote the whole command: {prefix}{quoted}",
            name.to_string_lossy()
        );
        if let Some((flag, head)) = last.args.split_last() {
            let flag = flag.to_string_lossy();
            if flag.starts_with('-') && !matches!(&*flag, "-" | "--") && !flag.contains('=') {
                let value = std::iter::once(name)
                    .chain(extra.iter().map(OsString::as_os_str))
                    .map(OsStr::to_string_lossy)
                    .collect::<Vec<_>>()
                    .join(" ");
                let value = shell_quote(&value);
                message.push_str(&format!(
                    "\nhelp: or attach the value: {prefix}{} {flag}={value}",
                    last.as_group(head)
                ));
            }
        }
        Err(message)
    }

    /// Rebuild a command for the diagnostic, preserving grouped values
    /// through both the outer shell and cargo-q's own word splitting.
    fn as_group(&self, args: &[OsString]) -> String {
        let mut text = self.name.to_string_lossy().into_owned();
        for arg in args {
            text.push(' ');
            let arg = arg.to_string_lossy();
            if arg.is_empty() || arg.contains(char::is_whitespace) || arg.starts_with(['\'', '"']) {
                let quote = if arg.contains('\'') { '"' } else { '\'' };
                text.push(quote);
                text.push_str(&arg);
                text.push(quote);
            } else {
                text.push_str(&arg);
            }
        }
        shell_quote(&text)
    }

    /// Run this routine. The executable was resolved once, when the
    /// routine was parsed, so execution strategies never need to know
    /// anything about which binary is being invoked.
    ///
    /// `color` asks the child to colorize output that is being captured for a
    /// terminal to show later (see [`crate::process::run_command`]).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn run(
        &self,
        verbose: bool,
        color: bool,
        output_cb: impl FnMut(&[u8]),
    ) -> io::Result<Termination> {
        process::run_command(
            self.bin.as_os_str(),
            std::iter::once(self.name.as_os_str()).chain(self.args.iter().map(OsString::as_os_str)),
            verbose,
            color,
            output_cb,
        )
    }
}

fn shell_quote(text: &str) -> String {
    if !text.is_empty()
        && text
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || "-_./=+".contains(ch))
    {
        return text.to_owned();
    }
    let mut quoted = String::from("\"");
    for ch in text.chars() {
        if matches!(ch, '\\' | '"' | '$' | '`') {
            quoted.push('\\');
        }
        quoted.push(ch);
    }
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_many_bare_commands() {
        let routines = Routine::parse_many(["check", "test", "run"]).unwrap();
        assert_eq!(routines.len(), 3);
        assert_eq!(routines[0].name, "check");
        assert!(routines[0].args.is_empty());
        assert_eq!(routines[1].name, "test");
        assert!(routines[1].args.is_empty());
        assert_eq!(routines[2].name, "run");
        assert!(routines[2].args.is_empty());
    }

    #[test]
    fn test_parse_many_flag_args() {
        let routines = Routine::parse_many(["build", "-r", "test", "--no-run"]).unwrap();
        assert_eq!(routines.len(), 2);
        assert_eq!(routines[0].name, "build");
        assert_eq!(routines[0].args, vec!["-r"]);
        assert_eq!(routines[1].name, "test");
        assert_eq!(routines[1].args, vec!["--no-run"]);
    }

    #[test]
    fn test_parse_many_multiple_flags() {
        let routines = Routine::parse_many(["build", "-r", "--offline", "test"]).unwrap();
        assert_eq!(routines.len(), 2);
        assert_eq!(routines[0].name, "build");
        assert_eq!(routines[0].args, vec!["-r", "--offline"]);
        assert_eq!(routines[1].name, "test");
        assert!(routines[1].args.is_empty());
    }

    #[test]
    fn test_parse_many_quoted_keeps_non_flag_args() {
        let routines = Routine::parse_many(["test --features feature1", "build", "-r"]).unwrap();
        assert_eq!(routines.len(), 2);
        assert_eq!(routines[0].name, "test");
        assert_eq!(routines[0].args, vec!["--features", "feature1"]);
        assert_eq!(routines[1].name, "build");
        assert_eq!(routines[1].args, vec!["-r"]);
    }

    #[test]
    fn grouped_commands_keep_spaces_empty_values_and_literal_paths() {
        let routines = Routine::parse_many([
            r#"run -- "hello  world" '' don't "C:\my folder\file" 'a "quote"'"#,
            "test -- --skip 'some test'",
        ])
        .unwrap();
        assert_eq!(
            routines[0].args(),
            [
                "--",
                "hello  world",
                "",
                "don't",
                r"C:\my folder\file",
                r#"a "quote""#
            ]
        );
        assert_eq!(routines[1].args(), ["--", "--skip", "some test"]);
    }

    #[test]
    fn attached_values_keep_their_shell_boundaries() {
        let routines = Routine::parse_many([
            "build",
            "--manifest-path=my project/Cargo.toml",
            "-r",
            r#"check --manifest-path="my project/Cargo.toml" -r"#,
            "test",
            r#"--features 'a b' --no-run"#,
        ])
        .unwrap();
        assert_eq!(
            routines[0].args(),
            ["--manifest-path=my project/Cargo.toml", "-r"]
        );
        assert_eq!(routines[1].args(), routines[0].args());
        assert_eq!(routines[2].args(), ["--features", "a b", "--no-run"]);
    }

    #[test]
    fn an_unclosed_inner_quote_rejects_the_whole_list() {
        for command in ["run -- 'some text", "build --features=\"foo"] {
            let err = Routine::parse_many(["check", command]).unwrap_err();
            assert!(err.contains("unclosed"), "{err}");
        }
    }

    #[test]
    fn a_separator_cannot_take_an_attached_value() {
        let err = Routine::parse_many_with(["run", "--", "hello"], &Subcommands::with_names(&[]))
            .unwrap_err();
        assert!(!err.contains("--="), "{err}");
        assert!(err.contains(r#""run -- hello""#), "{err}");
    }

    #[test]
    fn test_parse_many_leading_flag_is_error() {
        let err = Routine::parse_many(["-r", "test"]).unwrap_err();
        assert!(err.contains("-r"));
        let err = Routine::parse_many(["-r --offline", "test"]).unwrap_err();
        assert!(err.contains("-r"), "{err}");
    }

    #[test]
    fn quoted_flags_attach_to_the_previous_command() {
        let routines = Routine::parse_many(["build", "-r --offline", "test"]).unwrap();
        assert_eq!(routines.len(), 2);
        assert_eq!(routines[0].name, "build");
        assert_eq!(routines[0].args, vec!["-r", "--offline"]);
        assert_eq!(routines[1].name, "test");
        assert!(routines[1].args.is_empty());
    }

    #[test]
    fn unknown_bare_token_is_rejected_with_a_hint() {
        let known = Subcommands::with_names(&["check"]);
        let err = Routine::parse_many_with(["build", "--features", "f1"], &known).unwrap_err();
        assert!(err.contains("'f1'"), "{err}");
        assert!(err.contains("cargo q \"build --features f1\""), "{err}");
        assert!(err.contains("cargo q build --features=f1"), "{err}");
    }

    #[test]
    fn hints_preserve_the_preceding_command_and_its_argument_boundaries() {
        let err = Routine::parse_many_with(
            [r#"run -- "hello world" ''"#, "build", "--features", "f1"],
            &Subcommands::with_names(&[]),
        )
        .unwrap_err();
        assert!(
            err.contains(r#"cargo q "run -- 'hello world' ''" "build --features f1""#),
            "{err}"
        );
    }

    #[test]
    fn hint_uses_the_full_invoked_command() {
        let known = Subcommands::with_names(&["check", "r"]);
        let err = Routine::parse_many_with(["r", "-p", "oven"], &known).unwrap_err();
        assert_eq!(
            err,
            "error: 'oven' is not a cargo subcommand\n\
             help: quote the whole command: cargo q \"r -p oven\"\n\
             help: or attach the value: cargo q r -p=oven"
        );

        let err = Routine::parse_many_with(["check", "r", "-p", "oven"], &known).unwrap_err();
        assert!(err.contains("cargo q check \"r -p oven\""), "{err}");
        assert!(err.contains("cargo q check r -p=oven"), "{err}");

        let err = Routine::parse_many_with(["r", "-p", "oven extra"], &known).unwrap_err();
        assert!(err.contains("cargo q \"r -p oven extra\""), "{err}");
        assert!(err.contains("cargo q r -p=\"oven extra\""), "{err}");
    }

    /// `cargo q run oven`: `oven` is read as a new command, so the hint names
    /// the command it was probably meant to accompany. With no flag to attach
    /// to, only the quoted form is offered.
    #[test]
    fn hint_quotes_the_command_the_token_belongs_to() {
        let known = Subcommands::with_names(&["check"]);
        let err = Routine::parse_many_with(["run", "oven"], &known).unwrap_err();
        assert_eq!(
            err,
            "error: 'oven' is not a cargo subcommand\n\
             help: quote the whole command: cargo q \"run oven\""
        );
    }

    #[test]
    fn discovered_subcommand_starts_a_new_command() {
        let known = Subcommands::with_names(&["nextest"]);
        let routines = Routine::parse_many_with(["check", "nextest"], &known).unwrap();
        assert_eq!(routines.len(), 2);
        assert_eq!(routines[1].name, "nextest");
    }

    #[test]
    fn first_command_is_not_validated() {
        let known = Subcommands::with_names(&[]);
        let routines = Routine::parse_many_with(["totally-unknown"], &known).unwrap();
        assert_eq!(routines.len(), 1);
        assert_eq!(routines[0].name, "totally-unknown");
    }

    #[test]
    fn undetermined_lookup_passes_the_token_through() {
        let known = Subcommands::undetermined();
        let routines = Routine::parse_many_with(["build", "some-third-party"], &known).unwrap();
        assert_eq!(routines.len(), 2);
        assert_eq!(routines[1].name, "some-third-party");
    }

    #[test]
    fn quoted_command_name_is_validated() {
        let known = Subcommands::with_names(&["check"]);
        let err = Routine::parse_many_with(["check", "nope -r"], &known).unwrap_err();
        assert!(err.contains("'nope'"), "{err}");

        let routines = Routine::parse_many_with(["check", "test -r"], &known).unwrap();
        assert_eq!(routines.len(), 2);
        assert_eq!(routines[1].name, "test");
        assert_eq!(routines[1].args, vec!["-r"]);
    }

    #[test]
    fn test_parse_many_empty_is_error() {
        Routine::parse_many(Vec::<&str>::new()).unwrap_err();
        Routine::parse_many([""]).unwrap_err();
        Routine::parse_many(["   "]).unwrap_err();
    }

    #[cfg(unix)]
    #[test]
    fn preserves_non_utf8_arguments() {
        use std::os::unix::ffi::OsStringExt;

        let arg = OsString::from_vec(vec![b'-', 0xff]);
        let routines = Routine::parse_many([OsString::from("test"), arg.clone()]).unwrap();
        assert_eq!(routines[0].args, vec![arg]);
    }
}
