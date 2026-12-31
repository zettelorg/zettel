//! `ztl raw`: any request to the API, for routes that are newer than this program.

use clap::builder::PossibleValuesParser;
use clap::{Arg, ArgAction, ArgMatches, Command};
use reqwest::Method;
use serde_json::Value;
use zettel_ops::{Catalog, Operation};

use crate::aftermath::Aftermath;
use crate::arguments::{BODY, YES, flags};
use crate::client::{Client, Delivered, Outgoing, Repeat};
use crate::credentials::{self, Wanted};
use crate::output::{self, Form};
use crate::path::{ApiPath, RawQuery, Segment};
use crate::problem::Problem;
use crate::profile::Target;
use crate::question::{Consent, Detail, Question, details, title};
use crate::{done_before, files, leftover, tree};

const METHODS: [&str; 5] = ["GET", "PUT", "POST", "PATCH", "DELETE"];
const SESSION: &str = "session";
const UNKNOWN: &str = "Sends a request to a route that this ztl does not know.";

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
    let (path, query) = match text("path").split_once('?') {
        Some((path, query)) => (ApiPath::parse(path)?, Some(RawQuery::new(query)?)),
        None => (ApiPath::parse(text("path"))?, None),
    };
    let body = matches.get_one::<String>(BODY);
    let body = body.map(|from| json(from)).transpose()?;
    let target = Target::find(matches)?;
    let mut url = target.server.at(&path);
    url.set_query(query.as_ref().map(RawQuery::as_str));
    let known = known(catalog, &name, &path);
    let consent = if known.map_or(method == Method::DELETE, tree::asks_first) {
        Consent::needed(matches)?
    } else {
        Consent::Given
    };
    let wanted = match known {
        _ if matches.get_flag(SESSION) => Wanted::Session,
        Some(operation) => Wanted::by(operation),
        None => Wanted::TokenOrSession,
    };
    let places = known.map_or_else(|| Ok(Vec::new()), |it| places(it, &path))?;
    let after = match known {
        Some(operation) => Aftermath::of(catalog, operation, &places),
        None if method == Method::GET => Aftermath::Harmless,
        None => Aftermath::Changed { check: None },
    };
    let credential = credentials::find(&target, wanted)?;
    let client = Client::new(target.server.clone(), credential, catalog)?;
    if consent == Consent::Asked {
        let title = title(&client, &places).await;
        let body = chosen(catalog, known, body.as_ref());
        let question = Question {
            what: known.map_or(UNKNOWN, |it| it.summary.as_str()),
            how: match &query {
                Some(query) => format!("{name} {path}?{}", query.as_str()),
                None => format!("{name} {path}"),
            },
            place: target.server.to_string(),
            details: title.into_iter().chain(body).collect(),
        };
        question.agreed()?;
    }
    let body = body.map(|body| body.to_string());
    let outgoing = Outgoing {
        repeat: known.map_or_else(|| Repeat::of_unknown(&method), Repeat::of),
        method,
        url,
        body: body.into(),
    };
    let delivered = client.exchange(&outgoing).await;
    let reply = match delivered.map_err(|error| after.unanswered(error))? {
        Delivered::Answered(reply) => reply,
        Delivered::DoneBefore(refusal) => {
            let route = known.map(|it| (catalog.schemas(), it));
            return done_before::tell(refusal, route, form, &after);
        }
    };
    // `--session` says what is sent, and not what the route does with it.
    let kind = known.map_or(wanted, Wanted::by);
    let settled = leftover::settle(&client, &target, kind, &reply.headers).await;
    if reply.body.is_empty() {
        return settled;
    }
    let written = match client.json(&reply) {
        Ok(json) => form.answer(&json),
        Err(_not_json) => {
            let file = client
                .file(&reply)
                .map_err(|error| after.unanswered(error))?;
            output::file(file)
        }
    };
    written.map_err(|problem| after.unwritten(problem))?;
    settled
}

/// What the body says, as far as the document knows it.
fn chosen(catalog: &Catalog, known: Option<&Operation>, body: Option<&Value>) -> Vec<Detail> {
    let flags = known.map_or_else(Vec::new, |it| flags(catalog.schemas(), &it.body));
    body.map_or_else(Vec::new, |body| details(&flags, body))
}

/// What stands in the path where the route has its placeholders.
fn places<'a>(
    operation: &'a Operation,
    path: &ApiPath,
) -> Result<Vec<(&'a str, Segment)>, Problem> {
    let parts = operation.path.as_str().trim_start_matches('/').split('/');
    let mut all = Vec::new();
    for (part, value) in parts.zip(path.segments()) {
        if let Some(name) = part.strip_prefix('{').and_then(|it| it.strip_suffix('}')) {
            all.push((name, Segment::new(value)?));
        }
    }
    Ok(all)
}

fn json(from: &str) -> Result<Value, Problem> {
    serde_json::from_str(&files::input(from)?)
        .map_err(|error| Problem::usage(format!("the body in {from} is not JSON: {error}")))
}

/// The route that the document has for this address: the one with the fewest placeholders that fits.
fn known<'a>(catalog: &'a Catalog, method: &str, path: &ApiPath) -> Option<&'a Operation> {
    let fits = |operation: &&Operation| {
        let parts = operation.path.as_str().trim_start_matches('/').split('/');
        let parts: Vec<&str> = parts.collect();
        operation.method.to_string() == method
            && parts.len() == path.segments().len()
            && (parts.iter().zip(path.segments()))
                .all(|(part, given)| part.starts_with('{') || *part == given)
    };
    let all = catalog.operations().iter().filter(fits);
    all.min_by_key(|operation| operation.path.placeholders().count())
}
