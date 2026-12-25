//! Run with cargo q --no-fancy -v "bench --bench parse".
//! Measure owned argv (as received from the OS) without subprocesses or I/O.

use cargo_q::{Cli, Outcome, Subcommands};
use std::ffi::OsString;
use std::hint::black_box;
use std::time::Instant;

fn measure<T>(argv: &[OsString], parse: impl Fn(Vec<OsString>) -> T) -> f64 {
    // Prepare arguments before timing and keep the parsed results alive until
    // the batch ends. Limit the working set for long command lines.
    let batch = (4096 / argv.len()).min(512);
    let mut samples = Vec::new();
    for _ in 0..51 {
        let input = vec![argv.to_vec(); batch];
        let mut output = Vec::with_capacity(batch);
        let start = Instant::now();
        for args in input {
            output.push(parse(black_box(args)));
        }
        samples.push(start.elapsed().as_nanos() as f64 / batch as f64);
        black_box(output);
    }
    samples.sort_unstable_by(f64::total_cmp);
    samples[samples.len() / 2]
}

fn main() {
    let known = Subcommands::with_names(&[]);
    let features: Vec<_> = (0..384).map(|i| format!("feature{i}")).collect();
    let long_value = format!("--features={}", features.join(","));
    let mut many = vec!["cargo", "q", "-n"];
    for _ in 0..32 {
        many.extend(["build", "--release", "test", "--no-run"]);
    }
    println!("median ns/parse       options    options + routines");
    for (name, args) in [
        ("simple", &["cargo", "q", "check", "test"][..]),
        (
            "ci",
            &[
                "cargo",
                "q",
                "--no-fancy",
                "fmt",
                "--check",
                "clippy --all-targets -- -D warnings",
                "check",
                "test",
            ],
        ),
        (
            "repeat",
            &["cargo", "q", "-kn", "--repeat", "3", "check", "test"],
        ),
        (
            "quoted",
            &[
                "cargo",
                "q",
                "-v",
                r#"run -- "hello world" ''"#,
                "test -- --skip 'some test'",
            ],
        ),
        ("long value", &["cargo", "q", "build", &long_value]),
        ("64 commands", &many),
    ] {
        let argv: Vec<_> = args.iter().map(OsString::from).collect();
        let options = measure(&argv, |args| Cli::try_parse_from(args).unwrap());
        let full = measure(&argv, |args| {
            let Outcome::Run(cli) = Cli::try_parse_from(args).unwrap() else {
                unreachable!()
            };
            (cli.options(), cli.into_routines_with(&known).unwrap())
        });
        println!("{name:18} {options:10.1} {full:18.1}");
    }
}
