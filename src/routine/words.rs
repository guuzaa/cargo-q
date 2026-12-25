//! Split a single argument after the user's shell has removed its outer quotes.

use std::borrow::Cow;
use std::ffi::{OsStr, OsString};

pub(super) fn split(token: Cow<'_, OsStr>) -> Result<(OsString, Vec<OsString>), String> {
    let bytes = token.as_encoded_bytes();
    if bytes.is_empty() {
        return Err("command must not be empty".into());
    }

    // Plain ASCII words need no splitting. Once a flag has an attached
    // value the shell has already grouped it, even if it contains spaces.
    for &byte in bytes {
        match byte {
            b'=' if bytes[0] == b'-' => break,
            b'!'..=b'~' => {}
            _ => return split_group(token),
        }
    }
    Ok((token.into_owned(), Vec::new()))
}

/// Whitespace may be Unicode. Invalid OS strings always stay intact.
fn split_group(token: Cow<'_, OsStr>) -> Result<(OsString, Vec<OsString>), String> {
    let Some(text) = token.to_str() else {
        return Ok((token.into_owned(), Vec::new()));
    };
    let mut words = text.split_whitespace();
    let first = words.next().ok_or("command must not be empty")?;

    // The shell already grouped --path="a b" into one argument. Splitting
    // it again would turn the second half of the value into another argument.
    if text.starts_with('-') && first.contains('=') {
        return Ok((token.into_owned(), Vec::new()));
    }

    let args = if text.contains(['\'', '"']) {
        arguments(&text.trim_start()[first.len()..])?
    } else {
        words.map(OsString::from).collect()
    };
    Ok((first.into(), args))
}

/// Quotes inside a grouped command can start a value or follow an equals
/// sign. Apostrophes inside words and backslashes in paths stay literal.
fn arguments(text: &str) -> Result<Vec<OsString>, String> {
    let mut args = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if ch.is_whitespace() {
            if started {
                args.push(OsString::from(std::mem::take(&mut word)));
                started = false;
            }
            continue;
        }
        if matches!(ch, '\'' | '"') && (!started || word.ends_with('=')) {
            let Some((value, rest)) = chars.as_str().split_once(ch) else {
                return Err(format!("error: unclosed {ch} in grouped command"));
            };
            word.push_str(value);
            chars = rest.chars();
        } else {
            word.push(ch);
        }
        started = true;
    }
    if started {
        args.push(word.into());
    }
    Ok(args)
}
