//! What proves who somebody is, where it is kept, and to which server it may go.

use std::collections::BTreeMap;
use std::fmt;
use std::io::{self, IsTerminal as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use reqwest::header::{self, HeaderMap};
use serde::{Deserialize, Serialize};
use zettel_api::{ApiTokenSecret, is_hex_secret};
use zettel_ops::{Audience, Operation, TokenNeed};

use crate::files::{self, Guard, variable};
use crate::lock::{self, Lock};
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

    /// Finds it among the cookies that the server sets.
    pub(crate) fn set_by(headers: &HeaderMap, server: &Server) -> Option<Self> {
        let cookies = headers.get_all(header::SET_COOKIE).iter();
        let pairs = cookies.filter_map(|cookie| cookie.to_str().ok()?.split(';').next());
        let mut named = pairs.filter_map(|pair| pair.trim().split_once('='));
        let (_, secret) = named.find(|(name, _)| *name == Self::name(server))?;
        Self::parse(secret)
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
                | Audience::WorkspaceMaker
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
pub(crate) fn token(target: &Target) -> Result<Option<ApiTokenSecret>, Problem> {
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
        .map_err(|error| Problem::SignedOut(format!("{from} did not start: {error}")))?;
    if !output.status.success() {
        return Err(Problem::SignedOut(format!(
            "{from} failed: {}",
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

pub(crate) fn token_path() -> Result<PathBuf, Problem> {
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

/// The token that `ztl login` kept for a profile, if there is one for its server.
pub(crate) fn kept_token(profile: &Profile) -> Result<Option<ApiTokenSecret>, Problem> {
    stored_token(profile)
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

/// Keeps the token of a profile, for its server only.
pub(crate) fn keep_token(
    lock: &Lock,
    profile: &Profile,
    token: &ApiTokenSecret,
) -> Result<(), Problem> {
    let path = token_path()?;
    let mut file: TokenFile = read_secret(&path)?.unwrap_or_default();
    let stored = StoredToken {
        server: profile.server.origin(),
        token: token.clone(),
    };
    file.profiles
        .insert(profile.name.as_str().to_owned(), stored);
    write_secret(lock, &path, &file)
}

/// Whether there was one. Nothing is written where there is none.
pub(crate) fn forget_token(profile: &Profile) -> Result<bool, Problem> {
    let (path, name) = (token_path()?, profile.name.as_str());
    let read = || Ok::<TokenFile, Problem>(read_secret(&path)?.unwrap_or_default());
    if !read()?.profiles.contains_key(name) {
        return Ok(false);
    }
    let lock = lock::to_write(&path)?;
    let mut file = read()?;
    let was_there = file.profiles.remove(name).is_some();
    write_secret(&lock, &path, &file)?;
    Ok(was_there)
}

fn write_secret(lock: &Lock, path: &Path, content: &impl Serialize) -> Result<(), Problem> {
    let text = toml_edit::ser::to_string_pretty(content)
        .map_err(|error| Problem::Other(format!("cannot write {}: {error}", path.display())))?;
    files::replace(lock, path, &text)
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

/// Where the session of a profile is kept. Without such a folder there are no sessions: anywhere else they
/// would still be there after signing out of this machine.
fn place_for_session(profile: &Profile) -> Result<PathBuf, Problem> {
    session_path(&profile.name).ok_or_else(|| {
        Problem::Other(
            "there is no folder for a session: XDG_RUNTIME_DIR is not set. Use an API token with \
             `ztl login`"
                .to_owned(),
        )
    })
}

/// Gets ready to keep a session, so that this cannot fail once the server has opened one.
pub(crate) fn lock_for_session(profile: &Profile) -> Result<Lock, Problem> {
    lock::to_write(&place_for_session(profile)?)
}

pub(crate) fn keep_session(
    lock: &Lock,
    profile: &Profile,
    session: &SessionSecret,
) -> Result<(), Problem> {
    let stored = StoredSession {
        server: profile.server.origin(),
        secret: session.0.clone(),
    };
    write_secret(lock, &place_for_session(profile)?, &stored)
}

/// Forgets this session of a profile. If another `ztl` has kept a newer one meanwhile, that one stays.
pub(crate) fn forget_session(profile: &Profile, ended: &SessionSecret) -> Result<(), Problem> {
    let path = place_for_session(profile)?;
    let is_there = || {
        let stored: Option<StoredSession> = read_secret(&path)?;
        Ok::<_, Problem>(stored.is_some_and(|stored| stored.secret == ended.0))
    };
    if !is_there()? {
        return Ok(());
    }
    let lock = lock::to_write(&path)?;
    if is_there()? {
        files::remove(&lock, &path)?;
    }
    Ok(())
}

pub(crate) fn session(target: &Target) -> Result<Option<SessionSecret>, Problem> {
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
