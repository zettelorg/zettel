//! The whole command line: a command for every route, and a few written by hand.

use clap::builder::PossibleValuesParser;
use clap::{Arg, ArgAction, ColorChoice, Command};
use zettel_ops::{Answer, Body, Catalog, Effect, Operation, Parts, Schemas, Shape};

use crate::arguments::{ALL, BODY, WORKSPACE, YES, arguments, usage};
use crate::by_hand::{self, INSTEAD};
use crate::lists::Lists;
use crate::readers::{self, ACCESS_CHANGE};

/// Whether the route is a command of its own accord: it takes and answers nothing but JSON, and no command
/// written by hand does more with it. One that is not built is none: nobody is offered what answers `internal`.
pub(crate) fn is_ordinary(operation: &Operation) -> bool {
    if !operation.is_built || INSTEAD.iter().any(|(id, _)| *id == operation.id.as_str()) {
        return false;
    }
    match (&operation.body, &operation.answer) {
        (Body::None | Body::Json(_), Answer::Nothing | Answer::Json(_)) => true,
        (Body::Bytes, _)
        | (_, Answer::Bytes(_) | Answer::Events(_) | Answer::Socket | Answer::Redirect) => false,
    }
}

/// The program with all its commands.
pub(crate) fn command(catalog: &Catalog) -> Command {
    let lists = Lists::new(catalog);
    let mut groups: Vec<Command> = Vec::new();
    for operation in catalog.operations().iter().filter(|it| is_ordinary(it)) {
        let name = operation.group.as_str();
        let at = groups.iter().position(|group| group.get_name() == name);
        let group = at.map_or_else(|| group(name), |at| groups.swap_remove(at));
        groups.push(group.subcommand(generated(catalog, &lists, operation)));
    }
    let groups = groups.into_iter().map(|group| {
        // What can be done says more than any sentence about it, and no new route is forgotten.
        let verbs: Vec<_> = group.get_subcommands().map(Command::get_name).collect();
        let verbs = verbs.join(", ");
        group.about(verbs)
    });
    let mut groups: Vec<_> = groups.collect();
    groups.sort_by(|one, other| one.get_name().cmp(other.get_name()));
    root().subcommands(by_hand::commands()).subcommands(groups)
}

fn root() -> Command {
    Command::new("ztl")
        .version(crate::VERSION)
        .about("Zettel from the command line. Every route of the API is a command")
        .after_help(
            "Sign in once with `ztl login`. The variables ZTL_SERVER, ZTL_WORKSPACE, ZTL_TOKEN, \
             ZTL_PROFILE and ZTL_OUTPUT come before the profile, and flags before them.",
        )
        .color(ColorChoice::Never)
        .subcommand_required(true)
        .arg_required_else_help(true)
        .arg(everywhere(
            "profile",
            "NAME",
            "The profile to use instead of the default one",
        ))
        .arg(everywhere(
            "server",
            "URL",
            "The server, such as https://notes.example.org",
        ))
        .arg(everywhere(
            "workspace",
            "WORKSPACE",
            "The address or the id of a workspace",
        ))
        .arg(
            everywhere(
                "output",
                "FORM",
                "text for people, json for scripts: what the server sent",
            )
            .short('o')
            .value_parser(PossibleValuesParser::new(["text", "json"])),
        )
}

fn everywhere(name: &'static str, value: &'static str, help: &'static str) -> Arg {
    let argument = Arg::new(name).long(name).value_name(value).help(help);
    argument
        .global(true)
        .help_heading("Options of every command")
}

fn group(name: &str) -> Command {
    Command::new(name.to_owned())
        .subcommand_required(true)
        .arg_required_else_help(true)
}

fn generated(catalog: &Catalog, lists: &Lists, operation: &Operation) -> Command {
    let schemas = catalog.schemas();
    let mut command = Command::new(operation.verb.clone())
        .about(match old(operation) {
            Some(old) => format!("{old} {}", operation.summary),
            None => operation.summary.clone(),
        })
        .long_about(about(operation))
        .override_usage(format!("ztl {}", usage(schemas, operation)))
        .args(arguments(schemas, lists, operation));
    if matches!(operation.body, Body::Json(_)) {
        let help =
            "The whole body as JSON from a file, or - for standard input, instead of its flags";
        command = command.arg(Arg::new(BODY).long("body").value_name("FILE").help(help));
    }
    let without_asking = match asks(schemas, operation) {
        Asks::Never => None,
        Asks::First => Some("Do it without asking. Needed where nobody can be asked"),
        Asks::AboutReaders => {
            // The server's words are for programs, which are not asked.
            command = command.mut_arg(ACCESS_CHANGE, |flag| {
                flag.help("Whether other people may see the page there. Left out, you are asked if they would")
            });
            Some("Do it without asking, also if other people can see the page then")
        }
    };
    if let Some(help) = without_asking {
        let yes = Arg::new(YES).long("yes").help(help);
        command = command.arg(yes.action(ArgAction::SetTrue));
    }
    if let Answer::Json(Shape::List {
        parts: Parts::ByQuery,
        ..
    }) = operation.answer
    {
        let help = "Every part of the list, one after the other, and not only one";
        let all = Arg::new(ALL).long("all").help(help);
        command = command.arg(all.action(ArgAction::SetTrue));
    }
    command
}

/// What is said first about a command that goes some day.
fn old(operation: &Operation) -> Option<&'static str> {
    let old = "Deprecated: it still works, and a later version does not have it.";
    operation.is_deprecated.then_some(old)
}

fn about(operation: &Operation) -> String {
    let route = format!("{} {}", operation.method, operation.path);
    let old = old(operation).unwrap_or_default();
    let parts = [old, &operation.summary, &operation.details, &route];
    let parts: Vec<_> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    parts.join("\n\n")
}

/// When a command asks whoever typed it whether to go on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asks {
    Never,
    /// Before it sends anything: see [`asks_first`].
    First,
    /// When the server says that other people could see the page then: see `readers.rs`.
    AboutReaders,
}

pub(crate) fn asks(schemas: &Schemas, operation: &Operation) -> Asks {
    if asks_first(operation) {
        Asks::First
    } else if readers::may_change(schemas, operation) {
        Asks::AboutReaders
    } else {
        Asks::Never
    }
}

/// Whether what it does cannot be taken back: what is gone is gone, and what somebody has read, they have
/// read.
pub(crate) fn asks_first(operation: &Operation) -> bool {
    match operation.effect {
        Effect::Share | Effect::Destroy => true,
        Effect::Read | Effect::Add | Effect::Change => false,
    }
}

/// Whether the command needs to know the workspace.
pub(crate) fn is_in_workspace(operation: &Operation) -> bool {
    operation.path.placeholders().any(|name| name == WORKSPACE)
}

#[cfg(test)]
#[path = "tree_tests.rs"]
mod tests;
