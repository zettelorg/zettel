//! What the server reads from its environment.

use std::ffi::OsString;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;

use anyhow::{Context as _, bail, ensure};
use ipnet::IpNet;
use url::Url;
use zettel_api::{Offered, PasswordSignIn, PublicLinksSwitch};
use zettel_db::WorkspaceMakers;

use crate::memory::Memory;
use crate::previews::{self, LinkPreviews};
use crate::redacted::Redacted;
use crate::secret_setting::secret_setting;
use crate::setting_names;
use crate::sso::{SsoConfig, read_config};
use crate::vault::{SecretKey, SecretKeys};

/// Default listen address when `ZETTEL_BIND` is unset.
const DEFAULT_BIND: SocketAddr = SocketAddr::new(std::net::IpAddr::V4(Ipv4Addr::LOCALHOST), 8080);

/// How this server is set up. It does not change while the server runs.
#[derive(Debug, Clone)]
pub struct Config {
    /// Where to listen (`ZETTEL_BIND`).
    pub bind: SocketAddr,
    /// How browsers reach the server (`ZETTEL_PUBLIC_URL`).
    pub public_url: PublicUrl,
    /// The proxies whose `X-Forwarded-For` counts (`ZETTEL_TRUSTED_PROXIES`).
    pub trusted_proxies: Vec<IpNet>,
    /// `DATABASE_URL`, which holds a password.
    pub database_url: Redacted<String>,
    /// The provider people can sign in through (`ZETTEL_OIDC_…`), if there is one.
    pub sso: Option<SsoConfig>,
    /// Whose password signs them in (`ZETTEL_PASSWORD_SIGN_IN`).
    pub password_sign_in: PasswordSignIn,
    /// Who makes workspaces, besides the admins of the server (`ZETTEL_NEW_WORKSPACES`).
    pub new_workspaces: WorkspaceMakers,
    /// Whether this server has anything to do with AI (`ZETTEL_AI`): the assistant, and AI clients.
    pub ai: Ai,
    /// Whether AI clients can connect (`ZETTEL_MCP`). Where [`Config::ai`] is off they cannot, whatever this says.
    pub mcp: Mcp,
    /// Whether the server fetches what links lead to, and from where (`ZETTEL_LINK_PREVIEWS…`).
    pub link_previews: LinkPreviews,
    /// Whether pages show videos, maps and the like of other sites (`ZETTEL_EMBEDS`).
    pub embeds: Embeds,
    /// Whether pages can be read without an account, by a link (`ZETTEL_PUBLIC_LINKS`).
    pub public_links: PublicLinks,
    /// What keys of providers and the addresses of public links are sealed with (`ZETTEL_SECRET_KEY`). Without it
    /// the server keeps no such key, and the addresses as they are. With the keys that were set before it
    /// (`ZETTEL_SECRET_KEY_BEFORE`).
    pub secret_key: Option<SecretKeys>,
    /// Whether search also finds pages that say the same in other words (`ZETTEL_MEANING`).
    pub meaning: ByMeaning,
    /// The folder with the model for that (`ZETTEL_MEANING_MODEL`).
    pub meaning_model: Option<PathBuf>,
    /// Where the search indexes are kept (`ZETTEL_CACHE_DIR`). They can be made again at any time, and have the
    /// words of all pages in them.
    pub cache_dir: PathBuf,
    /// What the process may use (`ZETTEL_MEMORY`). By default, what its container or the machine has.
    pub memory: Memory,
}

/// Every feature that has to do with AI, with one switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ai {
    #[default]
    On,
    /// Nothing is sent to a language model, whatever is set up, and no AI client can connect. What was set up and
    /// asked before is kept.
    Off,
}

impl From<Ai> for Offered {
    fn from(ai: Ai) -> Self {
        match ai {
            Ai::On => Self::On,
            Ai::Off => Self::Off,
        }
    }
}

/// The endpoint for AI clients, `/api/mcp`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mcp {
    #[default]
    On,
    /// There is no such address, as on a server that does not know it.
    Off,
}

fn parse_makers(raw: &str) -> anyhow::Result<WorkspaceMakers> {
    match raw.trim() {
        "anyone" => Ok(WorkspaceMakers::Anyone),
        "admins" => Ok(WorkspaceMakers::Admins),
        _ => bail!("ZETTEL_NEW_WORKSPACES={raw:?} must be anyone or admins"),
    }
}

/// Frames of other sites in pages, each after a yes of whoever reads the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Embeds {
    #[default]
    On,
    /// Browsers are told to show none, whatever is on a page.
    Off,
}

