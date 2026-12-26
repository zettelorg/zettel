//! `ztl whoami`: where commands go and as whom.

use clap::{ArgMatches, Command};
use serde::Serialize;
use zettel_api::{CurrentToken, Me, SessionState};
use zettel_ops::Catalog;

use super::{about, login};
use crate::client::{Client, GET_SESSION, GET_TOKEN};
use crate::credentials::{self, Credential, Wanted};
use crate::output::{self, Form, note};
use crate::problem::Problem;
use crate::profile::{Chosen, PlainHttp, Target};
use crate::report;
use crate::value::Json;

pub(super) fn command() -> Command {
    Command::new("whoami").about("Shows the server, the token and the session that commands use")
}

/// The answer as JSON. This program puts it together from two answers of the server.
#[derive(Serialize)]
struct Known {
    server: String,
    profile: Option<String>,
    /// The profile accepts a server without encryption.
    insecure_http: bool,
    token: Option<CurrentToken>,
    session: Option<Me>,
}

pub(super) async fn run(
    catalog: &Catalog,
    matches: &ArgMatches,
    form: Form,
) -> Result<(), Problem> {
    let target = Target::find(matches)?;
    // One of the two may be of use while the other cannot even be read.
    let token = credentials::token(&target).transpose();
    let session = credentials::session(&target).transpose();
    if token.is_none() && session.is_none() {
        // The same words as from any other command.
        credentials::find(&target, Wanted::TokenOrSession)?;
    }
    let client = |credential| Client::new(target.server.clone(), Some(credential), catalog);
    let token = match token {
        Some(Ok(token)) => {
            let client = client(Credential::Token(token))?;
            let current = client.send(&GET_TOKEN, &[], &()).await;
            Some(current.map_err(Problem::from))
        }
        Some(Err(problem)) => Some(Err(problem)),
        None => None,
    };
    let session = match session {
        Some(Ok(session)) => Some(signed_in(&client(Credential::Session(session))?).await),
        Some(Err(problem)) => Some(Err(problem)),
        None => None,
    };
    let (profile, plain_http) = match &target.chosen {
        Chosen::Ours(profile) => (Some(profile.name.to_string()), profile.plain_http),
        Chosen::Nothing | Chosen::Elsewhere(_) => (None, PlainHttp::Refused),
    };
    let (token, no_token) = split(token);
    let (session, no_session) = split(session);
    write(
        form,
        &Known {
            server: target.server.to_string(),
            profile,
            insecure_http: plain_http == PlainHttp::Accepted,
            token,
            session,
        },
    )?;
    match (no_token, no_session) {
        (Some(one), Some(other)) => {
            note(&report::line(&other, None));
            Err(one)
        }
        (Some(only), None) | (None, Some(only)) => Err(only),
        (None, None) => Ok(()),
    }
}

async fn signed_in(client: &Client<'_>) -> Result<Me, Problem> {
    match client.send(&GET_SESSION, &[], &()).await? {
        SessionState::Authenticated { me } => Ok(me),
        SessionState::Anonymous | SessionState::SetupRequired => Err(Problem::SignedOut(
            "the session has ended: sign in again with `ztl login --password`".to_owned(),
        )),
    }
}

/// One of the two may have ended while the other still works.
fn split<T>(asked: Option<Result<T, Problem>>) -> (Option<T>, Option<Problem>) {
    match asked {
        Some(Ok(found)) => (Some(found), None),
        Some(Err(problem)) => (None, Some(problem)),
        None => (None, None),
    }
}

fn write(form: Form, known: &Known) -> Result<(), Problem> {
    if form == Form::Json {
        return form.answer(&login::to_json(known)?);
    }
    let text = |name: &str, value: &str| (name.to_owned(), Json::Text(value.to_owned()));
    let mut lines = vec![text("server", &known.server)];
    lines.extend(known.profile.as_ref().map(|name| text("profile", name)));
    if known.insecure_http {
        lines.push(text("encryption", "none, which this profile accepts"));
    }
    let within = |name: &str, value| (name.to_owned(), Json::Object(value));
    let token = known.token.as_ref().map(about::token);
    lines.extend(token.map(|about| within("token", about)));
    let session = known.session.as_ref().map(login::signed_in);
    lines.extend(session.map(|about| within("session", about)));
    output::text(&Json::Object(lines))
}
