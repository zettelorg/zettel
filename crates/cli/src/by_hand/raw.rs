//! `ztl raw`: any request to the API, for routes that are newer than this program.

use clap::builder::PossibleValuesParser;
use clap::{Arg, ArgAction, ArgMatches, Command};
use reqwest::{Method, Url};
use zettel_ops::{Catalog, Operation};

use crate::arguments::{BODY, YES};
use crate::client::{Client, Outgoing};
use crate::confirm::agreed;
use crate::credentials::{self, Wanted};
use crate::output::{self, Form};
use crate::problem::Problem;
use crate::profile::Target;
use crate::{files, tree};

const METHODS: [&str; 5] = ["GET", "PUT", "POST", "PATCH", "DELETE"];
const SESSION: &str = "session";

pub(super) fn command() -> Command {
    Command::new("raw")
        .about("Sends any request to the API, also to a route that this ztl does not know")
        .after_help("ztl raw GET /api/info")
        .arg(
            Arg::new("method")
                .required(true)
                .value_name("METHOD")
                .ignore_case(true)
                .value_parser(PossibleValuesParser::new(METHODS)),
        )
        .arg(
            Arg::new("path")
                .required(true)
                .value_name("PATH")
                .help("Begins with /api/, and may have a query"),
        )
        .arg(
            Arg::new(BODY)
                .long("body")
                .value_name("FILE")
                .help("The body as JSON from a file, or - for standard input"),
        )
        .arg(
            Arg::new(SESSION)
                .long("session")
                .action(ArgAction::SetTrue)
                .help("Use the session of `ztl login --password` and not the token"),
        )
        .arg(
            Arg::new(YES)
                .long("yes")
                .action(ArgAction::SetTrue)
                .help("Do it without asking. Needed where nobody can be asked"),
        )
}

pub(super) async fn run(
    catalog: &Catalog,
    matches: &ArgMatches,
    form: Form,
) -> Result<(), Problem> {
    let text = |id| matches.get_one::<String>(id).map_or("", String::as_str);
    let name = text("method").to_uppercase();
    let method = Method::from_bytes(name.as_bytes())
        .map_err(|error| Problem::usage(format!("{name}: {error}")))?;
    let body = matches
        .get_one::<String>(BODY)
        .map(|from| json(from))
        .transpose()?;
    let target = Target::find(matches)?;
    let path = text("path");
    let url = target.server.at(path).ok_or_else(|| {
        Problem::usage(format!(
            "{path:?} is no path of the API: it begins with /api/"
        ))
    })?;
    let known = known(catalog, &name, &url);
    let is_grave = known.map_or(method == Method::DELETE, tree::asks_first);
    if is_grave {
        agreed(matches, &format!("{name} {url}"))?;
    }
    let wanted = match known {
        _ if matches.get_flag(SESSION) => Wanted::Session,
        Some(operation) => Wanted::by(operation),
        None => Wanted::TokenOrSession,
    };
    let credential = credentials::find(&target, wanted)?;
    let client = Client::new(target.server, credential, catalog)?;
    let reply = client.exchange(&Outgoing { method, url, body }).await?;
    if reply.body.is_empty() {
        return Ok(());
    }
    match client.json(&reply) {
        Ok(json) => form.answer(&json),
        Err(_not_json) => output::file(&reply.body),
    }
}

fn json(from: &str) -> Result<String, Problem> {
    let body: serde_json::Value = serde_json::from_str(&files::input(from)?)
        .map_err(|error| Problem::usage(format!("the body in {from} is not JSON: {error}")))?;
    Ok(body.to_string())
}

/// The route that the document has for this address: the one with the fewest placeholders that fits.
fn known<'a>(catalog: &'a Catalog, method: &str, url: &Url) -> Option<&'a Operation> {
    let given: Vec<&str> = url.path().split('/').collect();
    let fits = |operation: &&Operation| {
        let parts: Vec<&str> = operation.path.as_str().split('/').collect();
        let same = |(part, given): (&&str, &&str)| part.starts_with('{') || part == given;
        operation.method.to_string() == method
            && parts.len() == given.len()
            && parts.iter().zip(&given).all(same)
    };
    let all = catalog.operations().iter().filter(fits);
    all.min_by_key(|operation| operation.path.placeholders().count())
}