/// Search by meaning. The model runs on this server and nothing leaves it, so [`Ai`] says nothing about this.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ByMeaning {
    /// Somebody has asked for it, and is told why if it cannot be.
    On,
    /// Nobody has said anything: it is on where there is a model and enough memory, as in the container image.
    #[default]
    WherePossible,
    /// What the model has made of pages before is kept, for when this is on again.
    Off,
}

/// Public links, in every workspace of the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PublicLinks {
    #[default]
    On,
    /// Nobody makes one, and those that there are open nothing. They are kept, for when this is on again.
    Off,
}

impl From<PublicLinks> for PublicLinksSwitch {
    fn from(links: PublicLinks) -> Self {
        match links {
            PublicLinks::On => Self::On,
            PublicLinks::Off => Self::Off,
        }
    }
}

impl Config {
    /// Reads the environment, and logs what an admin should know about it.
    ///
    /// # Errors
    ///
    /// Fails if `DATABASE_URL` is missing or a variable is malformed. No
    /// message repeats `DATABASE_URL`.
    pub fn from_env() -> anyhow::Result<Self> {
        // First, because a misspelled name can be why the rest cannot be read.
        for warning in setting_names::unknown(std::env::vars_os()) {
            tracing::warn!("{warning}");
        }
        let config = Self::read(|name| std::env::var_os(name))?;
        if std::env::var_os("ZETTEL_MEMORY").is_some()
            && let Some(limit) = config.memory.is_more_than()
        {
            tracing::warn!(
                mib = config.memory.bytes() >> 20,
                limit_mib = limit >> 20,
                "ZETTEL_MEMORY is more than there is for this server, and the system may end it for that. Leave it \
                 out, and the server finds its limit by itself"
            );
        }
        if std::env::var_os("ZETTEL_PUBLIC_URL").is_none() {
            tracing::warn!(
                public_url = config.public_url.origin(),
                "ZETTEL_PUBLIC_URL is not set. Links and the cross-site check use this address"
            );
        }
        previews::tell(&config.link_previews);
        if !config.public_url.is_https() {
            tracing::warn!(
                "the public URL is plain HTTP, so sign-in cookies can be read on the way"
            );
        }
        Ok(config)
    }

    /// `DATABASE_URL` alone, for whoever only looks at the database: a backup is looked at where nothing else is set.
    ///
    /// # Errors
    ///
    /// Fails if it is missing.
    pub fn database_url_from_env() -> anyhow::Result<Redacted<String>> {
        database_url(text("DATABASE_URL", std::env::var_os("DATABASE_URL"))?)
    }

    /// `ZETTEL_SECRET_KEY` and `ZETTEL_SECRET_KEY_BEFORE` alone, or the files that have them, for whoever looks at what is
    /// sealed with them.
    ///
    /// # Errors
    ///
    /// Fails if one is set and is no secret key.
    pub fn secret_key_from_env() -> anyhow::Result<Option<SecretKeys>> {
        secret_keys(|name| text(name, std::env::var_os(name)))
    }

    /// `ZETTEL_BIND` alone, for whoever only asks the server.
    ///
    /// # Errors
    ///
    /// Fails if it is not an address with a port.
    pub fn bind_from_env() -> anyhow::Result<SocketAddr> {
        bind(text("ZETTEL_BIND", std::env::var_os("ZETTEL_BIND"))?)
    }

