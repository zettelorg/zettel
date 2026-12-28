//! Commands that are more than one request, or none.

mod about;
mod completions;
mod login;
mod mcp;
mod raw;
mod replace;
mod whoami;

use clap::{ArgMatches, Command};
use zettel_ops::Catalog;

use crate::output::Form;
use crate::problem::Problem;

/// Routes without a command of their own, and why. A redirect is for browsers only, so it is not here.
pub(crate) const INSTEAD: [(&str, Instead); 8] = [
    ("download_file", Instead::Nothing),
    ("download_public_file", Instead::Nothing),
    ("end_current_session", Instead::Command("logout")),
    ("open_page_socket", Instead::Nothing),
    ("start_session", Instead::Command("login")),
    ("upload_file", Instead::Nothing),
    ("upload_import", Instead::Nothing),
    ("watch_events", Instead::Nothing),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Instead {
    /// This command calls it and does the rest as well: it keeps the session, or forgets it.
    Command(&'static str),
    /// It opens a WebSocket, answers with a stream of events, or takes or gives the bytes of a file. No command
    /// does any of that yet.
    Nothing,
}

pub(crate) fn commands() -> [Command; 6] {
    [
        login::login_command(),
        login::logout_command(),
        whoami::command(),
        raw::command(),
        mcp::command(),
        completions::command(),
    ]
}

pub(crate) async fn run(
    name: &str,
    catalog: &Catalog,
    matches: &ArgMatches,
    form: Form,
) -> Result<(), Problem> {
    match name {
        "login" => login::login(catalog, matches, form).await,
        "logout" => login::logout(catalog, matches).await,
        "whoami" => whoami::run(catalog, matches, form).await,
        "mcp" => mcp::run(catalog, matches).await,
        "raw" => raw::run(catalog, matches, form).await,
        "completions" => completions::run(catalog, matches),
        other => Err(Problem::usage(format!("there is no command {other}"))),
    }
}
