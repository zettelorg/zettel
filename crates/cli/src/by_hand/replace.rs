//! A profile keeps one token. Before `ztl login` puts another one in its place, somebody has to say so:
//! whatever uses the profile, an AI client that starts `ztl mcp` for one, would go on with the new token
//! and with everything that it may do.

use zettel_api::{ApiTokenSecret, CurrentToken};
use zettel_ops::Catalog;

use super::about;
use crate::client::{Client, GET_TOKEN};
use crate::credentials::{self, Credential};
use crate::exit::Exit;
use crate::output::note;
use crate::problem::Problem;
use crate::profile::Profile;
use crate::terminal;

/// The flag that says so beforehand.
pub(super) const REPLACE: &str = "replace";

/// Who decides whether a token takes the place of another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Replacing {
    /// Said before, with `--replace`.
    Agreed,
    /// The person at the terminal, or nobody.
    Asked,
}

/// What is known of the token that a profile keeps.
enum Kept {
    Valid(Box<CurrentToken>),
    /// The server does not take it any more, so nothing is lost with it.
    Ended,
    /// The server did not say.
    Unknown,
}

/// Goes on only if `new` may be kept in `profile`: there is no other token in it, or the one there has
/// ended, or somebody agrees. Nobody is asked where nobody can answer.
pub(super) async fn allowed(
    catalog: &Catalog,
    profile: &Profile,
    new: (&ApiTokenSecret, &CurrentToken),
    replacing: Replacing,
) -> Result<(), Problem> {
    let (secret, current) = new;
    let Some(kept) = credentials::kept_token(profile)? else {
        return Ok(());
    };
    if kept.expose() == secret.expose() || replacing == Replacing::Agreed {
        return Ok(());
    }
    let there = match look_up(catalog, profile, kept).await {
        Kept::Ended => {
            note(&format!(
                "The token that the profile {} kept has ended. This one takes its place.",
                profile.name
            ));
            return Ok(());
        }
        Kept::Valid(there) if there.token.id == current.token.id => return Ok(()),
        Kept::Valid(there) => about::short(&there),
        Kept::Unknown => "one that the server said nothing about just now".to_owned(),
    };
    let ours = about::short(current);
    if !terminal::is_there() {
        return Err(Problem::usage(format!(
            "the profile {name} keeps another token: {there}. Whatever uses this profile, such as an AI \
             client that starts `ztl mcp`, would go on with the new one: {ours}. To keep both, say \
             --profile with another name. To put the new one in its place, say --{REPLACE}",
            name = profile.name
        )));
    }
    let question = format!(
        "The profile {name} keeps another token:\n  {there}\nWhatever uses this profile, such as an AI \
         client that starts `ztl mcp`, goes on with the new one:\n  {ours}\nTo keep both, say no, and sign \
         in with --profile and another name.\nPut the new one in its place?",
        name = profile.name
    );
    if terminal::agrees(&question)? {
        return Ok(());
    }
    Err(Problem::Declined)
}

async fn look_up(catalog: &Catalog, profile: &Profile, kept: ApiTokenSecret) -> Kept {
    let credential = Some(Credential::Token(kept));
    let Ok(client) = Client::new(profile.server.clone(), credential, catalog) else {
        return Kept::Unknown;
    };
    match client.send(&GET_TOKEN, &[], &()).await {
        Ok(there) => Kept::Valid(Box::new(there)),
        Err(error) if error.exit() == Exit::SignedOut => Kept::Ended,
        Err(_other) => Kept::Unknown,
    }
}
