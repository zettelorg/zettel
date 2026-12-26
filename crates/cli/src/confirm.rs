//! The question before something that cannot be taken back.

use clap::ArgMatches;

use crate::arguments::YES;
use crate::problem::Problem;
use crate::terminal;

/// Goes on only if somebody agrees: at the terminal, or with `--yes` before.
pub(crate) fn agreed(matches: &ArgMatches, what: &str) -> Result<(), Problem> {
    if matches.get_flag(YES) {
        return Ok(());
    }
    if !terminal::is_there() {
        return Err(Problem::usage(
            "this cannot be taken back, and there is nobody to ask here: say --yes to do it",
        ));
    }
    if terminal::agrees(&format!("{what}\nGo on?"))? {
        return Ok(());
    }
    Err(Problem::Declined)
}
