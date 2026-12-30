//! `ztl login` and `ztl logout`.

use clap::{Arg, ArgAction, ArgMatches, Command};
use zettel_api::{
    EmailAddress, IdText, LoginRequest, Me, PasswordInput, SessionKind, WorkspaceSummary,
};
use zettel_ops::Catalog;

use super::about;
use super::replace::{self, REPLACE, Replacing};
use crate::arguments::Secret;
use crate::client::{Client, ClientError, END_SESSION, GET_TOKEN, START_SESSION};
use crate::credentials::{self, Credential, SessionSecret};
use crate::output::{self, Form, note};
use crate::problem::Problem;
use crate::profile::{self, Chosen, PlainHttp, Profile, Target, setting};
use crate::value::Json;
use crate::{files, lock, report, terminal};

const PASSWORD: &str = "password";
const INSECURE: &str = "insecure-http";
const EMAIL: &str = "email";
const TOKEN_FILE: &str = "token-file";
const PASSWORD_FILE: &str = "password-file";
const FORGET: &str = "forget";

const STILL_OPEN: &str = "On the server it may be open until 12 hours after signing in, or until you end it in \
                          the browser, under Devices.";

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
        .arg(switch(REPLACE, "Put this API token in the place of another one that the profile keeps. \
                              Whatever uses the profile goes on with the new one")
            .conflicts_with(PASSWORD))
}

pub(super) fn logout_command() -> Command {
    let help = "Forget the session here even if the server does not answer";
    Command::new("logout")
        .about("Ends the session, and forgets it and the API token of the profile")
        .arg(
            Arg::new(FORGET)
                .long(FORGET)
                .action(ArgAction::SetTrue)
                .help(help),
        )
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
    let is_overruled = files::variable("ZTL_TOKEN")?.is_some();
    let token = hidden(matches, TOKEN_FILE, "API token")?;
    let token = credentials::checked(&token, "the API token")?;
    let credential = Credential::Token(token.clone());
    let client = Client::new(profile.server.clone(), Some(credential), catalog)?;
    let current = client.send(&GET_TOKEN, &[], &()).await?;
    for wanted in [workspace, profile.workspace.clone()].into_iter().flatten() {
        if !is_same(&current.workspace, &wanted) {
            let ours = said_of(&current.workspace);
            return Err(other_workspace(
                &profile,
                &format!("this token is for the workspace {ours}"),
                &wanted,
            ));
        }
    }
    if profile.workspace.is_none() {
        profile.workspace = Some(current.workspace.id.0.to_string());
    }
    let replacing = if matches.get_flag(REPLACE) {
        Replacing::Agreed
    } else {
        Replacing::Asked
    };
    replace::allowed(catalog, &profile, (&token, &current), replacing).await?;
    // So that no profile is made for a token that cannot be kept.
    drop(lock::to_write(&credentials::token_path()?)?);
    let settings = profile::lock_for(&profile)?;
    profile::keep(settings.as_ref(), &profile)?;
    // Both files are in one folder, which has one lock.
    drop(settings);
    let lock = lock::to_write(&credentials::token_path()?)?;
    credentials::keep_token(&lock, &profile, &token)?;
    drop(lock);
    if is_overruled {
        note("ZTL_TOKEN is set and comes before the token that was kept now.");
    }
    match form {
        Form::Json => form.answer(&to_json(&current)?),
        Form::Text => said(&profile, about::token(&current)),
    }
}

fn is_same(workspace: &WorkspaceSummary, said: &str) -> bool {
    match IdText::Id.read(said) {
        Some(id) => id == workspace.id.0,
        None => said == workspace.slug.as_str(),
    }
}

/// `family (0192…)`
fn said_of(workspace: &WorkspaceSummary) -> String {
    format!("{} ({})", workspace.slug.as_str(), workspace.id.0)
}

/// A profile is for one workspace, and never changes to another one by itself.
fn other_workspace(profile: &Profile, what: &str, wanted: &str) -> Problem {
    let settings = profile::config_path().map(|path| path.display().to_string());
    Problem::usage(format!(
        "{what}, and not {wanted}. Say --profile with another name, or change the workspace of the \
         profile {} in {}",
        profile.name,
        settings.unwrap_or_default()
    ))
}

