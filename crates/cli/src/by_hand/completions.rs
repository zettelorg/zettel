//! `ztl completions`: what a shell needs to complete commands and flags. Ids are not completed: that would
//! ask the server with every key.

use clap::builder::EnumValueParser;
use clap::{Arg, ArgMatches, Command};
use clap_complete::Shell;
use zettel_ops::Catalog;

use crate::output;
use crate::problem::Problem;
use crate::tree;

pub(super) fn command() -> Command {
    Command::new("completions")
        .about("Prints the completions for a shell")
        .after_help(
            "For bash: ztl completions bash > ~/.local/share/bash-completion/completions/ztl",
        )
        .arg(
            Arg::new("shell")
                .required(true)
                .value_name("SHELL")
                .value_parser(EnumValueParser::<Shell>::new()),
        )
}

pub(super) fn run(catalog: &Catalog, matches: &ArgMatches) -> Result<(), Problem> {
    let Some(shell) = matches.get_one::<Shell>("shell") else {
        return Err(Problem::usage("say which shell"));
    };
    let mut script = Vec::new();
    clap_complete::generate(*shell, &mut tree::command(catalog), "ztl", &mut script);
    output::lines(&String::from_utf8_lossy(&script))
}
