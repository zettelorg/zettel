//! What the server reads from its environment.

use std::ffi::OsString;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;

use anyhow::{Context as _, bail, ensure};
use ipnet::IpNet;
use url::Url;
use zettel_api::{PasswordSignIn, PublicLinksSwitch};
use zettel_db::WorkspaceMakers;

use crate::assistant::SecretKey;
use crate::memory::Memory;
use crate::previews::{self, LinkPreviews};
use crate::redacted::Redacted;
use crate::secret_setting::secret_setting;
use crate::setting_names;
use crate::sso::{SsoConfig, read_config};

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
    /// Whether AI clients can connect (`ZETTEL_MCP`).
    pub mcp: Mcp,
    /// Whether the server fetches what links lead to, and from where (`ZETTEL_LINK_PREVIEWS…`).
    pub link_previews: LinkPreviews,
    /// Whether pages show videos, maps and the like of other sites (`ZETTEL_EMBEDS`).
    pub embeds: Embeds,
    /// Whether pages can be read without an account, by a link (`ZETTEL_PUBLIC_LINKS`).
    pub public_links: PublicLinks,
    /// What keys of providers are sealed with (`ZETTEL_SECRET_KEY`). Without it the server keeps none.
    pub secret_key: Option<SecretKey>,
    /// Where the search indexes are kept (`ZETTEL_CACHE_DIR`). They can be made again at any time, and have the
    /// words of all pages in them.
    pub cache_dir: PathBuf,
    /// What the process may use (`ZETTEL_MEMORY`). By default, what its container or the machine has.
    pub memory: Memory,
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

    /// `ZETTEL_SECRET_KEY` alone, or the file that has it, for whoever looks at what is sealed with it.
    ///
    /// # Errors
    ///
    /// Fails if it is set and is no secret key.
    pub fn secret_key_from_env() -> anyhow::Result<Option<SecretKey>> {
        let key = std::env::var_os("ZETTEL_SECRET_KEY");
        let file = std::env::var_os("ZETTEL_SECRET_KEY_FILE");
        secret_key(
            text("ZETTEL_SECRET_KEY", key)?,
            text("ZETTEL_SECRET_KEY_FILE", file)?,
        )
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
            secret_key: secret_key(var("ZETTEL_SECRET_KEY")?, var("ZETTEL_SECRET_KEY_FILE")?)?,
            cache_dir: match var("ZETTEL_CACHE_DIR")?.map(PathBuf::from) {
                None => default_cache(),
                Some(folder) if folder.is_absolute() => folder,
                Some(folder) => bail!("ZETTEL_CACHE_DIR={folder:?} must begin with a slash"),
            },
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
            mcp: Mcp::On,
            link_previews: LinkPreviews::default(),
            embeds: Embeds::On,
            public_links: PublicLinks::On,
            secret_key: None,
            cache_dir: default_cache(),
            memory: Memory::from_mib(1024),
        }
    }
}