async fn with_password(
    catalog: &Catalog,
    matches: &ArgMatches,
    mut profile: Profile,
    workspace: Option<String>,
    form: Form,
) -> Result<(), Problem> {
    // Before anybody types a password for nothing. The lock itself is for later: others wait for it.
    drop(credentials::lock_for_session(&profile)?);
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
    // The server ends the session that this one replaces, so what comes back has to have a place.
    let settings = profile::lock_for(&profile)?;
    let place = credentials::lock_for_session(&profile)?;
    let before = credentials::session(&at(&profile))?;
    let credential = before.clone().map(Credential::Session);
    let client = Client::new(profile.server.clone(), credential, catalog)?;
    let (me, headers) = client
        .send_for_headers(&START_SESSION, &[], &request)
        .await?;
    let session = SessionSecret::set_by(&headers, &profile.server);
    let session = session.ok_or(ClientError::NotUnderstood {
        id: START_SESSION.id,
        why: "it sets no session".to_owned(),
    })?;
    let kept = me.map_err(Problem::from).and_then(|me| {
        profile.workspace = choose(&profile, &me, workspace.as_deref())?;
        profile::keep(settings.as_ref(), &profile)?;
        credentials::keep_session(&place, &profile, &session)?;
        Ok(me)
    });
    drop((settings, place));
    let me = match kept {
        Ok(me) => me,
        Err(problem) => {
            // Half a sign-in is none: nobody could use it, so nobody should be able to. That comes first:
            // whatever keeps the session from being kept may also keep the file from being removed.
            if end(catalog, &profile, session).await.is_err() {
                note(STILL_OPEN);
            }
            // The one before is over, so its secret is worth nothing, here or gone.
            let _ = before.map(|before| credentials::forget_session(&profile, &before));
            return Err(problem);
        }
    };
    match form {
        Form::Json => form.answer(&to_json(&me)?)?,
        Form::Text => said(&profile, signed_in(&me))?,
    }
    if profile.workspace.is_none() && !me.workspaces.is_empty() {
        let all: Vec<_> = me.workspaces.iter().map(|it| it.slug.as_str()).collect();
        note(&format!(
            "You are in several workspaces. Say which one a command is about: --workspace {}",
            all.join("|")
        ));
    }
    Ok(())
}

/// The workspace of the profile: the one it has, else the one that was said, else the only one there is.
fn choose(profile: &Profile, me: &Me, said: Option<&str>) -> Result<Option<String>, Problem> {
    let find = |wanted: &str| me.workspaces.iter().find(|it| is_same(it, wanted));
    let Some(said) = said else {
        let only = match me.workspaces.as_slice() {
            [only] => Some(only.id.0.to_string()),
            _ => None,
        };
        return Ok(profile.workspace.clone().or(only));
    };
    let Some(ours) = find(said) else {
        let all: Vec<_> = me.workspaces.iter().map(|it| it.slug.as_str()).collect();
        let all = if all.is_empty() {
            "none".to_owned()
        } else {
            all.join(", ")
        };
        return Err(Problem::usage(format!(
            "you are in no workspace {said}. Yours: {all}"
        )));
    };
    match &profile.workspace {
        Some(there) if !is_same(ours, there) => {
            let what = format!("the profile {} is for the workspace {there}", profile.name);
            Err(other_workspace(profile, &what, said))
        }
        Some(there) => Ok(Some(there.clone())),
        None => Ok(Some(ours.id.0.to_string())),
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
    let had_session = session.is_some();
    // The server first, whatever this machine says: its session can do more than a file here.
    let ended = match session {
        Some(session) => {
            let ended = end(catalog, profile, session.clone()).await;
            forget(matches, profile, &session, ended)
        }
        None => Ok(()),
    };
    match credentials::forget_token(profile) {
        Ok(true) => note(
            "The API token is forgotten here and still valid. `ztl tokens revoke` or the browser ends it.",
        ),
        Ok(false) if !had_session => note("There was nothing to forget."),
        Ok(false) => {}
        Err(problem) => {
            note("The API token is still kept here.");
            return ended.and(Err(problem));
        }
    }
    ended
}

/// Forgets a session here once the server has ended it, or when somebody says so: without its secret nobody
/// could try again.
fn forget(
    matches: &ArgMatches,
    profile: &Profile,
    session: &SessionSecret,
    ended: Result<(), Problem>,
) -> Result<(), Problem> {
    match ended {
        Ok(()) => credentials::forget_session(profile, session).inspect_err(|_| {
            note("The session has ended on the server. Its secret, which is worth nothing now, is still here.");
        }),
        Err(problem) if matches.get_flag(FORGET) => {
            note(&format!("{}. {STILL_OPEN}", report::line(&problem, None)));
            credentials::forget_session(profile, session)?;
            note("The session is forgotten here all the same.");
            Ok(())
        }
        Err(problem) => {
            note(&format!(
                "The session is still kept here: repeat `ztl logout`, or say --forget. {STILL_OPEN}"
            ));
            Err(problem)
        }
    }
}
