//! `ztl mcp`: the MCP endpoint of the server for programs that can only start another program. It needs no
//! token in their settings.

mod bridge;
mod message;

use std::convert::Infallible;

use clap::builder::PossibleValuesParser;
use clap::{Arg, ArgMatches, Command};
use tokio::io::BufReader;
use zettel_api::CurrentToken;
use zettel_ops::Catalog;

use self::bridge::Bridge;
use super::about;
use crate::client::{Client, GET_TOKEN};
use crate::credentials::{self, Wanted};
use crate::output::note;
use crate::path::ApiPath;
use crate::problem::Problem;
use crate::profile::Target;
use crate::report;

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
    let mut url = target.server.at(&ApiPath::parse("/api/mcp")?);
    url.set_query(tools.map(|tools| format!("tools={tools}")).as_deref());
    let client = Client::new(target.server, credential, catalog)?;
    let input = BufReader::new(tokio::io::stdin());
    let work = Bridge::new(&client, url).run(input, tokio::io::stdout());
    // The first message does not wait for this, and neither does the end.
    let notice = async {
        introduce(&client).await;
        std::future::pending::<Infallible>().await
    };
    tokio::select! {
        done = work => done,
        never = notice => match never {},
    }
}

/// Tells the person, in the log of their AI client, what they gave it.
async fn introduce(client: &Client<'_>) {
    match client.send(&GET_TOKEN, &[], &()).await {
        Ok(CurrentToken {
            token,
            workspace,
            user,
        }) => note(&format!(
            "ztl: the token {} of {}, workspace {}. It may open: {}. Over MCP {}",
            token.name.as_str(),
            user.display_name.as_str(),
            workspace.slug.as_str(),
            about::reach(token.reach),
            about::over_mcp(token.scope, token.reach)
        )),
        Err(error) => note(&report::line(&error.into(), None)),
    }
}
