//! What proves who somebody is, where it is kept, and to which server it may go.

use std::collections::BTreeMap;
use std::fmt;
use std::io::{self, IsTerminal as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};
use zettel_api::{ApiTokenSecret, is_hex_secret};
use zettel_ops::{Audience, Operation, TokenNeed};

use crate::files::{self, Guard, variable};
use crate::problem::Problem;
use crate::profile::{Chosen, Profile, ProfileName, Target};
use crate::server::Server;

#[derive(Debug, Clone)]
pub(crate) enum Credential {
    /// For one workspace.
    Token(ApiTokenSecret),
    /// Everything that the person may do.
    Session(SessionSecret),
}

/// The value of the session cookie.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct SessionSecret(String);

impl fmt::Debug for SessionSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SessionSecret(..)")
    }
}

impl SessionSecret {
    pub(crate) fn parse(secret: &str) -> Option<Self> {
        is_hex_secret(secret).then(|| Self(secret.to_owned()))
    }

    /// The `Cookie` header, with the name that the server gives this cookie over this transport.
    pub(crate) fn cookie(&self, server: &Server) -> String {
        format!("{}={}", Self::name(server), self.0)
    }

    fn name(server: &Server) -> &'static str {
        if server.is_encrypted() {
            "__Host-zettel_session"
        } else {
            "zettel_session"
        }
    }
}

/// What a route takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wanted {
    /// Anybody may call it, and it may answer differently to somebody it knows.
    SessionIfAny,
    /// It refuses tokens.
    Session,
    /// It refuses sessions.
    Token,
    /// The token, because it can do less. A session if there is no token.
    TokenOrSession,
}

impl Wanted {
    pub(crate) fn by(operation: &Operation) -> Self {
        match (operation.token, operation.audience) {
            (TokenNeed::NotAsked, _) => Self::SessionIfAny,
            (TokenNeed::Refused, _) => Self::Session,
            (
                TokenNeed::Read | TokenNeed::Write | TokenNeed::Full | TokenNeed::Admin,
                Audience::Token,
            ) => Self::Token,
            (
                TokenNeed::Read | TokenNeed::Write | TokenNeed::Full | TokenNeed::Admin,
                Audience::Public
                | Audience::Session
                | Audience::InstanceAdmin
                | Audience::Member
                | Audience::FullMember
                | Audience::WorkspaceAdmin
                | Audience::WorkspaceOwner,
            ) => Self::TokenOrSession,
        }
    }
}

/// The credential for the server of `target`, and never one for another server.
pub(crate) fn find(target: &Target, wanted: Wanted) -> Result<Option<Credential>, Problem> {
    let token = || Ok::<_, Problem>(token(target)?.map(Credential::Token));
    let session = || Ok::<_, Problem>(session(target)?.map(Credential::Session));
    let found = match wanted {
        Wanted::SessionIfAny => return session(),
        Wanted::Session => session()?,
        Wanted::Token => token()?,
        Wanted::TokenOrSession => match token()? {
            Some(token) => Some(token),
            None => session()?,
        },
    };
    match found {
        Some(credential) => Ok(Some(credential)),
        None => Err(Problem::SignedOut(missing(target, wanted))),
    }
}

fn missing(target: &Target, wanted: Wanted) -> String {
    let server = &target.server;
    let how = match wanted {
        Wanted::Session | Wanted::SessionIfAny => "`ztl login --password`",
        Wanted::Token | Wanted::TokenOrSession => "`ztl login`",
    };
    match (&target.chosen, wanted) {
        (Chosen::Elsewhere(profile), _) => format!(
            "the profile {} is for {}, so nothing of it goes to {server}. Sign in there with {how} \
             under another --profile, or set ZTL_TOKEN",
            profile.name, profile.server
        ),
        (Chosen::Nothing | Chosen::Ours(_), Wanted::Session | Wanted::SessionIfAny) => {
            format!("this needs you and not an API token: sign in to {server} with {how}")
        }
        (Chosen::Nothing | Chosen::Ours(_), Wanted::Token | Wanted::TokenOrSession) => {
            format!("no API token for {server}: sign in with {how}, or set ZTL_TOKEN")
        }
    }
}

