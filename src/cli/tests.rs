use super::help::Help;
use super::*;
use crate::routine::Routine;
use crate::subcommand::Subcommands;
use std::ffi::OsString;

/// The arguments as the parser takes them.
fn os_args(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}

/// What the arguments ask cargo-q to do.
fn parse_outcome(args: &[&str]) -> Outcome {
    Cli::parse_from(os_args(args)).expect("the arguments parse")
}

/// The parsed command line.
fn parse_args(args: &[&str]) -> Cli {
    match parse_outcome(args) {
        Outcome::Run(cli) => cli,
        other => panic!("the arguments ask for something else: {other:?}"),
    }
}

/// The error the arguments are rejected with.
fn parse_error(args: &[&str]) -> ParseError {
    Cli::parse_from(os_args(args)).expect_err("the arguments are rejected")
}

#[test]
fn hyphen_values_are_captured() {
    let cli = parse_args(&["build", "-r", "test", "--no-run"]);
    assert_eq!(
        cli.commands,
        ["build", "-r", "test", "--no-run"].map(OsString::from)
    );
    assert!(!cli.parallel());
    assert!(!cli.verbose());

    let routines = Routine::parse_many(&cli.commands).unwrap();
    assert_eq!(routines.len(), 2);
    assert_eq!(routines[0].to_string(), "cargo build -r");
    assert_eq!(routines[1].to_string(), "cargo test --no-run");
}

#[test]
fn flags_before_commands_still_work() {
    let cli = parse_args(&["-p", "-v", "build", "-r"]);
    assert!(cli.parallel());
    assert!(cli.verbose());
    assert_eq!(cli.commands, ["build", "-r"].map(OsString::from));
}

#[test]
fn run_control_flags_default_to_off() {
    let cli = parse_args(&["check"]);
    assert!(!cli.keep_going(), "cargo-q stops at the first failure");
    assert!(!cli.dry_run());
}

#[test]
fn run_control_flags_are_accepted() {
    let cli = parse_args(&["-k", "-n", "check", "test"]);
    assert!(cli.keep_going());
    assert!(cli.dry_run());
    assert_eq!(cli.commands, ["check", "test"].map(OsString::from));

    let cli = parse_args(&["--keep-going", "--dry-run", "check"]);
    assert!(cli.keep_going());
    assert!(cli.dry_run());
}

/// A flag only belongs to cargo-q before the first command; after it, the
/// parser hands every `-` token to the preceding cargo command.
#[test]
fn a_flag_after_a_command_is_not_a_cargo_q_flag() {
    let cli = parse_args(&["check", "--dry-run"]);
    assert!(!cli.dry_run());
    assert_eq!(cli.commands, ["check", "--dry-run"].map(OsString::from));
}

#[test]
fn no_fancy_is_accepted() {
    let cli = parse_args(&["--no-fancy", "check"]);
    assert!(cli.no_fancy());

    let cli = parse_args(&["check"]);
    assert!(!cli.no_fancy(), "the overprinting console is the default");
}

/// Short options can be written together: `-pn` is `-p -n`.
#[test]
fn short_options_can_be_clustered() {
    let cli = parse_args(&["-pn", "check"]);
    assert!(cli.parallel());
    assert!(cli.dry_run());
    assert_eq!(cli.commands, ["check"].map(OsString::from));
}

/// An option cargo-q does not know is a command that comes before any
/// command: the routine parser is the one to report that.
#[test]
fn an_unknown_option_starts_the_commands() {
    let cli = parse_args(&["--bogus", "check"]);
    assert_eq!(cli.commands, ["--bogus", "check"].map(OsString::from));
}

#[test]
fn a_duplicate_option_is_an_error() {
    let err = parse_error(&["-n", "-n", "check"]);
    assert!(matches!(err, ParseError::DuplicateOption { .. }), "{err:?}");
}

#[test]
fn no_command_is_an_error() {
    let err = parse_error(&["-v"]);
    assert!(matches!(err, ParseError::NoCommand { .. }), "{err:?}");
}

