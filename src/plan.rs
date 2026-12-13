use crate::options::Options;
use crate::routine::Routine;

/// Format the output of `--dry-run` without executing any commands.
#[must_use]
pub fn plan(routines: &[Routine], options: Options) -> String {
    use std::fmt::Write as _;

    let mode = if options.parallel {
        "in parallel"
    } else {
        "sequentially"
    };

    // The rounds are named only when there are more than one: "2
    // command(s), sequentially:" reads better than "2 command(s) x 1
    // rounds, sequentially:".
    let rounds = match options.repeat.max(1) {
        1 => String::new(),
        rounds => format!(" x {rounds} rounds"),
    };

    let mut text = format!("{} command(s){rounds}, {mode}:\n", routines.len());
    for routine in routines {
        writeln!(text, "  {routine}").expect("writing to a String cannot fail");
    }
    text
}