/// `ZTL_TOKEN` goes wherever the command goes, because whoever set it said both. A token of the profile
/// goes to the server of the profile only.
fn token(target: &Target) -> Result<Option<ApiTokenSecret>, Problem> {
    if let Some(token) = variable("ZTL_TOKEN")? {
        return checked(&token, "ZTL_TOKEN").map(Some);
    }
    let Chosen::Ours(profile) = &target.chosen else {
        return Ok(None);
    };
    match &profile.token_command {
        Some(command) => ask_command(profile, command).map(Some),
        None => stored_token(profile),
    }
}

/// Never repeats what it was given.
pub(crate) fn checked(token: &str, from: &str) -> Result<ApiTokenSecret, Problem> {
    ApiTokenSecret::try_from(token.trim().to_owned()).map_err(|error| {
        Problem::SignedOut(format!(
            "{from}: {error}. An API token begins with ztl_pat_ and has 80 characters"
        ))
    })
}

fn ask_command(profile: &Profile, command: &[String]) -> Result<ApiTokenSecret, Problem> {
    let from = format!("the token_command of the profile {}", profile.name);
    let Some((program, arguments)) = command.split_first() else {
        return Err(Problem::SignedOut(format!("{from} is empty")));
    };
    // It may ask for a pass phrase, but must not take what is piped into this command.
    let stdin = if io::stdin().is_terminal() {
        Stdio::inherit()
    } else {
        Stdio::null()
    };
    let mut command = Command::new(program);
    let output = command
        .args(arguments)
        .stdin(stdin)
        .stderr(Stdio::inherit())
        .output()
        .map_err(|error| Problem::SignedOut(format!("{from} did not start: {program}: {error}")))?;
    if !output.status.success() {
        return Err(Problem::SignedOut(format!(
            "{from} failed: {program}: {}",
            output.status
        )));
    }
    checked(&String::from_utf8_lossy(&output.stdout), &from)
}

/// `credentials.toml`
#[derive(Default, Serialize, Deserialize)]
struct TokenFile {
    #[serde(default)]
    profiles: BTreeMap<String, StoredToken>,
}

#[derive(Serialize, Deserialize)]
struct StoredToken {
    /// Where it was made. `config.toml` alone cannot send it anywhere else.
    server: String,
    token: ApiTokenSecret,
}

fn token_path() -> Result<PathBuf, Problem> {
    Ok(files::config_folder()?.join("credentials.toml"))
}

/// One of our files with a secret in it. What is wrong with it is not said, because the reason would
/// quote it.
fn read_secret<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>, Problem> {
    let Some(text) = files::read(path, Guard::Secret)? else {
        return Ok(None);
    };
    match toml_edit::de::from_str(&text) {
        Ok(read) => Ok(Some(read)),
        Err(_quotes_it) => Err(Problem::Other(format!(
            "{} is damaged. Remove it and sign in again",
            path.display()
        ))),
    }
}

fn stored_token(profile: &Profile) -> Result<Option<ApiTokenSecret>, Problem> {
    let mut file: TokenFile = read_secret(&token_path()?)?.unwrap_or_default();
    let stored = file.profiles.remove(profile.name.as_str());
    let ours = stored.filter(|stored| is_for(&stored.server, &profile.server));
    Ok(ours.map(|stored| stored.token))
}

fn is_for(stored: &str, server: &Server) -> bool {
    Server::parse(stored).is_ok_and(|stored| stored == *server)
}

/// The file of a session: `$XDG_RUNTIME_DIR/ztl/<profile>`
#[derive(Serialize, Deserialize)]
struct StoredSession {
    server: String,
    secret: String,
}

fn session_path(profile: &ProfileName) -> Option<PathBuf> {
    Some(files::runtime_folder()?.join(profile.as_str()))
}

fn session(target: &Target) -> Result<Option<SessionSecret>, Problem> {
    let Chosen::Ours(profile) = &target.chosen else {
        return Ok(None);
    };
    let Some(path) = session_path(&profile.name) else {
        return Ok(None);
    };
    let stored: Option<StoredSession> = read_secret(&path)?;
    let ours = stored.filter(|stored| is_for(&stored.server, &profile.server));
    Ok(ours.and_then(|stored| SessionSecret::parse(&stored.secret)))
}
