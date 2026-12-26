//! `ztl mcp`: the MCP endpoint of the server for programs that can only start another program. It needs no
//! token in their settings.

mod bridge;
mod message;

use clap::builder::PossibleValuesParser;
use clap::{Arg, ArgMatches, Command};
use tokio::io::BufReader;
use zettel_ops::Catalog;

use self::bridge::Bridge;
use crate::client::Client;
use crate::credentials::{self, Wanted};
use crate::problem::Problem;
use crate::profile::Target;

const TOOLS: &str = "tools";

pub(super) fn command() -> Command {
    Command::new("mcp")
        .about("Passes MCP from standard input and output on to the server, for AI clients")
        .after_help("What it may read and write is decided by the token, and by nothing else.")
        .arg(
            Arg::new(TOOLS)
                .long("tools")
                .value_name("core|all")
                .value_parser(PossibleValuesParser::new(["core", "all"]))
                .help("Which tools are listed: the usual ones, or every route"),
        )
}

pub(super) async fn run(catalog: &Catalog, matches: &ArgMatches) -> Result<(), Problem> {
    let target = Target::find(matches)?;
    let credential = credentials::find(&target, Wanted::Token)?;
    let tools = matches.get_one::<String>(TOOLS);
    let path = tools.map_or("/api/mcp".to_owned(), |tools| {
        format!("/api/mcp?tools={tools}")
    });
    let url = target.server.at(&path);
    let url = url.ok_or_else(|| Problem::Other(format!("{path} is not on {}", target.server)))?;
    let client = Client::new(target.server, credential, catalog)?;
    let input = BufReader::new(tokio::io::stdin());
    Bridge::new(&client, url)
        .run(input, tokio::io::stdout())
        .await
}
