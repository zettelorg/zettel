//! Secrets that travel once: in a link's fragment, or when an API token is made. Session tokens
//! are not here, because they only ever travel in a cookie.

use sha2::{Digest as _, Sha256};
use ts_rs::TS as _;

use crate::newtypes::{SecretError, is_hex_secret, redacted_debug, wire_secret};

wire_secret! {
    /// Printed by a server that nobody has claimed yet; whoever holds it becomes its first admin.
    SetupToken
}
wire_secret! {
    /// Proves that its holder was invited to a workspace.
    InviteToken
}
wire_secret! {
    /// Lets its holder choose a new password for one account.
    ResetToken
}
wire_secret! {
    /// Lets the sign-in provider say who there is and who is in which group (SCIM), and nothing else.
    ScimSecret
}
wire_secret! {
    /// Lets whoever has it read one page and what its public link shows with it, and nothing else.
    PublicLinkSecret
}

/// What a program sends as `Authorization: Bearer …`: `ztl_pat_`, 64 hexadecimal digits, and the
/// first 8 digits of their SHA-256, by which a mistyped token is refused without a query.
#[derive(
    Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, utoipa::ToSchema, ts_rs::TS,
)]
#[serde(try_from = "String", into = "String")]
#[schema(value_type = String, min_length = 80, max_length = 80, format = "secret")]
#[ts(type = "string")]
pub struct ApiTokenSecret(String);
redacted_debug!(ApiTokenSecret);

impl ApiTokenSecret {
    const PREFIX: &'static str = "ztl_pat_";
    const CHECKSUM_CHARS: usize = 8;

    /// Writes `random` the way it travels.
    #[must_use]
    pub fn from_bytes(random: &[u8; 32]) -> Self {
        let digits = hex::encode(random);
        let checksum = Self::checksum(&digits);
        Self(format!("{}{digits}{checksum}", Self::PREFIX))
    }

    /// The secret itself, to show once or to hash.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// The end of the secret, by which people tell their tokens apart. It is part of the checksum.
    #[must_use]
    pub fn last_four(&self) -> &str {
        let (_, last) = self.0.split_at(self.0.len() - 4);
        last
    }

    fn checksum(digits: &str) -> String {
        let mut checksum = hex::encode(Sha256::digest(digits));
        checksum.truncate(Self::CHECKSUM_CHARS);
        checksum
    }

    fn is_valid(raw: &str) -> bool {
        raw.strip_prefix(Self::PREFIX)
            .and_then(|rest| rest.split_at_checked(64))
            .is_some_and(|(digits, checksum)| {
                is_hex_secret(digits) && checksum == Self::checksum(digits)
            })
    }
}

impl TryFrom<String> for ApiTokenSecret {
    type Error = SecretError;

    fn try_from(secret: String) -> Result<Self, Self::Error> {
        if Self::is_valid(&secret) {
            Ok(Self(secret))
        } else {
            Err(SecretError)
        }
    }
}

impl From<ApiTokenSecret> for String {
    fn from(secret: ApiTokenSecret) -> Self {
        secret.0
    }
}

/// An address that holds a secret. Whoever opens it joins a workspace or chooses a new password, once, with the
/// secret in the fragment; or reads a page by its public link, where the secret is in the path.
#[derive(
    Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, utoipa::ToSchema, ts_rs::TS,
)]
#[serde(transparent)]
#[schema(value_type = String, format = "secret")]
#[ts(type = "string")]
pub struct SecretUrl(String);
redacted_debug!(SecretUrl);

impl SecretUrl {
    #[must_use]
    pub fn new(url: String) -> Self {
        Self(url)
    }

    /// The address itself, to show once.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    SetupToken::export_all(config)?;
    InviteToken::export_all(config)?;
    ResetToken::export_all(config)?;
    PublicLinkSecret::export_all(config)?;
    ApiTokenSecret::export_all(config)?;
    SecretUrl::export_all(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RANDOM: [u8; 32] = [0xab; 32];

    #[test]
    fn a_secret_has_exactly_one_form() {
        let good = "ab".repeat(32);
        assert_eq!(InviteToken::from_bytes(&RANDOM).expose(), good);
        assert!(InviteToken::try_from(good.clone()).is_ok());
        for bad in [
            String::new(),
            good.to_uppercase(),
            format!("{good}a"),
            good.replacen('a', "g", 1),
            good.replacen("ab", "é", 1),
            format!(" {}", &good[1..]),
        ] {
            assert_eq!(
                InviteToken::try_from(bad.clone()),
                Err(SecretError),
                "{bad}"
            );
        }
    }

    #[test]
    fn no_secret_is_shown_by_debug_or_by_its_error() {
        let shown = format!(
            "{:?} {:?} {:?} {:?} {:?}",
            SetupToken::from_bytes(&RANDOM),
            InviteToken::from_bytes(&RANDOM),
            ResetToken::from_bytes(&RANDOM),
            ApiTokenSecret::from_bytes(&RANDOM),
            SecretUrl::new("https://notes.example.org/reset#abcdef".to_owned()),
        );
        assert_eq!(
            shown,
            "SetupToken(..) InviteToken(..) ResetToken(..) ApiTokenSecret(..) SecretUrl(..)"
        );
        let error = serde_json::from_str::<ResetToken>(r#""abcdef""#).unwrap_err();
        assert!(!error.to_string().contains("abcdef"), "{error}");
    }

    #[test]
    fn an_api_token_with_a_wrong_checksum_is_refused() {
        let good = ApiTokenSecret::from_bytes(&RANDOM);
        let text = good.expose().to_owned();
        assert_eq!(text.len(), 80);
        assert!(text.starts_with("ztl_pat_abab"), "{text}");
        assert!(text.ends_with(good.last_four()));
        assert_eq!(ApiTokenSecret::try_from(text.clone()), Ok(good));
        for bad in [
            text.replacen("abab", "abac", 1),
            format!("{}0", &text[..79]),
            format!("{text}0"),
            text[..72].to_owned(),
            text[8..].to_owned(),
            text.replacen("ztl_pat_", "ZTL_PAT_", 1),
            text.to_uppercase(),
            "ztl_pat_".to_owned(),
            format!("ztl_pat_{}", "é".repeat(36)),
            String::new(),
        ] {
            assert_eq!(
                ApiTokenSecret::try_from(bad.clone()),
                Err(SecretError),
                "{bad}"
            );
        }
    }
}
