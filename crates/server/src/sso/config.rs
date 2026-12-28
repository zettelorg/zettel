//! The settings for single sign-on: `ZETTEL_OIDC_…` and `ZETTEL_PASSWORD_SIGN_IN`.

use anyhow::{Context as _, bail, ensure};
use zettel_api::{GroupFill, GroupRule, NewAccounts, PasswordSignIn, ProviderName};
use zettel_db::sso::{GroupRules, Provider};
use zettel_oidc::{Registration, Settings, SettingsError};

use super::PROVIDER;
use super::rules::{group_fills, workspace_rules};
use crate::PublicUrl;
use crate::config::switch;

const ISSUER: &str = "ZETTEL_OIDC_ISSUER";
const CLIENT_ID: &str = "ZETTEL_OIDC_CLIENT_ID";
const CLIENT_SECRET: &str = "ZETTEL_OIDC_CLIENT_SECRET";
const CLIENT_SECRET_FILE: &str = "ZETTEL_OIDC_CLIENT_SECRET_FILE";
const NAME: &str = "ZETTEL_OIDC_NAME";
const SCOPES: &str = "ZETTEL_OIDC_SCOPES";
const NEW_ACCOUNTS: &str = "ZETTEL_OIDC_NEW_ACCOUNTS";
const ADMIN_GROUP: &str = "ZETTEL_OIDC_ADMIN_GROUP";
pub(super) const WORKSPACES: &str = "ZETTEL_OIDC_WORKSPACES";
pub(super) const GROUPS: &str = "ZETTEL_OIDC_GROUPS";
const SESSION_DAYS: &str = "ZETTEL_OIDC_SESSION_DAYS";
const AUTO_REDIRECT: &str = "ZETTEL_OIDC_AUTO_REDIRECT";
const PASSWORD_SIGN_IN: &str = "ZETTEL_PASSWORD_SIGN_IN";
const PUBLIC_URL: &str = "ZETTEL_PUBLIC_URL";

/// What the provider is asked for unless [`SCOPES`] says something else.
pub(crate) const USUAL_SCOPES: &str = "openid profile email";

/// Every variable that means nothing without [`ISSUER`].
const NEED_THE_ISSUER: [&str; 11] = [
    CLIENT_ID,
    CLIENT_SECRET,
    CLIENT_SECRET_FILE,
    NAME,
    SCOPES,
    NEW_ACCOUNTS,
    ADMIN_GROUP,
    WORKSPACES,
    GROUPS,
    SESSION_DAYS,
    AUTO_REDIRECT,
];

/// Whether the sign-in page goes to the provider without being asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoRedirect {
    Off,
    On,
}

/// How this server signs people in through a provider.
#[derive(Debug, Clone)]
pub struct SsoConfig {
    /// Exactly as the provider writes it.
    pub issuer: String,
    pub client_id: String,
    /// What the client is made from. It holds the client secret, and hides it from `Debug`.
    pub settings: Settings,
    pub name: ProviderName,
    pub new_accounts: NewAccounts,
    /// The group whose members are admins of this server, as the provider writes it.
    pub admin_group: Option<String>,
    /// Which groups join which workspaces, no two for the same group and workspace.
    pub workspaces: Vec<GroupRule>,
    /// Which groups fill groups of workspaces.
    pub groups: Vec<GroupFill>,
    /// How long a session that began at the provider lasts, 1 to 180.
    pub session_days: u32,
    pub auto_redirect: AutoRedirect,
}

impl SsoConfig {
    /// For `Db::settle_sso`.
    #[must_use]
    pub fn provider(&self) -> Provider<'_> {
        Provider {
            issuer: &self.issuer,
            admin_group: self.admin_group.as_deref(),
            fills: &self.groups,
        }
    }

    /// For `Db::follow_groups`.
    pub(super) fn group_rules(&self) -> GroupRules<'_> {
        GroupRules {
            issuer: &self.issuer,
            workspaces: &self.workspaces,
            groups: &self.groups,
        }
    }
}

/// Reads the variables through `var`, which gives `None` for an empty one. `public_url` is the one
/// that was set, and not the default.
///
/// The provider is not asked. No message repeats a value that could be a secret in the wrong place.
pub(crate) fn read(
    var: impl Fn(&str) -> anyhow::Result<Option<String>>,
    public_url: Option<&PublicUrl>,
) -> anyhow::Result<(Option<SsoConfig>, PasswordSignIn)> {
    let words = PasswordSignIn::ALL.iter().map(|it| (it.as_str(), *it));
    let policy = one_of(PASSWORD_SIGN_IN, var(PASSWORD_SIGN_IN)?, words)?;
    let policy = policy.unwrap_or(PasswordSignIn::Everyone);
    if let Some(issuer) = var(ISSUER)?.map(trimmed) {
        ensure!(
            !issuer.contains(|c: char| c.is_whitespace() || c.is_control()),
            "{ISSUER} contains white space"
        );
        return Ok((Some(provider(var, issuer, public_url)?), policy));
    }
    for name in NEED_THE_ISSUER {
        ensure!(var(name)?.is_none(), "{name} is set, but {ISSUER} is not");
    }
    ensure!(
        policy == PasswordSignIn::Everyone,
        "{PASSWORD_SIGN_IN}=admins needs {ISSUER}: nobody else could sign in"
    );
    Ok((None, policy))
}

