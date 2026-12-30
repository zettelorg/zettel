//! Signs people in through one OpenID Connect provider: discovery, the authorization code flow with
//! PKCE, the checks an ID token needs, and back-channel logout. It knows nothing about accounts.
//!
//! The types keep the steps in order. [`Client::redeem`] takes only a callback whose `state` was
//! checked, and a [`Person`] comes only out of a token whose signature and claims were.
//!
//! ```no_run
//! use zettel_oidc::{Answer, AnyLogin, AttemptSecret, Client, Registration, Settings};
//!
//! # async fn flow() -> Option<()> {
//! let client = Client::new(Settings::new(Registration {
//!     issuer: "https://auth.example.org/application/o/zettel/",
//!     client_id: "zettel",
//!     client_secret: "…",
//!     scopes: "openid profile email",
//!     redirect_uri: "https://notes.example.org/api/auth/sso/oidc/callback",
//!     other_audiences: &[],
//! }).ok()?);
//!
//! // Somebody wants to sign in. The secret goes into a cookie, the hash of the state into the
//! // database, and the browser to the address.
//! let attempt = AttemptSecret::random()?;
//! let authorization = client.authorization(&attempt, AnyLogin).await.ok()?;
//! let (cookie, state) = (attempt.to_cookie(), authorization.state);
//!
//! // The browser is back, with its cookie and `?code=…&state=…`. Delete the stored hash here, so
//! // that this works once.
//! let attempt = AttemptSecret::from_cookie(&cookie)?;
//! let Some(Answer::AnyLogin(returned)) = attempt.answer(&state) else {
//!     return None; // another browser, or another kind of attempt
//! };
//! let sign_in = client.redeem(returned, "the code", None).await.ok()?;
//! let _account = sign_in.person.subject.as_str();
//! # Some(())
//! # }
//! ```

mod address;
mod attempt;
mod cache;
mod client;
mod error;
mod http;
mod id_token;
mod jwt;
mod keys;
mod login;
mod logout;
mod metadata;
mod object;
mod person;
mod redemption;
mod refresh;
mod settings;
mod token;

pub use attempt::{Answer, AttemptSecret, Returned};
pub use client::{Authorization, Client, SignIn};
pub use error::Error;
pub use login::{AnyLogin, FreshLogin, Login, MaxAge};
pub use logout::{Ended, Logout};
pub use person::{Email, EmailStatus, Groups, Person, Profile, ProviderSession, Subject};
pub use redemption::GrantedScopes;
pub use refresh::{LONGEST as LONGEST_REFRESH, RefreshToken, Refreshed, Unrefreshed};
pub use settings::{Registration, Settings, SettingsError};
pub use token::CLOCK_SKEW;
