//! Which server and which workspace a command is about: a flag, else a variable, else a profile.

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;

use clap::ArgMatches;
use serde::Deserialize;
use toml_edit::{DocumentMut, Item, Table, table, value};

use crate::files::{self, Guard, variable};
use crate::lock::{self, Lock};
use crate::output::note;
use crate::problem::Problem;
use crate::server::Server;
use crate::terminal;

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
            Some(address) => parsed(&address)?,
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

/// The name of the first profile.
const FIRST: &str = "home";

/// The profile that `ztl login` signs in for: one that is there, or a new one with this server.
pub(crate) fn to_sign_in(flags: &ArgMatches, plain_http: PlainHttp) -> Result<Profile, Problem> {
    let config = ConfigFile::read()?;
    let name = setting(flags, "profile", "ZTL_PROFILE")?.or_else(|| config.default.clone());
    let name = name.unwrap_or_else(|| FIRST.to_owned());
    let there = config.profile(&name)?;
    let server = match (setting(flags, "server", "ZTL_SERVER")?, &there) {
        (Some(address), _) => parsed(&address)?,
        (None, Some(there)) => there.server.clone(),
        (None, None) if terminal::is_there() => parsed(&terminal::line(
            "Server, such as https://notes.example.org",
        )?)?,
        (None, None) => return Err(Problem::usage("say --server")),
    };
    let mut profile = match there {
        Some(there) if there.server != server => {
            return Err(Problem::usage(format!(
                "the profile {name} is for {}. Say --profile with another name for {server}",
                there.server
            )));
        }
        Some(there) => there,
        None => Profile {
            name: ProfileName::parse(&name)?,
            server,
            workspace: None,
            plain_http,
            token_command: None,
        },
    };
    if plain_http == PlainHttp::Accepted {
        profile.plain_http = plain_http;
    }
    if profile.plain_http == PlainHttp::Refused {
        refuse_plain_http(&profile.server)?;
    }
    Ok(profile)
}

fn parsed(address: &str) -> Result<Server, Problem> {
    Server::parse(address).map_err(|error| Problem::usage(error.to_string()))
}

/// Gets ready to write a profile into the settings, if there is anything to write. Settings that cannot be
/// changed, because something else writes them, are fine for a profile that is there: then only its
/// workspace is not added.
pub(crate) fn lock_for(profile: &Profile) -> Result<Option<Lock>, Problem> {
    let there = ConfigFile::read()?.profile(profile.name.as_str())?;
    let there = there.filter(|there| there.plain_http == profile.plain_http);
    match (there, || lock::to_write(&config_path()?)) {
        (Some(there), _) if there.workspace.is_some() => Ok(None),
        (Some(_), lock) => match lock() {
            Ok(lock) => Ok(Some(lock)),
            Err(problem) => {
                note(&format!(
                    "The workspace is not added to the settings: {problem}. So say --workspace with \
                     each command, or set ZTL_WORKSPACE."
                ));
                Ok(None)
            }
        },
        (None, lock) => lock().map(Some),
    }
}

/// Writes a profile into the settings, and leaves everything else there as it is. The first profile is the
/// default one.
///
/// Without a lock (see [`lock_for`]) nothing is written.
pub(crate) fn keep(lock: Option<&Lock>, profile: &Profile) -> Result<(), Problem> {
    let path = config_path()?;
    // Another `ztl` may have made one of this name since this one looked.
    if let Some(there) = ConfigFile::read()?.profile(profile.name.as_str())? {
        let both = there.workspace.as_ref().zip(profile.workspace.as_ref());
        if there.server != profile.server || both.is_some_and(|(there, ours)| there != ours) {
            return Err(Problem::usage(format!(
                "the profile {} was made for something else meanwhile. Say --profile with another name",
                profile.name
            )));
        }
    }
    let before = files::read(&path, Guard::Settings)?.unwrap_or_default();
    let after = with(&before, profile).ok_or_else(|| {
        Problem::Other(format!(
            "cannot add the profile {} to {}: write it there yourself, as [profiles.{}]",
            profile.name,
            path.display(),
            profile.name
        ))
    })?;
    if after == before {
        return Ok(());
    }
    lock.map_or(Ok(()), |lock| files::replace(lock, &path, &after))
}

/// The settings with this profile in them. `None` if something else is where profiles belong.
fn with(settings: &str, profile: &Profile) -> Option<String> {
    let mut document: DocumentMut = settings.parse().ok()?;
    let is_first = !document.contains_key("default");
    if is_first {
        document.insert("default", value(profile.name.as_str()));
    }
    let profiles = document.entry("profiles").or_insert_with(|| {
        let mut profiles = Table::new();
        // Only `[profiles.home]` is written, without a line for `[profiles]`.
        profiles.set_implicit(true);
        Item::Table(profiles)
    });
    let entry = profiles.as_table_like_mut()?;
    let entry = entry.entry(profile.name.as_str()).or_insert_with(table);
    let entry = entry.as_table_like_mut()?;
    if !entry.contains_key("server") {
        entry.insert("server", value(profile.server.origin()));
    }
    if let Some(workspace) = profile
        .workspace
        .as_deref()
        .filter(|_| !entry.contains_key("workspace"))
    {
        entry.insert("workspace", value(workspace));
    }
    let is_accepted = entry.get("insecure_http").and_then(Item::as_bool) == Some(true);
    if profile.plain_http == PlainHttp::Accepted && !is_accepted {
        entry.insert("insecure_http", value(true));
    }
    Some(document.to_string())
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

    fn home(workspace: Option<&str>, plain_http: PlainHttp) -> Profile {
        Profile {
            name: ProfileName::parse("home").unwrap(),
            server: Server::parse("https://a.example").unwrap(),
            workspace: workspace.map(str::to_owned),
            plain_http,
            token_command: None,
        }
    }

    #[test]
    fn a_profile_is_added_and_nothing_else_changes() {
        let new = home(Some("7"), PlainHttp::Refused);
        let first = with("", &new).unwrap();
        assert_eq!(
            first,
            "default = \"home\"\n\n[profiles.home]\nserver = \"https://a.example\"\nworkspace = \"7\"\n"
        );
        assert_eq!(with(&first, &new).unwrap(), first);

        let theirs =
            "# mine\ndefault = \"work\" # daily\n\n[profiles.work]\nserver = 'https://b.example'\n";
        let both = with(theirs, &new).unwrap();
        assert!(both.starts_with(theirs), "{both}");
        assert!(both.contains("[profiles.home]"), "{both}");

        let written =
            "default = \"home\"\n[profiles.home] # here\nserver = \"https://a.example/\"\n";
        assert_eq!(
            with(written, &home(None, PlainHttp::Refused)).unwrap(),
            written
        );
        let accepted = with(written, &home(Some("7"), PlainHttp::Accepted)).unwrap();
        assert_eq!(
            accepted,
            format!("{written}workspace = \"7\"\ninsecure_http = true\n")
        );
        assert_eq!(with("profiles = 1\n", &new), None);
    }
}