fn provider(
    var: impl Fn(&str) -> anyhow::Result<Option<String>>,
    issuer: String,
    public_url: Option<&PublicUrl>,
) -> anyhow::Result<SsoConfig> {
    let public_url = public_url.with_context(|| {
        format!("{ISSUER} is set, but {PUBLIC_URL} is not. The provider sends people back to it")
    })?;
    let client_id = var(CLIENT_ID)?
        .map(trimmed)
        .with_context(|| required(CLIENT_ID))?;
    let secret = client_secret(var(CLIENT_SECRET)?, var(CLIENT_SECRET_FILE)?)?;
    let scopes = var(SCOPES)?.unwrap_or_else(|| USUAL_SCOPES.to_owned());
    let registration = Registration {
        issuer: &issuer,
        client_id: &client_id,
        client_secret: &secret,
        scopes: &scopes,
        redirect_uri: &public_url.link(&format!("/api/auth/sso/{PROVIDER}/callback")),
        other_audiences: &[],
    };
    let settings =
        Settings::new(registration).map_err(|error| settings_error(error, public_url))?;
    let new_accounts = NewAccounts::ALL.iter().map(|it| (it.as_str(), *it));
    Ok(SsoConfig {
        settings,
        name: name(var(NAME)?)?,
        new_accounts: one_of(NEW_ACCOUNTS, var(NEW_ACCOUNTS)?, new_accounts)?
            .unwrap_or(NewAccounts::Invited),
        admin_group: var(ADMIN_GROUP)?.map(trimmed),
        workspaces: workspace_rules(&var(WORKSPACES)?.unwrap_or_default())?,
        groups: group_fills(&var(GROUPS)?.unwrap_or_default())?,
        session_days: session_days(var(SESSION_DAYS)?)?,
        auto_redirect: switch(
            AUTO_REDIRECT,
            var(AUTO_REDIRECT)?,
            AutoRedirect::On,
            AutoRedirect::Off,
        )?
        .unwrap_or(AutoRedirect::Off),
        issuer,
        client_id,
    })
}

/// The issuer and the group are compared with what the provider writes, character for character. White
/// space around one would never fit, and settling would then end everybody's sessions.
fn trimmed(value: String) -> String {
    value.trim().to_owned()
}

fn required(name: &str) -> String {
    format!("{ISSUER} is set, so {name} must be set too")
}

/// Names the variable to change. The rule for the address of this server is the client's, too, so
/// that there is one: `https`, or `http` on this machine.
fn settings_error(error: SettingsError, public_url: &PublicUrl) -> anyhow::Error {
    let name = match error {
        SettingsError::Issuer => ISSUER,
        SettingsError::ClientId => CLIENT_ID,
        SettingsError::ClientSecret => CLIENT_SECRET,
        SettingsError::Scopes => SCOPES,
        SettingsError::RedirectUri => {
            return anyhow::anyhow!(
                "{ISSUER} is set, but {PUBLIC_URL} is {}. Single sign-on needs https, because \
                 sign-in codes would cross the network unprotected. Put Zettel behind HTTPS, or \
                 unset {ISSUER}.",
                public_url.origin()
            );
        }
    };
    anyhow::anyhow!("{name}: {error}")
}

fn client_secret(secret: Option<String>, file: Option<String>) -> anyhow::Result<String> {
    match (secret, file) {
        (Some(secret), None) => Ok(without_line_break(&secret).to_owned()),
        (None, Some(file)) => secret_in(&file),
        (Some(_), Some(_)) => bail!("set {CLIENT_SECRET} or {CLIENT_SECRET_FILE}, not both"),
        (None, None) => bail!(required(&format!(
            "{CLIENT_SECRET} or {CLIENT_SECRET_FILE}"
        ))),
    }
}

/// The path is not repeated: somebody may have put the secret itself there.
fn secret_in(file: &str) -> anyhow::Result<String> {
    let text = std::fs::read_to_string(file)
        .with_context(|| format!("{CLIENT_SECRET_FILE} does not name a file that can be read"))?;
    let secret = without_line_break(&text);
    ensure!(
        !secret.trim().is_empty(),
        "{CLIENT_SECRET_FILE} names an empty file"
    );
    Ok(secret.to_owned())
}

/// Files end with a line break that nobody sees, and so does a Secret of Kubernetes that was made from one.
fn without_line_break(text: &str) -> &str {
    let text = text.strip_suffix('\n').unwrap_or(text);
    text.strip_suffix('\r').unwrap_or(text)
}

fn name(value: Option<String>) -> anyhow::Result<ProviderName> {
    let value = value.unwrap_or_else(|| "single sign-on".to_owned());
    ProviderName::try_from(value).with_context(|| {
        let most = ProviderName::MAX_CHARS;
        format!("{NAME} must be a name of at most {most} characters in one line, such as authentik")
    })
}

fn session_days(value: Option<String>) -> anyhow::Result<u32> {
    let Some(value) = value else { return Ok(7) };
    let days = value.trim().parse().ok();
    days.filter(|days| (1..=180).contains(days))
        .with_context(|| format!("{SESSION_DAYS}={value:?} is not a number from 1 to 180"))
}

/// The value that `value` is the word for.
fn one_of<'a, T>(
    name: &str,
    value: Option<String>,
    known: impl IntoIterator<Item = (&'a str, T)>,
) -> anyhow::Result<Option<T>> {
    let Some(value) = value else { return Ok(None) };
    let mut words = Vec::new();
    for (word, meaning) in known {
        if word == value.trim() {
            return Ok(Some(meaning));
        }
        words.push(word);
    }
    bail!("{name}={value:?} must be {}", words.join(" or "))
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