    /// Reads the variables through `var`. An empty one counts as unset.
    fn read(var: impl Fn(&str) -> Option<OsString>) -> anyhow::Result<Self> {
        let var = |name: &str| text(name, var(name));
        let bind = bind(var("ZETTEL_BIND")?)?;
        let public_url = var("ZETTEL_PUBLIC_URL")?;
        let public_url = public_url.map(|url| PublicUrl::parse(&url)).transpose()?;
        let database_url = database_url(var("DATABASE_URL")?)?;
        let (sso, password_sign_in) = read_config(var, public_url.as_ref())?;
        Ok(Self {
            bind,
            public_url: match public_url {
                Some(url) => url,
                None => PublicUrl::of_the_listener(bind)?,
            },
            trusted_proxies: ranges(
                "ZETTEL_TRUSTED_PROXIES",
                &var("ZETTEL_TRUSTED_PROXIES")?.unwrap_or_default(),
            )?,
            database_url,
            sso,
            password_sign_in,
            new_workspaces: var("ZETTEL_NEW_WORKSPACES")?
                .map(|word| parse_makers(&word))
                .transpose()?
                .unwrap_or_default(),
            ai: switch("ZETTEL_AI", var("ZETTEL_AI")?, Ai::On, Ai::Off)?.unwrap_or_default(),
            mcp: switch("ZETTEL_MCP", var("ZETTEL_MCP")?, Mcp::On, Mcp::Off)?.unwrap_or_default(),
            link_previews: previews::read_config(var)?,
            embeds: switch(
                "ZETTEL_EMBEDS",
                var("ZETTEL_EMBEDS")?,
                Embeds::On,
                Embeds::Off,
            )?
            .unwrap_or_default(),
            public_links: switch(
                "ZETTEL_PUBLIC_LINKS",
                var("ZETTEL_PUBLIC_LINKS")?,
                PublicLinks::On,
                PublicLinks::Off,
            )?
            .unwrap_or_default(),
            secret_key: secret_keys(var)?,
            meaning: switch(
                "ZETTEL_MEANING",
                var("ZETTEL_MEANING")?,
                ByMeaning::On,
                ByMeaning::Off,
            )?
            .unwrap_or_default(),
            meaning_model: folder("ZETTEL_MEANING_MODEL", var("ZETTEL_MEANING_MODEL")?)?,
            cache_dir: folder("ZETTEL_CACHE_DIR", var("ZETTEL_CACHE_DIR")?)?
                .unwrap_or_else(default_cache),
            memory: match var("ZETTEL_MEMORY")? {
                Some(memory) => Memory::parse(&memory)?,
                None => Memory::of_this_process(),
            },
        })
    }

    /// The setup tests use: `http://localhost:8080`, no proxies, no sign-in provider, and no
    /// database URL, because tests bring their own pool.
    #[must_use]
    pub fn for_tests() -> Self {
        Self {
            bind: DEFAULT_BIND,
            public_url: PublicUrl {
                origin: "http://localhost:8080".to_owned(),
            },
            trusted_proxies: Vec::new(),
            database_url: Redacted::new(String::new()),
            sso: None,
            password_sign_in: PasswordSignIn::Everyone,
            new_workspaces: WorkspaceMakers::Anyone,
            ai: Ai::On,
            mcp: Mcp::On,
            link_previews: LinkPreviews::default(),
            embeds: Embeds::On,
            public_links: PublicLinks::On,
            secret_key: None,
            meaning: ByMeaning::default(),
            meaning_model: None,
            cache_dir: default_cache(),
            memory: Memory::from_mib(1024),
        }
    }
}

fn secret_keys(
    var: impl Fn(&str) -> anyhow::Result<Option<String>>,
) -> anyhow::Result<Option<SecretKeys>> {
    let read = |name: &'static str, file: &'static str| {
        let in_file = var(file)?;
        let said_by = if in_file.is_some() { file } else { name };
        let secret = secret_setting((name, var(name)?), (file, in_file))?;
        anyhow::Ok(secret.map(|secret| (said_by, secret)))
    };
    let present = read("ZETTEL_SECRET_KEY", "ZETTEL_SECRET_KEY_FILE")?;
    let present = present.map(|(name, secret)| SecretKey::parse(name, &secret));
    let present = present.transpose()?;
    let Some((name, before)) = read("ZETTEL_SECRET_KEY_BEFORE", "ZETTEL_SECRET_KEY_BEFORE_FILE")?
    else {
        return Ok(present.map(SecretKeys::from));
    };
    let present = present.with_context(|| {
        format!(
            "{name} is set, and ZETTEL_SECRET_KEY is not. Put the new key there: what the old one has sealed is sealed again \
             with it"
        )
    })?;
    let keys = before
        .split_whitespace()
        .map(|key| SecretKey::parse(name, key));
    let keys = SecretKeys::from(present).after(keys.collect::<anyhow::Result<_>>()?);
    let keys = keys.with_context(|| {
        format!(
            "{name} has the same key as ZETTEL_SECRET_KEY. It is for the one that was there before, and the new one belongs \
             into ZETTEL_SECRET_KEY"
        )
    })?;
    Ok(Some(keys))
}

fn folder(name: &str, value: Option<String>) -> anyhow::Result<Option<PathBuf>> {
    let folder = value.map(PathBuf::from);
    if let Some(folder) = folder.as_ref().filter(|folder| !folder.is_absolute()) {
        bail!("{name}={folder:?} must begin with a slash");
    }
    Ok(folder)
}

