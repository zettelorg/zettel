//! That the sign-in provider may tell this server about people and groups by itself (SCIM 2.0), as admins of the server
//! see it. What the provider sends is a standard of its own, and is not here.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::{DisplayName, EmailAddress, ScimSecret, Timestamp, UserId};

/// What the provider needs, and whether it may.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ScimSettings {
    /// Where the provider sends what it has to say.
    pub address: String,
    /// `null` while nobody may.
    pub access: Option<ScimAccess>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ScimAccess {
    /// Who made the secret. `null` once that account is deleted.
    pub made_by: Option<DisplayName>,
    pub made_at: Timestamp,
    /// To the minute. `null` until the provider has used it.
    pub last_used_at: Option<Timestamp>,
    /// Whether the secret before this one is still good. It is until the provider has used this one.
    pub is_replaced: bool,
    /// How many people the provider has on its list here.
    pub people: u32,
    pub groups: u32,
    /// Accounts of people on the list who have signed in through the provider. If there are none, while others have
    /// signed in, the provider calls people something else on the list than in its ID tokens.
    pub known: u32,
    /// Enabled accounts that have signed in through the provider, and that nobody on the list has. Nothing happens to them
    /// because of the list.
    pub unlisted: u32,
    /// The list would take something from these people, and from too many at once. They keep it until an admin decides. At
    /// most 200, by name: a decision is about those.
    pub held: Vec<ScimHeld>,
    /// Send it back with a decision about them.
    pub held_seen: String,
    /// How many there are in all.
    pub held_count: u32,
    /// Active people on the list who have no account here. At most 200.
    pub waiting: Vec<ScimWaiting>,
    /// How many there are in all.
    pub waiting_count: u32,
    /// People with an account that is open, whom the provider last sent more than a day before it last sent anybody. They may
    /// be gone there without this server having heard it, or the provider sends only what changes. Nothing follows from it.
    /// At most 200, the longest first.
    pub silent: Vec<ScimSilent>,
    /// How many there are in all.
    pub silent_count: u32,
}

/// Somebody from whom the list would take something.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ScimHeld {
    pub user_id: UserId,
    pub display_name: DisplayName,
    pub account: ScimHeldAccount,
    /// The groups of the provider that they have left. They lose what rules gave them for these.
    pub groups: Vec<String>,
}

/// Somebody whom the provider has not sent for long.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ScimSilent {
    pub user_id: UserId,
    pub display_name: DisplayName,
    pub last_sent_at: Timestamp,
    /// How many of the people on the list it has sent since.
    pub sent_since: u32,
}

/// What would become of the account of somebody who is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum ScimHeldAccount {
    /// Nothing: they have only left groups.
    Stays,
    /// They are not active at the provider any more, or not on its list, so it is suspended.
    IsSuspended,
    /// The same, but nobody else is an admin of the server then. Only the sessions that began at the provider end.
    LosesSessions,
}

/// Whether the list is right about the people who are held.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum ScimDecision {
    /// It is: they lose what it takes from them.
    Apply,
    /// It is not. They keep what they have, until it says something new about them.
    Keep,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct DecideScimHeld {
    pub decision: ScimDecision,
    /// `held_seen` of what was shown. If this would do something else by now, nothing is done.
    pub seen: String,
}

/// What becomes of the secret that was good until now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum OldScimSecret {
    /// It is good until the provider has used the new one, so that nothing is missed meanwhile.
    UntilTheNewOneIsUsed,
    /// It ends now, as when somebody else may have it.
    EndsNow,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct NewScimSecret {
    pub before: OldScimSecret,
}

/// Somebody whom the provider has told this server about, and who has no account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ScimWaiting {
    /// What they sign in with at the provider.
    pub user_name: String,
    pub name: Option<DisplayName>,
    pub email: Option<EmailAddress>,
    pub why: ScimWaitingFor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum ScimWaitingFor {
    /// An account here has their address, and is not connected to them at the provider. Only its owner connects it.
    Connection,
    /// The provider sends no address, or no name, that an account can have.
    Address,
    /// They have disconnected their account, or a reset link has. They connect it again, and get no second one.
    Disconnected,
}

/// The secret for the provider, which is shown this one time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct CreatedScimSecret {
    pub secret: ScimSecret,
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    ScimSettings::export_all(config)?;
    CreatedScimSecret::export_all(config)?;
    NewScimSecret::export_all(config)?;
    DecideScimHeld::export_all(config)
}