fn secret_key(value: Option<String>, file: Option<String>) -> anyhow::Result<Option<SecretKey>> {
    let (name, file_name) = ("ZETTEL_SECRET_KEY", "ZETTEL_SECRET_KEY_FILE");
    let in_file = file.is_some();
    let secret = secret_setting((name, value), (file_name, file))?;
    let name = if in_file { file_name } else { name };
    let key = secret.map(|secret| SecretKey::parse(name, &secret));
    key.transpose()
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
mod tests {
    use super::*;

    const DATABASE: (&str, &str) = ("DATABASE_URL", "postgres://zettel:hunter2@db/zettel");

    fn read(vars: &[(&str, &str)]) -> anyhow::Result<Config> {
        Config::read(|name| {
            let (_, value) = vars.iter().find(|(known, _)| *known == name)?;
            Some(OsString::from(value))
        })
    }

    #[test]
    fn only_the_database_url_is_required() {
        let config = read(&[DATABASE]).unwrap();
        assert_eq!(config.bind.to_string(), "127.0.0.1:8080");
        assert_eq!(config.public_url.origin(), "http://127.0.0.1:8080");
        assert!(config.trusted_proxies.is_empty());
        assert_eq!(config.database_url.expose(), DATABASE.1);
        let empty = [DATABASE, ("ZETTEL_BIND", ""), ("ZETTEL_PUBLIC_URL", " ")];
        assert_eq!(read(&empty).unwrap().bind, config.bind);

        let missing = read(&[]).unwrap_err().to_string();
        assert!(missing.contains("DATABASE_URL must be set"), "{missing}");
    }

    #[test]
    fn ai_clients_can_connect_unless_that_is_turned_off() {
        for (raw, expected) in [
            ("", Mcp::On),
            ("on", Mcp::On),
            ("off", Mcp::Off),
            // What YAML makes of these two without quotes.
            ("true", Mcp::On),
            ("false", Mcp::Off),
        ] {
            assert_eq!(
                read(&[DATABASE, ("ZETTEL_MCP", raw)]).unwrap().mcp,
                expected
            );
        }
        for bad in ["no", "Off", "0"] {
            let error = read(&[DATABASE, ("ZETTEL_MCP", bad)]).unwrap_err();
            assert!(error.to_string().contains("ZETTEL_MCP"), "{error}");
        }
    }

    #[test]
    fn everybody_makes_workspaces_unless_that_is_for_admins() {
        for (raw, expected) in [
            ("", WorkspaceMakers::Anyone),
            ("anyone", WorkspaceMakers::Anyone),
            ("admins", WorkspaceMakers::Admins),
        ] {
            let config = read(&[DATABASE, ("ZETTEL_NEW_WORKSPACES", raw)]).unwrap();
            assert_eq!(config.new_workspaces, expected);
        }
        for bad in ["admin", "Admins", "nobody", "0"] {
            let error = read(&[DATABASE, ("ZETTEL_NEW_WORKSPACES", bad)]).unwrap_err();
            let error = error.to_string();
            assert!(error.contains("must be anyone or admins"), "{error}");
        }
    }

    #[test]
    fn there_are_public_links_unless_they_are_turned_off() {
        for (raw, expected) in [
            ("", PublicLinks::On),
            ("on", PublicLinks::On),
            ("off", PublicLinks::Off),
            ("true", PublicLinks::On),
            ("false", PublicLinks::Off),
        ] {
            let config = read(&[DATABASE, ("ZETTEL_PUBLIC_LINKS", raw)]).unwrap();
            assert_eq!(config.public_links, expected);
        }
        for bad in ["no", "Off", "0"] {
            let error = read(&[DATABASE, ("ZETTEL_PUBLIC_LINKS", bad)]).unwrap_err();
            assert!(error.to_string().contains("ZETTEL_PUBLIC_LINKS"), "{error}");
        }
    }

    #[test]
    fn the_cache_has_one_place_wherever_the_server_was_started() {
        let config = |raw| read(&[DATABASE, ("ZETTEL_CACHE_DIR", raw)]);
        assert_eq!(
            config("").unwrap().cache_dir,
            std::env::temp_dir().join("zettel")
        );
        assert_eq!(
            config("/var/cache/z").unwrap().cache_dir,
            PathBuf::from("/var/cache/z")
        );
        let error = config("cache").unwrap_err().to_string();
        assert!(error.contains("ZETTEL_CACHE_DIR"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn a_variable_that_is_not_unicode_is_named_and_not_ignored() {
        use std::os::unix::ffi::OsStringExt as _;

        for name in [
            "DATABASE_URL",
            "ZETTEL_BIND",
            "ZETTEL_PUBLIC_URL",
            "ZETTEL_TRUSTED_PROXIES",
            "ZETTEL_OIDC_ISSUER",
            "ZETTEL_OIDC_CLIENT_SECRET",
            "ZETTEL_PASSWORD_SIGN_IN",
            "ZETTEL_NEW_WORKSPACES",
            "ZETTEL_MCP",
            "ZETTEL_LINK_PREVIEWS",
            "ZETTEL_LINK_PREVIEWS_ALLOW",
            "ZETTEL_LINK_PREVIEWS_REFUSE",
            "ZETTEL_EMBEDS",
            "ZETTEL_PUBLIC_LINKS",
            "ZETTEL_SECRET_KEY",
            "ZETTEL_SECRET_KEY_FILE",
            "ZETTEL_CACHE_DIR",
        ] {
            let error = Config::read(|asked| match asked {
                _ if asked == name => Some(OsString::from_vec(b"hunter2\xff".to_vec())),
                "DATABASE_URL" => Some(OsString::from(DATABASE.1)),
                _ => None,
            })
            .unwrap_err()
            .to_string();
            assert_eq!(error, format!("{name} is not valid Unicode"));
        }
    }

    #[test]
    fn the_public_url_defaults_to_the_listen_address() {
        let config = read(&[DATABASE, ("ZETTEL_BIND", "[::1]:3000")]).unwrap();
        assert_eq!(config.public_url.origin(), "http://[::1]:3000");
        assert!(read(&[DATABASE, ("ZETTEL_BIND", "localhost")]).is_err());
        for everywhere in ["0.0.0.0:8080", "[::]:8080"] {
            let bind = ("ZETTEL_BIND", everywhere);
            let error = read(&[DATABASE, bind]).unwrap_err().to_string();
            assert!(error.contains("ZETTEL_PUBLIC_URL must be set"), "{error}");
            let url = ("ZETTEL_PUBLIC_URL", "https://notes.example.org");
            assert!(read(&[DATABASE, bind, url]).is_ok());
        }
    }

    #[test]
    fn the_database_password_is_never_shown() {
        let shown = format!("{:?}", read(&[DATABASE]).unwrap());
        assert!(shown.contains("[redacted]"), "{shown}");
        assert!(!shown.contains("hunter2"), "{shown}");
    }

    #[test]
    fn a_public_url_is_an_origin_as_browsers_write_it() {
        for (raw, origin, https) in [
            (
                "https://notes.example.org",
                "https://notes.example.org",
                true,
            ),
            (
                "https://notes.example.org/",
                "https://notes.example.org",
                true,
            ),
            (
                "https://Notes.Example.ORG:443",
                "https://notes.example.org",
                true,
            ),
            ("http://192.168.1.5:80/", "http://192.168.1.5", false),
            ("http://localhost:5173", "http://localhost:5173", false),
            (
                "https://bücher.example",
                "https://xn--bcher-kva.example",
                true,
            ),
        ] {
            let url = PublicUrl::parse(raw).unwrap();
            assert_eq!((url.origin(), url.is_https()), (origin, https), "{raw}");
        }
        let url = PublicUrl::parse("https://notes.example.org/").unwrap();
        assert_eq!(url.link("/reset#ab"), "https://notes.example.org/reset#ab");
    }

    #[test]
    fn a_public_url_with_anything_else_is_refused() {
        for bad in [
            "notes.example.org",
            "ftp://notes.example.org",
            "https://",
            "https://notes.example.org/zettel",
            "https://notes.example.org?a=b",
            "https://notes.example.org/#a",
            "https://ana@notes.example.org",
            "https://ana:hunter2@notes.example.org",
        ] {
            let error = read(&[DATABASE, ("ZETTEL_PUBLIC_URL", bad)]).unwrap_err();
            assert!(!format!("{error:#}").contains("hunter2"), "{bad}");
        }
    }

    #[test]
    fn trusted_proxies_are_ranges() {
        let list = " 10.0.0.0/8, fd00::/8,,127.0.0.1/32 ";
        let config = read(&[DATABASE, ("ZETTEL_TRUSTED_PROXIES", list)]).unwrap();
        let shown: Vec<String> = config
            .trusted_proxies
            .iter()
            .map(IpNet::to_string)
            .collect();
        assert_eq!(shown, ["10.0.0.0/8", "fd00::/8", "127.0.0.1/32"]);
        for bad in ["10.0.0.1", "10.0.0.0/33", "proxy", "10.0.0.0/8 fd00::/8"] {
            assert!(
                read(&[DATABASE, ("ZETTEL_TRUSTED_PROXIES", bad)]).is_err(),
                "{bad}"
            );
        }
    }
}
