//! What the sign-in provider tells this server by itself, about people who may never have signed in here (SCIM 2.0).
//!
//! The provider keeps a list of people and groups here (`scim_people`, `scim_groups`), and what it writes there has
//! consequences for accounts. The two are kept apart: a person on the list is no account, and has one only if an account
//! is connected to them at the provider, by the name that its ID tokens have for them (`sub`, here `subject`). **An
//! address connects nobody**, whoever says it: whoever can change it there would get into the account here.
//!
//! | What the provider says | nobody is connected to them | an account is connected |
//! | --- | --- | --- |
//! | there is somebody, and they are active | gets an account that only the provider opens. If the address is taken by somebody who is not connected, or there is none, or they have disconnected their account: no account, and admins see why | their name and address follow; if the provider had let them go, they are back |
//! | they are not active any more, or it deletes them | nothing | the account is suspended, as when the provider refuses to know them (`asking`). Nothing is deleted, and what their groups gave stays. The last admin of the server loses only the sessions from there |
//! | they are in a group, or no more | it is on the list, and counts from the moment that somebody connects | their groups of now are written down (`identities.provider_groups`), and the rules are looked at for them |
//! | it says nothing about them, while it sends others | nothing | nothing. After a day an admin sees since when |
//!
//! And what happens here:
//!
//! | What happens | What becomes of it |
//! | --- | --- |
//! | they sign in for the first time | they are connected already, and have what the rules gave them. If the address was in the way, they connect their account as ever |
//! | they have an account with another address, and are given a second one | they connect their own, and the second one, which nobody has used, gives the connection up (`sso/given_up.rs`). Once somebody has signed in to it, it is theirs, until they use a reset link for it |
//! | they sign in, or the provider knows them when it is asked, although the list says that they are not active | nothing: the list counts. Some use it to say who may come here at all |
//! | they are deleted, and sent once more | they are back, with what they had. People come first and groups later, so their groups are only known from before then (`identities.old_groups`): what these gave stays, and they give nothing new until the provider has said something about them |
//! | the list would take something from too many at once | after the first few they keep it, until an admin has seen who would lose what and has decided. What was shown is what happens. Accounts and groups are counted apart (`hold.rs`) |
//! | they leave their only group | they lose what it gave: here that is said, and not left out as in an answer that names none |
//! | a group comes without somebody who has something because of it, or they are back and not in it any more | nothing: nobody has said that they have left it. They keep it until a sign-in or an answer names their groups |
//! | the provider takes somebody out of a group because it does not know them here any more, after a deletion that got lost | it counts, like any other time |
//! | an answer of the provider, or a sign-in for the desktop app, is older than what the list has said about their groups | the list counts (`identities.groups_said_at`) |
//! | the provider refuses to know them when it is asked, although the list has them as active | the rule in `asking` counts: they may be gone for a moment longer than the list knows. The next time that the list says it anew they are back |
//! | an admin enables such an account | that counts until the list has had them as active once (`is_overruled`), also if they are deleted there |
//! | an admin disables an account | that counts, whatever the list says |
//! | they disconnect, or use a reset link | the account is no longer theirs at the provider. The list goes on without it, and makes no second account (`sso_disconnected`), until somebody connects them again |
//! | a rule changes | it counts for everybody at once (`rules`), by the groups that were named last. Whoever looks at the rules for somebody at that moment looks once more |
//! | what the provider sends arrives twice, or late, or it makes its list anew | the same person is found by their subject, and the same group by its id there |
//! | a deletion gets lost | the provider never says it again, and this server cannot tell it from having nothing to say. An admin sees whom it has not sent for long |
//! | a rule and the list differ | they cannot: the list says who is in which group, and only the rules say what that gives |
//! | the first list comes piece by piece | nobody loses anything because of a group that has not come yet: only a group that somebody was in, and is not in any more, takes something away |
//! | the server stops in between | who is still to be looked at is written down (`follow_due_at`) |
//! | a backup is put back | the list is older. The next full synchronisation puts right whoever is still at the provider. Whoever was deleted there since is open again until an admin disables them |
//! | the secret is replaced | the old one opens nothing from then on |
//! | SCIM is turned off | the list is deleted. Accounts stay as they are, and whoever was suspended is back when they sign in |
//! | another provider takes the place of this one, or this one gets another address | the secret opens nothing, and the list means nothing. `sso/issuer.rs` moves both, and a secret for the new one ends them. The same while single sign-on is off |
//!
//! **What the secret can do:** make accounts, name them, suspend them, and say who is in which group of the provider, and by
//! that let people into the workspaces that rules name. It cannot read anything of a workspace, make an admin, take over an
//! account or delete one, and it sees nobody who is not on the list. Each request checks it anew in its transaction.

mod access;
mod due;
mod gave;
mod group;
mod hold;
mod person;

use uuid::Uuid;
use zettel_api::{DisplayName, EmailAddress, ScimSecret};

pub(super) use access::hold_list;
pub use due::Due;
pub(super) use gave::join_all;
pub(crate) use person::overrule_list;

use crate::SecretHash;

/// A request with a secret that was good a moment ago. Whatever writes asks again.
#[derive(Debug, Clone)]
pub struct ScimCaller {
    secret: SecretHash<ScimSecret>,
    issuer: String,
}

/// Somebody on the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScimPerson {
    pub id: Uuid,
    pub subject: String,
    pub user_name: String,
    pub name: Option<DisplayName>,
    pub email: Option<EmailAddress>,
    pub is_active: bool,
}

/// What the provider says about somebody. What it leaves out stays as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScimPersonChange {
    pub subject: Option<String>,
    pub user_name: Option<String>,
    pub name: Option<DisplayName>,
    pub email: Option<EmailAddress>,
    pub is_active: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScimGroup {
    pub id: Uuid,
    pub external_id: Option<String>,
    pub name: String,
    /// People on the list.
    pub members: Vec<Uuid>,
}

/// One step for the members of a group. Ids that nobody on the list has are left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScimMembers {
    Add(Vec<Uuid>),
    Remove(Vec<Uuid>),
    /// These and nobody else.
    Are(Vec<Uuid>),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScimGroupChange {
    pub external_id: Option<String>,
    pub name: Option<String>,
    pub members: Vec<ScimMembers>,
}

/// Which part of the list is asked for: everything, or whoever has this name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScimWanted {
    All,
    Id(Uuid),
    /// By the id that the provider has for it.
    External(String),
    /// What somebody signs in with there, or what a group is called. Capital letters make no difference.
    Named(String),
}

impl ScimWanted {
    /// What it looks for, as the `$2` of the statements for it. An id is read from it again there.
    fn value(&self) -> Option<String> {
        match self {
            Self::All => None,
            Self::Id(id) => Some(id.to_string()),
            Self::External(value) | Self::Named(value) => Some(value.clone()),
        }
    }
}

/// A piece of the list, and how long it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScimPage<T> {
    pub total: u64,
    pub items: Vec<T>,
}