#[test]
fn help_is_asked_for() {
    let outcome = parse_outcome(&["--help"]);
    assert!(matches!(outcome, Outcome::Help(Help::Long)), "{outcome:?}");

    let outcome = parse_outcome(&["-h"]);
    assert!(matches!(outcome, Outcome::Help(Help::Short)), "{outcome:?}");
}

#[test]
fn the_version_is_asked_for() {
    for args in [&["--version"][..], &["-V"][..]] {
        let outcome = parse_outcome(args);
        assert!(matches!(outcome, Outcome::Version), "{outcome:?}");
    }
}

/// Cargo runs a subcommand as `cargo-q q ...`, so the name of the
/// subcommand is not part of the command line the user wrote.
#[test]
fn the_cargo_subcommand_name_is_dropped() {
    let args = Cli::command_line(os_args(&["cargo-q", "q", "build"]));
    assert_eq!(args, ["build"].map(OsString::from));
}

#[test]
fn only_the_leading_subcommand_marker_is_removed() {
    let known = Subcommands::with_names(&[]);
    for argv in [
        vec!["cargo-q", "q", "run", "--", "q"],
        vec!["cargo-q", "run", "--", "q"],
    ] {
        let Outcome::Run(cli) = Cli::try_parse_from(argv).unwrap() else {
            panic!()
        };
        let routines = cli.into_routines_with(&known).unwrap();
        assert_eq!(routines.len(), 1);
        assert_eq!(routines[0].args(), ["--", "q"]);
    }
    let cli = parse_args(&["q"]);
    assert!(cli.routines_with(&known).is_err());
}

#[test]
fn strict_checks_both_split_paths_without_reinterpreting_flags() {
    let known = Subcommands::with_names(&["my-plugin"]);
    for (flag, name) in [("--test", "build"), ("-p", "my-plugin"), ("--", "clean")] {
        let cli = parse_args(&["--strict", "test", flag, name]);
        assert!(cli.strict());
        let err = cli.routines_with(&known).unwrap_err();
        assert!(err.contains(name) && err.contains(flag), "{err}");
        assert_eq!(cli.into_routines_with(&known).unwrap_err(), err);
    }
    let cli = parse_args(&[
        "--strict",
        "run -- clean",
        "build",
        "--features=test",
        "clippy",
        "--",
        "-Dwarnings",
        "test",
    ]);
    assert_eq!(cli.routines_with(&known).unwrap().len(), 4);
    assert!(!parse_args(&["check", "--strict"]).strict());
}

/// A flag takes no value: `-p=1` is a mistake, not a command.
#[test]
fn a_value_for_a_flag_is_an_error() {
    match parse_error(&["-p=1", "build"]) {
        ParseError::UnexpectedValue { option, value, .. } => {
            assert_eq!(option, "-p");
            assert_eq!(value, OsString::from("1"));
        }
        other => panic!("unexpected error: {other:?}"),
    }
}

/// Everything after `--` belongs to cargo, options included.
#[test]
fn everything_after_a_double_dash_belongs_to_cargo() {
    let cli = parse_args(&["--", "--dry-run", "build"]);
    assert!(!cli.dry_run());
    assert_eq!(cli.commands, ["--dry-run", "build"].map(OsString::from));
}

#[test]
fn repeat_is_absent_by_default() {
    let cli = parse_args(&["check"]);
    assert_eq!(cli.repeat(), None);
}

/// The value can be written with an `=` or with a space.
#[test]
fn repeat_is_accepted_before_the_commands() {
    let cli = parse_args(&["--repeat", "3", "check", "test"]);
    assert_eq!(cli.repeat(), Some(3));
    assert_eq!(cli.commands, ["check", "test"].map(OsString::from));

    let cli = parse_args(&["--repeat=3", "check"]);
    assert_eq!(cli.repeat(), Some(3));
    assert_eq!(cli.commands, ["check"].map(OsString::from));
}

/// Zero rounds would run nothing at all, which is not what asking for
/// a repeat means.
#[test]
fn repeat_rejects_zero_rounds() {
    match parse_error(&["--repeat", "0", "check"]) {
        ParseError::InvalidValue {
            option,
            value,
            reason,
        } => {
            assert_eq!(option, Flag::Repeat);
            assert_eq!(value, OsString::from("0"));
            assert_eq!(reason, "a run needs at least one round");
        }
        other => panic!("unexpected error: {other:?}"),
    }
}

