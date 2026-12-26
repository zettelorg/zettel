//! `ztl login` and `ztl logout`.

use clap::{Arg, ArgAction, ArgMatches, Command};
use zettel_api::{CurrentToken, EmailAddress, LoginRequest, Me, PasswordInput, SessionKind};
use zettel_ops::Catalog;

use super::about;
use crate::arguments::{Secret, is_id};
use crate::client::{Client, ClientError, END_SESSION, GET_TOKEN, START_SESSION};
use crate::credentials::{self, Credential, SessionSecret};
use crate::output::{self, Form, note};
use crate::problem::Problem;
use crate::profile::{self, Chosen, PlainHttp, Profile, Target, setting};
use crate::value::Json;
use crate::{files, terminal};

const PASSWORD: &str = "password";
const INSECURE: &str = "insecure-http";
const EMAIL: &str = "email";
const TOKEN_FILE: &str = "token-file";
const PASSWORD_FILE: &str = "password-file";

pub(super) fn login_command() -> Command {
    let file = |name, help| Arg::new(name).long(name).value_name("FILE").help(help);
    let switch = |name, help| {
        Arg::new(name)
            .long(name)
            .action(ArgAction::SetTrue)
            .help(help)
    };
    Command::new("login")
        .about("Signs in with an API token, or with a password for 12 hours")
        .long_about(
            "Signs in and keeps that as a profile. Without --password it takes an API token, which you \
             make in the browser under Settings, API tokens. It is for one workspace and does most things.\n\n\
             With --password it signs you in for 12 hours, for what no token may do: your account, \
             invites, tokens and the administration of the server.",
        )
        .arg(switch(PASSWORD, "Sign in with email and password instead of an API token"))
        .arg(Arg::new(EMAIL).long(EMAIL).value_name("EMAIL").requires(PASSWORD).help("Whose password it is"))
        .arg(file(TOKEN_FILE, "The API token in a file, or - for standard input. Asked for if left out")
            .conflicts_with(PASSWORD))
        .arg(file(PASSWORD_FILE, "The password in a file, or - for standard input. Asked for if left out")
            .requires(PASSWORD))
        .arg(switch(INSECURE, "Accept a server without encryption for this profile: whoever is on the way \
                               can read everything"))
}

pub(super) fn logout_command() -> Command {
    Command::new("logout")
        .about("Ends the session, and forgets it and the API token of the profile")
}

pub(super) async fn login(
    catalog: &Catalog,
    matches: &ArgMatches,
    form: Form,
) -> Result<(), Problem> {
    let plain_http = if matches.get_flag(INSECURE) {
        PlainHttp::Accepted
    } else {
        PlainHttp::Refused
    };
    let profile = profile::to_sign_in(matches, plain_http)?;
    let workspace = setting(matches, "workspace", "ZTL_WORKSPACE")?;
    if matches.get_flag(PASSWORD) {
        with_password(catalog, matches, profile, workspace, form).await
    } else {
        with_token(catalog, matches, profile, workspace, form).await
    }
}

/// A value that only a file or a person has, never the command line.
fn hidden(matches: &ArgMatches, flag: &str, question: &str) -> Result<String, Problem> {
    match matches.get_one::<String>(flag) {
        Some(from) => files::secret(from),
        None if terminal::is_there() => terminal::secret(question, Secret::Once),
        None => Err(Problem::usage(format!("say --{flag} <FILE>"))),
    }
}

async fn with_token(
    catalog: &Catalog,
    matches: &ArgMatches,
    mut profile: Profile,
    workspace: Option<String>,
    form: Form,
) -> Result<(), Problem> {
    if profile.token_command.is_some() {
        return Err(Problem::usage(format!(
            "the profile {} gets its token from its token_command, so a token kept here would not be \
             used. Take that line out of the settings first",
            profile.name
        )));
    }
    let token = hidden(matches, TOKEN_FILE, "API token")?;
    let token = credentials::checked(&token, "the API token")?;
    let credential = Credential::Token(token.clone());
    let client = Client::new(profile.server.clone(), Some(credential), catalog)?;
    let current = client.send(&GET_TOKEN, &[], &()).await?;
    for wanted in [workspace, profile.workspace.clone()].into_iter().flatten() {
        is_for(&current, &wanted, &profile)?;
    }
    if profile.workspace.is_none() {
        profile.workspace = Some(current.workspace.id.0.to_string());
    }
    credentials::keep_token(&profile, &token)?;
    profile::keep(&profile)?;
    if files::variable("ZTL_TOKEN")?.is_some() {
        note("ZTL_TOKEN is set and comes before the token that was kept now.");
    }
    match form {
        Form::Json => form.answer(&to_json(&current)?),
        Form::Text => said(&profile, about::token(&current)),
    }
}

