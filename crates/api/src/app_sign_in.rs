//! Signing in to the desktop app through the browser of the system.
//!
//! The app makes a secret, the verifier, and shows the browser only its hash, the challenge (RFC 7636, `S256`).
//! The browser goes to the provider and is asked whether it may let the app in. A yes makes a code, which the
//! browser takes to the app at an address of the computer itself. The app gives the server the code and the
//! verifier, and that is when it gets a session. The browser gets none.

use std::fmt;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;

use crate::blocks::small_number;
use crate::newtypes::{wire_bytes, wire_secret};
use crate::words::words;
use crate::{AppSignInId, ProviderName, SsoFailure};

wire_secret! {
    /// What only the app has that began the sign-in.
    AppSignInVerifier
}
wire_secret! {
    /// What the browser takes to the app after a yes. It is worth one try, for a minute, and nothing without the
    /// [`AppSignInVerifier`].
    AppSignInCode
}
wire_bytes! {
    /// The SHA-256 of an [`AppSignInVerifier`], as it is written.
    AppSignInChallenge {
        bytes: 32,
        digits: 64,
        pattern: "^[0-9a-f]{64}$",
        what: "the hash of a verifier",
    }
}
wire_bytes! {
    /// What the app knows an answer to its own sign-in by. It gets this back with the code.
    AppSignInState {
        bytes: 32,
        digits: 64,
        pattern: "^[0-9a-f]{64}$",
        what: "the state of a sign-in to the app",
    }
}
small_number! {
    /// Where the app listens on the computer that it runs on. Only this number is ever asked for, and never an
    /// address: the server writes that itself.
    AppPort(u16, "u16"), "the port of the app", 1024..=65535
}

/// What the app wants to know from the provider who it is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum AppSignInPurpose {
    /// To sign in.
    SignIn,
    /// The same, but the provider has to ask who it is: proof for something that needs a recent sign-in.
    Again,
    /// To connect the account that is signed in in the app. The app asks about that itself, afterwards.
    Link,
}

words! { AppSignInPurpose { SignIn = "sign_in", Again = "again", Link = "link" } }

/// What the app gives the browser for its sign-in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AppSignIn {
    pub purpose: AppSignInPurpose,
    pub challenge: AppSignInChallenge,
    pub state: AppSignInState,
    pub port: AppPort,
}

/// The question whether to let the app in. It gets nothing without a yes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AppSignInQuestion {
    pub id: AppSignInId,
    pub purpose: AppSignInPurpose,
    pub provider: ProviderName,
    /// The email address of the account that the app would be signed in to. For `link`, and for an account that a
    /// yes would make, the one that the provider says, if it says any.
    pub who: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum AppSignInAnswer {
    Yes,
    No,
}

/// An answer, and to which question. Another tab may have asked a newer one meanwhile, for somebody else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AnswerAppSignIn {
    pub id: AppSignInId,
    pub answer: AppSignInAnswer,
}

/// Where the browser goes to tell the app: an address of the computer it runs on.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct AppSignInAddress {
    pub url: String,
}

/// Without the address: after a yes the code is in it.
impl fmt::Debug for AppSignInAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AppSignInAddress(..)")
    }
}

/// What the app brings to be let in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct ClaimAppSession {
    /// What the app began this for. A code that somebody was asked about for something else is worth nothing.
    pub purpose: AppSignInPurpose,
    pub code: AppSignInCode,
    pub verifier: AppSignInVerifier,
}

/// How a sign-in to the app ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "end", rename_all = "snake_case")]
pub enum AppSignInEnd {
    /// The app has its session, in the cookie that came with this.
    SignedIn,
    /// For `link`: the app is asked at `/connect` whether to connect the account.
    Asked,
    /// Nobody was signed in, and nothing was connected.
    Refused { why: SsoFailure },
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    AppSignIn::export_all(config)?;
    AppSignInQuestion::export_all(config)?;
    AnswerAppSignIn::export_all(config)?;
    AppSignInAddress::export_all(config)?;
    ClaimAppSession::export_all(config)?;
    AppSignInEnd::export_all(config)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn asked(port: &Value, state: &str) -> Value {
        json!({
            "purpose": "again", "challenge": "ab".repeat(32), "state": state, "port": port,
        })
    }

    #[test]
    fn the_app_says_a_port_and_never_an_address() {
        let state = "cd".repeat(32);
        for port in [1024, 65535] {
            let good = asked(&json!(port), &state);
            let read: AppSignIn = serde_json::from_value(good.clone()).unwrap();
            assert_eq!(read.port.get(), port);
            assert_eq!(serde_json::to_value(read).unwrap(), good);
        }
        for port in [
            json!(0),
            json!(80),
            json!(1023),
            json!(65536),
            json!(-1),
            json!("8080"),
            json!("8080@evil.test"),
        ] {
            let read = serde_json::from_value::<AppSignIn>(asked(&port, &state));
            assert!(read.is_err(), "{port}");
        }
        for bad in ["", "x", "&code=x", &"CD".repeat(32), &"cd".repeat(33)] {
            let read = serde_json::from_value::<AppSignIn>(asked(&json!(4000), bad));
            assert!(read.is_err(), "{bad}");
        }
    }

    #[test]
    fn nothing_that_lets_the_app_in_is_shown_by_debug() {
        let claim = ClaimAppSession {
            purpose: AppSignInPurpose::SignIn,
            code: AppSignInCode::from_bytes(&[0xab; 32]),
            verifier: AppSignInVerifier::from_bytes(&[0xab; 32]),
        };
        let address = AppSignInAddress {
            url: "http://127.0.0.1:4000/?code=abab".to_owned(),
        };
        let shown = format!("{claim:?} {address:?}");
        assert!(!shown.contains("abab"), "{shown}");
    }
}
