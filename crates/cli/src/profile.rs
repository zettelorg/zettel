//! Which server and which workspace a command is about: a flag, else a variable, else a profile.

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;

use clap::ArgMatches;
use serde::Deserialize;

use crate::files::{self, Guard, variable};
use crate::problem::Problem;
use crate::server::Server;

/// The name of a profile, which is also the name of a file.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ProfileName(String);

impl ProfileName {
    pub(crate) fn parse(name: &str) -> Result<Self, Problem> {
        let is_plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_');
        if (1..=64).contains(&name.len()) && name.bytes().all(is_plain) {
            return Ok(Self(name.to_owned()));
        }
        Err(Problem::usage(
            "the name of a profile has up to 64 letters, digits, - and _",
        ))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ProfileName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Whether a server may be reached without encryption, where everybody on the way can read the token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlainHttp {
    /// To this machine only.
    Refused,
    /// Said once, with `ztl login --insecure-http`.
    Accepted,
}

#[derive(Debug, Clone)]
pub(crate) struct Profile {
    pub(crate) name: ProfileName,
    pub(crate) server: Server,
    /// The address or the id of a workspace.
    pub(crate) workspace: Option<String>,
    pub(crate) plain_http: PlainHttp,
    /// Prints the token.
    pub(crate) token_command: Option<Vec<String>>,
}

/// `config.toml`
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    default: Option<String>,
    #[serde(default)]
    profiles: BTreeMap<String, Entry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    server: String,
    workspace: Option<String>,
    token_command: Option<Vec<String>>,
    #[serde(default)]
    insecure_http: bool,
}

pub(crate) fn config_path() -> Result<PathBuf, Problem> {
    Ok(files::config_folder()?.join("config.toml"))
}

impl ConfigFile {
    fn read() -> Result<Self, Problem> {
        let path = config_path()?;
        let Some(text) = files::read(&path, Guard::Settings)? else {
            return Ok(Self::default());
        };
        toml_edit::de::from_str(&text).map_err(|error| {
            let at = error.span().map_or(0, |span| span.start);
            Problem::Other(format!("{}, {}", path.display(), mistake(&text, at)))
        })
    }

    fn profile(&self, name: &str) -> Result<Option<Profile>, Problem> {
        let name = ProfileName::parse(name)?;
        let Some(entry) = self.profiles.get(name.as_str()) else {
            return Ok(None);
        };
        let server = Server::parse(&entry.server).map_err(|error| {
            Problem::Other(format!("the server of the profile {name}: {error}"))
        })?;
        Ok(Some(Profile {
            server,
            workspace: entry.workspace.clone(),
            plain_http: if entry.insecure_http {
                PlainHttp::Accepted
            } else {
                PlainHttp::Refused
            },
            token_command: entry.token_command.clone(),
            name,
        }))
    }
}

/// Says where a mistake in the settings is, and never what is written there: it may be a token.
fn mistake(text: &str, at: usize) -> String {
    let before = text.get(..at).unwrap_or(text);
    let number = before.matches('\n').count() + 1;
    let line = text.lines().nth(number - 1).unwrap_or_default();
    let key = line.split_once('=').map(|(key, _)| key.trim());
    // A name that is longer than any of ours, or has other characters, may be anything.
    let is_name = |key: &&str| {
        let is_plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_');
        (1..=20).contains(&key.len()) && key.bytes().all(is_plain)
    };
    let key = key
        .filter(is_name)
        .map_or_else(String::new, |key| format!(" ({key})"));
    format!(
        "line {number}{key}: this cannot be read. A profile has server = \"…\", workspace = \"…\", \
         token_command = [\"program\", \"argument\"] and insecure_http = true"
    )
}

/// What a command is about.
#[derive(Debug, Clone)]
pub(crate) struct Target {
    pub(crate) server: Server,
    pub(crate) workspace: Option<String>,
    pub(crate) chosen: Chosen,
}

/// The profile that was chosen, and whether it is one for the server of this command.
#[derive(Debug, Clone)]
pub(crate) enum Chosen {
    Nothing,
    /// Its token and session may be sent.
    Ours(Profile),
    /// It is for another server, so nothing in it counts.
    Elsewhere(Profile),
}

impl Target {
    pub(crate) fn find(flags: &ArgMatches) -> Result<Self, Problem> {
        let profile = chosen(flags)?;
        let server = match setting(flags, "server", "ZTL_SERVER")? {
            Some(address) => {
                Server::parse(&address).map_err(|error| Problem::usage(error.to_string()))?
            }
            None => match &profile {
                Some(profile) => profile.server.clone(),
                None => {
                    return Err(Problem::SignedOut(
                        "no server: sign in with `ztl login`, or say --server".to_owned(),
                    ));
                }
            },
        };
        let chosen = match profile {
            None => Chosen::Nothing,
            Some(profile) if profile.server == server => Chosen::Ours(profile),
            Some(profile) => Chosen::Elsewhere(profile),
        };
        let accepted =
            matches!(&chosen, Chosen::Ours(profile) if profile.plain_http == PlainHttp::Accepted);
        if !accepted {
            refuse_plain_http(&server)?;
        }
        let of_profile = match &chosen {
            Chosen::Ours(profile) => profile.workspace.clone(),
            Chosen::Nothing | Chosen::Elsewhere(_) => None,
        };
        let workspace = setting(flags, "workspace", "ZTL_WORKSPACE")?.or(of_profile);
        Ok(Self {
            server,
            workspace,
            chosen,
        })
    }
}

/// Everything sent over plain HTTP can be read and changed on the way.
pub(crate) fn refuse_plain_http(server: &Server) -> Result<(), Problem> {
    if server.is_encrypted() || server.is_this_machine() {
        return Ok(());
    }
    Err(Problem::usage(format!(
        "{server} is not encrypted: whoever is on the way could read the token and every page. Use \
         https://, or accept it for one profile with `ztl login --insecure-http`"
    )))
}

/// A flag, else a variable.
pub(crate) fn setting(
    flags: &ArgMatches,
    flag: &str,
    name: &str,
) -> Result<Option<String>, Problem> {
    match flags.get_one::<String>(flag) {
        Some(value) => Ok(Some(value.clone())),
        None => variable(name),
    }
}

/// The profile that was asked for, else the default one. One that was asked for has to be there.
fn chosen(flags: &ArgMatches) -> Result<Option<Profile>, Problem> {
    let config = ConfigFile::read()?;
    let Some(name) = setting(flags, "profile", "ZTL_PROFILE")?.or_else(|| config.default.clone())
    else {
        return Ok(None);
    };
    match config.profile(&name)? {
        Some(profile) => Ok(Some(profile)),
        None => Err(Problem::SignedOut(format!(
            "there is no profile {name}: make it with `ztl login --profile {name}`"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mistake_is_found_and_not_repeated() {
        let text = "default = 'a'\n[profiles.a]\ntoken_command = \"echo s3cret\"\ns3cretlongerthananykey = 1\n";
        let at = |what: &str| mistake(text, text.find(what).unwrap());
        assert!(at("\"echo").starts_with("line 3 (token_command): "));
        assert!(at("s3cretlong").starts_with("line 4: "));
        assert!(mistake(text, 0).starts_with("line 1 (default): "));
        assert!(mistake(text, 1000).starts_with("line 5: "));
        for at in 0..=text.len() {
            assert!(!mistake(text, at).contains("s3cret"), "{at}");
        }
    }
}
