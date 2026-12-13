//! Split a single argument after the user's shell has removed its outer quotes.

use std::ffi::{OsStr, OsString};

pub(super) fn split(token: &OsStr) -> Result<(OsString, Vec<OsString>), String> {
    let Some(text) = token.to_str() else {
        return Ok((token.to_owned(), Vec::new()));
    };
    let mut words = text.split_whitespace();
    let first = words.next().ok_or("command must not be empty")?;

    // The shell already grouped --path="a b" into one argument. Splitting
    // it again would turn the second half of the value into another argument.
    if text.starts_with('-') && first.contains('=') {
        return Ok((token.to_owned(), Vec::new()));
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
    let mut quote = None;
    let mut started = false;
    for ch in text.chars() {
        match quote {
            Some(end) if ch == end => quote = None,
            Some(_) => word.push(ch),
            None if ch.is_whitespace() => {
                if started {
                    args.push(OsString::from(std::mem::take(&mut word)));
                    started = false;
                }
                continue;
            }
            None if matches!(ch, '\'' | '"') && (!started || word.ends_with('=')) => {
                quote = Some(ch);
            }
            None => word.push(ch),
        }
        started = true;
    }
    if let Some(ch) = quote {
        return Err(format!("error: unclosed {ch} in grouped command"));
    }
    if started {
        args.push(word.into());
    }
    Ok(args)
}
