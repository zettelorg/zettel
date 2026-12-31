//! Commands that are more than one request, or none.

mod about;
mod completions;
mod export;
mod import;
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
pub(crate) const INSTEAD: [(&str, Instead); 25] = [
    ("change_public_link", Instead::Browser),
    ("create_public_link", Instead::Browser),
    ("download_file", Instead::Nothing),
    ("download_page_export", Instead::Command("export")),
    ("download_public_file", Instead::Browser),
    ("download_rows", Instead::Nothing),
    ("download_space_export", Instead::Command("export")),
    ("download_workspace_export", Instead::Command("export")),
    ("end_current_session", Instead::Command("logout")),
    ("get_public_page", Instead::Browser),
    ("list_page_public_links", Instead::Browser),
    ("list_public_links", Instead::Browser),
    ("list_public_pages", Instead::Browser),
    ("open_page_socket", Instead::Nothing),
    ("open_public_link", Instead::Browser),
    ("read_public_link_address", Instead::Browser),
    ("renew_public_link", Instead::Browser),
    ("revoke_page_public_links", Instead::Browser),
    ("revoke_public_link", Instead::Browser),
    ("set_public_links", Instead::Browser),
    ("start_session", Instead::Command("login")),
    ("take_public_link", Instead::Browser),
    ("upload_file", Instead::Nothing),
    ("upload_import", Instead::Command("import")),
    ("watch_events", Instead::Nothing),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Instead {
    /// This command calls it and does the rest as well: it keeps the session or forgets it, or writes a file.
    Command(&'static str),
    /// It opens a WebSocket, answers with a stream of events, or takes or gives the bytes of a file. No command
    /// does any of that yet.
    Nothing,
    /// It is about public links. A person makes and ends them in a browser, where the address of one is shown to
    /// them and to no program, and their secret must not be typed as an argument, where the history of the shell
    /// keeps it.
    Browser,
}

pub(crate) fn commands() -> [Command; 8] {
    [
        export::command(),
        import::command(),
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
        "export" => export::run(catalog, matches, form).await,
        "import" => import::run(catalog, matches, form).await,
        "login" => login::login(catalog, matches, form).await,
        "logout" => login::logout(catalog, matches).await,
        "whoami" => whoami::run(catalog, matches, form).await,
        "mcp" => mcp::run(catalog, matches).await,
        "raw" => raw::run(catalog, matches, form).await,
        "completions" => completions::run(catalog, matches),
        other => Err(Problem::usage(format!("there is no command {other}"))),
    }
}
