//! Signing in through a provider (OpenID Connect).
//!
//! A person at a provider is an issuer and a subject, and nothing else ever finds an account. An
//! email address in particular does not: whoever controls it at the provider would control the
//! account here.
//!
//! What makes somebody an admin of the server through a group of the provider is kept with that
//! connection (`identities.admin_group`), and never copied to the account. `principal.rs` counts it
//! only in sessions that began at that provider. `users.instance_role` holds what other admins gave.

pub(crate) mod accounts;
mod settle;

pub use settle::Provider;
