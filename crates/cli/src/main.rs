//! `ztl`: Zettel from the command line. Every route of the API is a command, made from the `OpenAPI`
//! document when the program starts; a few that need more are written by hand.
//!
//! What it prints is the result, on standard output; everything else goes to standard error. How it ended
//! is in its exit code (`exit.rs`).

mod aftermath;
mod arguments;
mod body;
mod by_hand;
mod client;
mod credentials;
mod document;
mod done_before;
mod exit;
mod files;
mod generated;
#[cfg(test)]
#[path = "guide_tests.rs"]
mod guide;
mod leftover;
mod lists;
mod lock;
mod output;
mod path;
mod problem;
mod profile;
mod question;
mod readers;
mod report;
mod server;
mod stop;
mod table;
mod terminal;
mod text;
mod tree;
mod value;
mod workspace;

use std::process::ExitCode;

use clap::ArgMatches;
use zettel_ops::{Catalog, Operation};

use crate::exit::Exit;
use crate::output::Form;
use crate::problem::Problem;

/// A release sets it from its git tag when it builds.
pub(crate) const VERSION: &str = match option_env!("ZETTEL_VERSION") {
    Some(version) if !version.is_empty() => version,
    None | Some(_) => "0.0.0-dev",
};

fn main() -> ExitCode {
    let work = || start().unwrap_or_else(|problem| report::failure(&problem, Form::Text, None));
    stop::unless_stopped(work).into()
}

fn start() -> Result<Exit, Problem> {
    let catalog = document::catalog()?;
    let matches = match tree::command(&catalog).try_get_matches() {
        Ok(matches) => matches,
        Err(not_a_command) => return report::not_a_command(&not_a_command),
    };
    let form = Form::chosen(&matches)?;
    let Some((name, inner)) = matches.subcommand() else {
        return Err(Problem::usage("say a command: `ztl --help` lists them"));
    };
    let operation = operation(&catalog, name, inner);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(Problem::here("cannot start"))?;
    let done = runtime.block_on(async {
        match operation {
            Some((operation, matches)) => generated::run(&catalog, operation, matches, form).await,
            None => by_hand::run(name, &catalog, inner, form).await,
        }
    });
    // A thread may still wait for standard input, and nobody should wait for it.
    runtime.shutdown_background();
    Ok(match done {
        Ok(()) => Exit::Done,
        Err(problem) if problem.is_closed_pipe() => Exit::Done,
        Err(problem) => {
            let schemas = catalog.schemas();
            report::failure(&problem, form, operation.map(|(it, _)| (schemas, it)))
        }
    })
}

/// The route behind `ztl <group> <verb>`, and the arguments after it.
fn operation<'a>(
    catalog: &'a Catalog,
    group: &str,
    matches: &'a ArgMatches,
) -> Option<(&'a Operation, &'a ArgMatches)> {
    let (verb, inner) = matches.subcommand()?;
    let mut operations = catalog.operations().iter();
    let found = operations.find(|it| it.group.as_str() == group && it.verb == verb)?;
    Some((found, inner))
}
