//! Convert native parser results to the terminal's JSON format.

use cargo_q::{Cli, Options, Outcome, Routine, Subcommands, USAGE_EXIT_CODE};
use std::ffi::OsString;

#[derive(Default)]
struct Inspection {
    options: Vec<String>,
    settings: Options,
    commands: Vec<Routine>,
    plan: Option<String>,
    warning: Option<String>,
    help: Option<&'static str>,
    version: Option<&'static str>,
    error: Option<String>,
    exit_code: Option<i32>,
}

pub(super) fn inspect(argv: Vec<OsString>, known: &Subcommands) -> String {
    let mut result = Inspection::default();
    match Cli::try_parse_from(argv) {
        Ok(Outcome::Help(help)) => {
            result.help = Some(help.text());
            result.exit_code = Some(0);
        }
        Ok(Outcome::Version) => {
            result.version = Some(cargo_q::VERSION);
            result.exit_code = Some(0);
        }
        Err(message) => {
            result.error = Some(message);
            result.exit_code = Some(USAGE_EXIT_CODE);
        }
        Ok(Outcome::Run(cli)) => {
            result.options = cli.given_options().collect();
            result.settings = cli.options();
            match cli.into_routines_with(known) {
                Ok(commands) => {
                    let (settings, warning) = result.settings.supported();
                    result.settings = settings;
                    let mut messages: Vec<_> = Routine::ambiguities(&commands)
                        .map(|message| format!("warning: {message}"))
                        .collect();
                    messages.extend(warning.map(str::to_owned));
                    if !messages.is_empty() {
                        result.warning = Some(messages.join("\n"));
                    }
                    result.plan = Some(cargo_q::plan(&commands, result.settings));
                    result.commands = commands;
                }
                Err(message) => {
                    result.error = Some(message);
                    result.exit_code = Some(1);
                }
            }
        }
    }
    to_json(&result)
}

/// The inspection, as JSON.
fn to_json(inspection: &Inspection) -> String {
    let mut json = String::from("{\"options\":[");
    for (index, option) in inspection.options.iter().enumerate() {
        if index > 0 {
            json.push(',');
        }
        json.push('"');
        escape(&mut json, option);
        json.push('"');
    }

    json.push_str("],\"commands\":[");
    for (index, command) in inspection.commands.iter().enumerate() {
        if index > 0 {
            json.push(',');
        }
        json.push_str("{\"name\":\"");
        escape(&mut json, &command.name().to_string_lossy());
        json.push_str("\",\"args\":[");
        for (index, arg) in command.args().iter().enumerate() {
            if index > 0 {
                json.push(',');
            }
            json.push('"');
            escape(&mut json, &arg.to_string_lossy());
            json.push('"');
        }
        json.push_str("]}");
    }

    let settings = &inspection.settings;
    json.push_str(&format!(
        "],\"settings\":{{\"verbose\":{},\"parallel\":{},\"keepGoing\":{},\"dryRun\":{},\"noFancy\":{},\"timings\":{},\"repeat\":{}}}",
        settings.verbose,
        settings.parallel,
        settings.keep_going,
        settings.dry_run,
        !settings.fancy,
        settings.timings,
        settings.repeat,
    ));

    json.push_str(",\"plan\":");
    string_or_null(&mut json, inspection.plan.as_deref());
    json.push_str(",\"exitCode\":");
    match inspection.exit_code {
        Some(code) => json.push_str(&code.to_string()),
        None => json.push_str("null"),
    }
    json.push_str(",\"warning\":");
    string_or_null(&mut json, inspection.warning.as_deref());
    json.push_str(",\"error\":");
    string_or_null(&mut json, inspection.error.as_deref());
    json.push_str(",\"help\":");
    string_or_null(&mut json, inspection.help);
    json.push_str(",\"version\":");
    string_or_null(&mut json, inspection.version);

    json.push('}');
    json
}

/// A JSON string, or `null`.
fn string_or_null(json: &mut String, text: Option<&str>) {
    match text {
        Some(text) => {
            json.push('"');
            escape(json, text);
            json.push('"');
        }
        None => json.push_str("null"),
    }
}

/// Write a string into a JSON string, without the quotes around it.
fn escape(json: &mut String, text: &str) {
    for character in text.chars() {
        match character {
            '"' => json.push_str("\\\""),
            '\\' => json.push_str("\\\\"),
            '\n' => json.push_str("\\n"),
            '\r' => json.push_str("\\r"),
            '\t' => json.push_str("\\t"),
            '\u{08}' => json.push_str("\\b"),
            '\u{0c}' => json.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                json.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => json.push(c),
        }
    }
}