/// A round count that is not a number is a mistake, not a command.
#[test]
fn repeat_rejects_a_value_that_is_not_a_number() {
    let err = parse_error(&["--repeat=abc", "check"]);
    assert!(
        matches!(
            err,
            ParseError::InvalidValue {
                option: Flag::Repeat,
                ..
            }
        ),
        "{err:?}"
    );
}

/// The count is a `u32`: more rounds than that is a count no run sits
/// through.
#[test]
fn repeat_counts_rounds_in_a_u32() {
    let count = u32::MAX.to_string();
    let cli = parse_args(&["--repeat", &count, "check"]);
    assert_eq!(cli.repeat(), Some(u32::MAX));

    let count = (u64::from(u32::MAX) + 1).to_string();
    let err = parse_error(&["--repeat", &count, "check"]);
    assert!(
        matches!(
            err,
            ParseError::InvalidValue {
                option: Flag::Repeat,
                ..
            }
        ),
        "{err:?}"
    );
}

/// A round count that is not there is a mistake, not a command: the
/// option after it is one of cargo-q's, not the value.
#[test]
fn repeat_without_a_value_is_an_error() {
    for args in [&["--repeat"][..], &["--repeat", "--dry-run", "check"][..]] {
        let err = parse_error(args);
        assert!(
            matches!(
                err,
                ParseError::MissingValue {
                    option: Flag::Repeat
                }
            ),
            "{err:?}"
        );
    }
}

/// An option cargo-q does not know is a value, the way the arguments
/// after the first command are.
#[test]
fn an_unknown_option_is_a_round_count() {
    match parse_error(&["--repeat", "--bogus", "check"]) {
        ParseError::InvalidValue {
            option,
            value,
            reason,
        } => {
            assert_eq!(option, Flag::Repeat);
            assert_eq!(value, OsString::from("--bogus"));
            assert_eq!(reason, "`--bogus` is not a number of rounds");
        }
        other => panic!("unexpected error: {other:?}"),
    }
}

/// The rounds run one after another, so there is nothing for
/// `--parallel` to do.
#[test]
fn repeat_conflicts_with_parallel() {
    // The option that was given first is the one the error names first.
    let cases = [
        (
            &["--repeat", "3", "-p", "check"][..],
            Flag::Repeat,
            Flag::Parallel,
        ),
        (
            &["-p", "--repeat", "3", "check"][..],
            Flag::Parallel,
            Flag::Repeat,
        ),
    ];
    for (args, first, second) in cases {
        match parse_error(args) {
            ParseError::Conflict {
                first: given_first,
                second: given_second,
                ..
            } => {
                assert_eq!(given_first, first);
                assert_eq!(given_second, second);
            }
            other => panic!("unexpected error: {other:?}"),
        }
    }

    // The default is not a conflict: `--parallel` alone still works.
    let cli = parse_args(&["-p", "check"]);
    assert!(cli.parallel());
    assert_eq!(cli.repeat(), None);
}

/// A repeat count that is given twice is a mistake.
#[test]
fn a_repeat_given_twice_is_an_error() {
    let err = parse_error(&["--repeat", "3", "--repeat", "4", "check"]);
    assert!(
        matches!(
            err,
            ParseError::DuplicateOption {
                option: Flag::Repeat
            }
        ),
        "{err:?}"
    );
}

#[test]
fn a_repeat_after_a_command_is_not_a_cargo_q_flag() {
    let cli = parse_args(&["check", "--repeat", "3"]);
    assert_eq!(cli.repeat(), None);
    assert_eq!(cli.commands, ["check", "--repeat", "3"].map(OsString::from));
}