fn default_cache() -> PathBuf {
    std::env::temp_dir().join("zettel")
}

/// The value of the variable `name`, or `None` when it is unset or empty. A value that is not text is
/// an error, and is not repeated: it could be `DATABASE_URL`.
pub(crate) fn text(name: &str, value: Option<OsString>) -> anyhow::Result<Option<String>> {
    let value = match value.map(OsString::into_string) {
        None => return Ok(None),
        Some(Ok(value)) => value,
        Some(Err(_not_unicode)) => bail!("{name} is not valid Unicode"),
    };
    Ok(Some(value).filter(|value| !value.trim().is_empty()))
}

fn bind(value: Option<String>) -> anyhow::Result<SocketAddr> {
    let Some(bind) = value else {
        return Ok(DEFAULT_BIND);
    };
    bind.parse().with_context(|| {
        format!("ZETTEL_BIND={bind:?} is not an IP address with a port, such as 0.0.0.0:8080")
    })
}

fn database_url(value: Option<String>) -> anyhow::Result<Redacted<String>> {
    let url = value.context(
        "DATABASE_URL must be set to a Postgres URL, e.g. postgres://user:pass@localhost/zettel",
    )?;
    Ok(Redacted::new(url))
}

/// What a setting says that is on or off. YAML makes `true` of `on` and `false` of `off` where they have no quotes, so
/// each of these settings takes both.
pub(crate) fn switch<T>(
    name: &str,
    value: Option<String>,
    on: T,
    off: T,
) -> anyhow::Result<Option<T>> {
    let Some(value) = value else { return Ok(None) };
    match value.trim() {
        "on" | "true" => Ok(Some(on)),
        "off" | "false" => Ok(Some(off)),
        _ => bail!("{name}={value:?} must be on or off, or true or false"),
    }
}

/// The ranges in a list with commas, which is what `name` is set to.
pub(crate) fn ranges(name: &str, list: &str) -> anyhow::Result<Vec<IpNet>> {
    list.split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            entry
                .parse()
                .with_context(|| format!("{name}: {entry:?} is not a range such as 10.0.0.0/8"))
        })
        .collect()
}

/// The address of this server in a browser: a scheme, a host and perhaps a port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicUrl {
    /// Written as browsers write `Origin`: lower case, without a default port.
    origin: String,
}

impl PublicUrl {
    /// Reads `ZETTEL_PUBLIC_URL`.
    ///
    /// # Errors
    ///
    /// Fails if `raw` is anything but an `http` or `https` origin. The server
    /// always lives at the root of its host, so a path is refused.
    pub fn parse(raw: &str) -> anyhow::Result<Self> {
        let url = Url::parse(raw.trim()).context("ZETTEL_PUBLIC_URL is not a URL")?;
        if !url.username().is_empty() || url.password().is_some() {
            // Before any message below, which would repeat the password.
            bail!("ZETTEL_PUBLIC_URL must not contain a user name or a password");
        }
        ensure!(
            matches!(url.scheme(), "http" | "https"),
            "ZETTEL_PUBLIC_URL={raw:?} must start with http:// or https://"
        );
        ensure!(
            url.path() == "/" && url.query().is_none() && url.fragment().is_none(),
            "ZETTEL_PUBLIC_URL={raw:?} must be only a scheme, a host and a port"
        );
        Ok(Self {
            origin: url.origin().ascii_serialization(),
        })
    }

    /// Without `ZETTEL_PUBLIC_URL`: where the server listens.
    fn of_the_listener(bind: SocketAddr) -> anyhow::Result<Self> {
        ensure!(
            !bind.ip().is_unspecified(),
            "ZETTEL_PUBLIC_URL must be set to the address that people have in their browser, such as \
             https://notes.example.org. ZETTEL_BIND={bind} is every address of this machine, and no link can lead there"
        );
        Self::parse(&format!("http://{bind}"))
    }

    /// The origin, exactly as a browser sends it in `Origin`.
    #[must_use]
    pub fn origin(&self) -> &str {
        &self.origin
    }

    /// Whether browsers reach the server over HTTPS.
    #[must_use]
    pub fn is_https(&self) -> bool {
        self.origin.starts_with("https://")
    }

    /// A link into the UI: `link("/reset#…")`.
    #[must_use]
    pub fn link(&self, path_and_fragment: &str) -> String {
        format!("{}{path_and_fragment}", self.origin)
    }
}

#[cfg(test)]
#[path = "config_reference_tests.rs"]
mod reference_tests;

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