/// A profile is for one workspace, and a token too.
fn is_for(current: &CurrentToken, wanted: &str, profile: &Profile) -> Result<(), Problem> {
    let (id, slug) = (&current.workspace.id.0, current.workspace.slug.as_str());
    let is_same = if is_id(wanted) {
        wanted.eq_ignore_ascii_case(&id.to_string())
    } else {
        wanted == slug
    };
    if is_same {
        return Ok(());
    }
    Err(Problem::usage(format!(
        "this token is for the workspace {slug} ({id}), and the profile {} for {wanted}. Say --profile \
         with another name",
        profile.name
    )))
}

async fn with_password(
    catalog: &Catalog,
    matches: &ArgMatches,
    mut profile: Profile,
    workspace: Option<String>,
    form: Form,
) -> Result<(), Problem> {
    let place = credentials::place_for_session(&profile)?;
    let email = match matches.get_one::<String>(EMAIL) {
        Some(email) => email.clone(),
        None if terminal::is_there() => terminal::line("Email")?,
        None => return Err(Problem::usage("say --email")),
    };
    let email = EmailAddress::try_from(email).map_err(|error| Problem::usage(error.to_string()))?;
    let password = hidden(matches, PASSWORD_FILE, "Password")?;
    let password =
        PasswordInput::try_from(password).map_err(|error| Problem::usage(error.to_string()))?;
    let request = LoginRequest {
        email,
        password,
        kind: SessionKind::CommandLine,
    };
    // The server ends the session that this one replaces.
    let before = credentials::session(&at(&profile))?.map(Credential::Session);
    let client = Client::new(profile.server.clone(), before, catalog)?;
    let (me, headers) = client
        .send_for_headers(&START_SESSION, &[], &request)
        .await?;
    let session = SessionSecret::set_by(&headers, &profile.server);
    let session = session.ok_or(ClientError::NotUnderstood {
        id: START_SESSION.id,
        why: "it sets no session".to_owned(),
    })?;
    profile.workspace = profile.workspace.or(workspace);
    let kept = credentials::keep_session(&place, &profile, &session)
        .and_then(|()| profile::keep(&profile));
    if let Err(problem) = kept {
        // Half a sign-in is none: nobody could use it, so nobody should be able to.
        credentials::forget_session(&profile)?;
        end(catalog, &profile, session).await?;
        return Err(problem);
    }
    match form {
        Form::Json => form.answer(&to_json(&me)?),
        Form::Text => said(&profile, signed_in(&me)),
    }
}

/// What to know about somebody who is signed in.
pub(super) fn signed_in(me: &Me) -> Vec<(String, Json)> {
    let workspaces = me.workspaces.iter();
    let workspaces =
        workspaces.map(|it| Json::Text(format!("{} ({})", it.slug.as_str(), it.role.as_str())));
    vec![
        (
            "name".to_owned(),
            Json::Text(me.display_name.as_str().to_owned()),
        ),
        ("email".to_owned(), Json::Text(me.email.as_str().to_owned())),
        (
            "role".to_owned(),
            Json::Text(me.instance_role.as_str().to_owned()),
        ),
        ("workspaces".to_owned(), Json::List(workspaces.collect())),
        (
            "lasts".to_owned(),
            Json::Text("12 hours from signing in".to_owned()),
        ),
    ]
}

fn said(profile: &Profile, about: Vec<(String, Json)>) -> Result<(), Problem> {
    let mut lines = vec![
        ("profile".to_owned(), Json::Text(profile.name.to_string())),
        ("server".to_owned(), Json::Text(profile.server.to_string())),
    ];
    lines.extend(about);
    output::text(&Json::Object(lines))
}

pub(super) fn to_json(value: &impl serde::Serialize) -> Result<String, Problem> {
    serde_json::to_string(value).map_err(|error| Problem::Other(error.to_string()))
}

fn at(profile: &Profile) -> Target {
    Target {
        server: profile.server.clone(),
        workspace: profile.workspace.clone(),
        chosen: Chosen::Ours(profile.clone()),
    }
}

async fn end(catalog: &Catalog, profile: &Profile, session: SessionSecret) -> Result<(), Problem> {
    let session = Some(Credential::Session(session));
    let client = Client::new(profile.server.clone(), session, catalog)?;
    Ok(client.send(&END_SESSION, &[], &()).await?)
}

pub(super) async fn logout(catalog: &Catalog, matches: &ArgMatches) -> Result<(), Problem> {
    let target = Target::find(matches)?;
    let Chosen::Ours(profile) = &target.chosen else {
        return Err(Problem::usage(format!(
            "there is no profile for {}, so there is nothing to forget",
            target.server
        )));
    };
    let session = credentials::session(&target)?;
    // Here first: whatever the server says, nobody can use it from here any more.
    let had_token = credentials::forget_token(profile)?;
    let had_session = credentials::forget_session(profile)?;
    if let Some(session) = session {
        let ended = end(catalog, profile, session).await;
        ended.inspect_err(|_| {
            note("The session is forgotten here, but may still be open on the server for up to 12 hours."); })?;
    }
    if had_token {
        note(
            "The API token is forgotten here and still valid. `ztl tokens revoke` or the browser ends it.",
        );
    }
    if !had_token && !had_session {
        note("There was nothing to forget.");
    }
    Ok(())
}