#[test]
fn parse_full_argv_with_explicit_subcommands() {
    let argv = os_args(&["cargo", "q", "-kn", "--repeat", "3", "check", "nextest run"]);
    let Outcome::Run(cli) = Cli::try_parse_from(argv).unwrap() else {
        panic!("expected commands");
    };
    assert_eq!(
        cli.given_options().collect::<Vec<_>>(),
        ["--keep-going", "--dry-run", "--repeat 3"]
    );
    let options = cli.options();
    assert!(options.keep_going && options.dry_run);
    assert_eq!(options.repeat, 3);
    assert!(cli.routines_with(&Subcommands::with_names(&[])).is_err());
    let routines = cli
        .routines_with(&Subcommands::with_names(&["nextest"]))
        .unwrap();
    assert_eq!(routines[1].name(), "nextest");
    assert_eq!(routines[1].args(), os_args(&["run"]));
}

#[test]
fn parse_full_argv_returns_diagnostics_without_exiting() {
    let error = Cli::try_parse_from(os_args(&["cargo-q", "--repeat", "0", "check"])).unwrap_err();
    assert!(error.contains("at least one round"), "{error}");
}

#[test]
fn clustered_options_keep_the_original_token_and_error_order() {
    let Outcome::Run(cli) = Cli::try_parse_from(["cargo-q", "-vx=1", "check"]).unwrap() else {
        panic!("expected commands");
    };
    assert!(cli.verbose());
    let error = cli
        .into_routines_with(&Subcommands::with_names(&[]))
        .unwrap_err();
    assert_eq!(
        error,
        "unexpected argument '-vx=1': a command must come first"
    );

    let error = Cli::try_parse_from(["cargo-q", "-kn=a=b", "check"]).unwrap_err();
    assert!(error.contains("unexpected value 'a=b' for '-n'"), "{error}");
    assert!(
        error.contains("Usage: cargo-q --keep-going --dry-run <COMMANDS>..."),
        "{error}"
    );
    assert!(matches!(
        Cli::try_parse_from(["cargo-q", "-vh=1"]),
        Ok(Outcome::Help(Help::Short))
    ));
}

#[test]
fn repeat_looks_at_the_first_option_of_the_next_token() {
    for next in ["--", "-vx", "--no-fancy=1", "--repeat=2"] {
        let error = Cli::try_parse_from(["cargo-q", "--repeat", next, "check"]).unwrap_err();
        assert!(error.contains("a value is required"), "{next}: {error}");
    }
    let error = Cli::try_parse_from(["cargo-q", "--repeat=3", "--repeat="]).unwrap_err();
    assert!(error.contains("cannot be used multiple times"), "{error}");
}

#[test]
fn owned_and_borrowed_commands_keep_the_same_boundaries() {
    let argv = [
        "cargo",
        "q",
        "-kn",
        "--repeat=3",
        "--",
        "build",
        "--features=one two=three",
        "--target-dir=项目 文件",
        "nextest\u{3000}run --filter='测试 测试' ''",
    ];
    let Outcome::Run(cli) = Cli::try_parse_from(argv).unwrap() else {
        panic!("expected commands");
    };
    let known = Subcommands::with_names(&["nextest"]);
    let borrowed = cli.routines_with(&known).unwrap();
    let owned = cli.into_routines_with(&known).unwrap();
    for commands in [borrowed, owned] {
        assert_eq!(commands.len(), 2);
        assert_eq!(commands[0].name(), "build");
        assert_eq!(
            commands[0].args(),
            ["--features=one two=three", "--target-dir=项目 文件"]
        );
        assert_eq!(commands[1].name(), "nextest");
        assert_eq!(commands[1].args(), ["run", "--filter=测试 测试", ""]);
    }
}

#[cfg(unix)]
#[test]
fn owned_arguments_preserve_non_utf8_bytes_and_spaces() {
    use std::os::unix::ffi::OsStringExt;

    let arg = OsString::from_vec(b"--path=one \xff two".to_vec());
    let argv = [
        OsString::from("cargo-q"),
        OsString::from("run"),
        arg.clone(),
    ];
    let Outcome::Run(cli) = Cli::try_parse_from(argv).unwrap() else {
        panic!("expected commands");
    };
    let commands = cli
        .into_routines_with(&Subcommands::with_names(&[]))
        .unwrap();
    assert_eq!(commands[0].args(), [arg]);
}
