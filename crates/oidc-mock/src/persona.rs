use base64::Engine as _;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use ring::digest;
use serde_json::{Map, Value, json};

/// Somebody with an account at the provider, described the way authentik does it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Persona {
    /// `sub`: 64 hexadecimal characters.
    pub subject: String,
    /// `sid`: the session that began when they logged in.
    pub session: String,
    pub email: String,
    /// authentik says `false` about everyone.
    pub email_verified: bool,
    pub name: String,
    pub username: String,
    pub groups: Vec<String>,
    /// How many seconds ago they logged in.
    pub logged_in_ago: i64,
}

impl Persona {
    /// Somebody in no group who has just logged in. The same user name always gives the same
    /// person.
    #[must_use]
    pub fn new(username: &str) -> Self {
        let hash =
            |what: &str| digest::digest(&digest::SHA256, format!("{what} {username}").as_bytes());
        let subject: String = hash("subject")
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        Self {
            subject,
            session: BASE64_URL_SAFE_NO_PAD.encode(hash("session")),
            email: format!("{username}@example.test"),
            email_verified: false,
            name: format!("{username} Example"),
            username: username.to_owned(),
            groups: Vec::new(),
            logged_in_ago: 0,
        }
    }

    /// The claims of the `profile` and `email` scopes, and who it is.
    pub(crate) fn claims(&self) -> Map<String, Value> {
        let claims = json!({
            "sub": self.subject,
            "email": self.email,
            "email_verified": self.email_verified,
            "name": self.name,
            "given_name": self.name,
            "preferred_username": self.username,
            "nickname": self.username,
            "groups": self.groups,
        });
        claims.as_object().cloned().unwrap_or_default()
    }
}
