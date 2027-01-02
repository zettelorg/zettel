//! Signing in through a provider (OpenID Connect).
//!
//! A person at a provider is an issuer and a subject, and nothing else ever finds an account. An
//! email address in particular does not: whoever controls it at the provider would control the
//! account here.
//!
//! What makes somebody an admin of the server through a group of the provider is kept with that
//! connection (`identities.admin_group`), and never copied to the account. `principal.rs` counts it
//! only in sessions that began at that provider. `users.instance_role` holds what other admins gave.
//!
//! What the provider says is not only heard when somebody signs in: `asking` asks it again, without them.
//!
//! Between a request and what it leads to lie a trip to the provider, a question, or a body that is
//! slow to arrive. So every change here locks the account first and looks again: is it enabled, is the
//! session still there, is the password still the one that was checked?

pub(crate) mod accounts;
mod app;
mod asking;
mod attempts;
mod connection;
mod given_up;
mod invites;
mod issuer;
mod links;
mod logout;
mod person;
mod proof;
mod rules;
mod scim;
mod settle;
mod sign_in;

pub use app::{AppAttempt, AppClaim, AppClaimed, AppGets, AppPerson, AppWaits, HeldAppSignIn};
pub(crate) use asking::distrust_token;
pub use asking::{
    AskedAbout, Asking, Heard, LEASE, OFTEN, Refused, SELDOM, SealedRefreshToken, StoredToken,
    TokenWalk,
};
pub use attempts::{AttemptState, NewPurpose, SsoAttempt, SsoPurpose};
pub(crate) use given_up::keep_after_all;
pub use links::{ConfirmedBy, HeldConnection, PendingSecret};
pub use logout::ProviderLogout;
pub use person::ProviderPerson;
pub use proof::Connecting;
pub(crate) use proof::is_recent;
pub(crate) use rules::keep_by_hand;
pub use rules::{AllRules, GroupRules, KnownGroups, Unknown};
pub(crate) use scim::overrule_list;
pub use scim::{
    Due, ScimCaller, ScimGroup, ScimGroupChange, ScimMembers, ScimPage, ScimPerson,
    ScimPersonChange, ScimWanted,
};
pub use settle::Provider;
pub use sign_in::{Admit, SsoOutcome, SsoRules, SsoSession};
