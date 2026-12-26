//! Commands that are more than one request, or none.

mod completions;
mod mcp;
mod raw;

use clap::{ArgMatches, Command};
use zettel_ops::Catalog;

use crate::output::Form;
use crate::problem::Problem;

/// Routes that no command of their own reaches, and what does. A redirect is for browsers only, so it is
/// not here.
#[cfg(test)]
pub(crate) const INSTEAD: [(&str, Instead); 1] = [("watch_events", Instead::Nothing)];

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Instead {
    /// It opens a WebSocket, which no command does yet.
    Nothing,
}

pub(crate) fn commands() -> [Command; 3] {
    [raw::command(), mcp::command(), completions::command()]
}

pub(crate) async fn run(
    name: &str,
    catalog: &Catalog,
    matches: &ArgMatches,
    form: Form,
) -> Result<(), Problem> {
    match name {
        "mcp" => mcp::run(catalog, matches).await,
        "raw" => raw::run(catalog, matches, form).await,
        "completions" => completions::run(catalog, matches),
        other => Err(Problem::usage(format!("there is no command {other}"))),
    }
}
