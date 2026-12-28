//! What the server reads from its environment.

use std::ffi::OsString;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;

use anyhow::{Context as _, bail, ensure};
use ipnet::IpNet;
use tracing_subscriber::EnvFilter;
use url::Url;
use zettel_api::{PasswordSignIn, PublicLinksSwitch};

use crate::memory::Memory;
use crate::redacted::Redacted;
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
    /// Whether AI clients can connect (`ZETTEL_MCP`).
    pub mcp: Mcp,
    /// Whether pages can be read without an account, by a link (`ZETTEL_PUBLIC_LINKS`).
    pub public_links: PublicLinks,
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

impl Mcp {
    fn parse(raw: &str) -> anyhow::Result<Self> {
        match raw {
            "on" => Ok(Self::On),
            "off" => Ok(Self::Off),
            _ => bail!("ZETTEL_MCP={raw:?} must be on or off"),
        }
    }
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

impl PublicLinks {
    fn parse(raw: &str) -> anyhow::Result<Self> {
        match raw {
            "on" => Ok(Self::On),
            "off" => Ok(Self::Off),
            _ => bail!("ZETTEL_PUBLIC_LINKS={raw:?} must be on or off"),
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
        let config = Self::read(|name| std::env::var_os(name))?;
        if std::env::var_os("ZETTEL_PUBLIC_URL").is_none() {
            tracing::warn!(
                public_url = config.public_url.origin(),
                "ZETTEL_PUBLIC_URL is not set. Links and the cross-site check use this address"
            );
        }
        if !config.public_url.is_https() {
            tracing::warn!(
                "the public URL is plain HTTP, so sign-in cookies can be read on the way"
            );
        }
        Ok(config)
    }

    /// Reads the variables through `var`. An empty one counts as unset.
    fn read(var: impl Fn(&str) -> Option<OsString>) -> anyhow::Result<Self> {
        let var = |name: &str| text(name, var(name));
        let bind = match var("ZETTEL_BIND")? {
            Some(bind) => bind
                .parse()
                .with_context(|| format!("ZETTEL_BIND={bind:?} is not a socket address"))?,
            None => DEFAULT_BIND,
        };
        let public_url = var("ZETTEL_PUBLIC_URL")?;
        let public_url = public_url.map(|url| PublicUrl::parse(&url)).transpose()?;
        let database_url = var("DATABASE_URL")?.context(
            "DATABASE_URL must be set to a Postgres URL, e.g. postgres://user:pass@localhost/zettel",
        )?;
        let (sso, password_sign_in) = read_config(var, public_url.as_ref())?;
        Ok(Self {
            bind,
            public_url: match public_url {
                Some(url) => url,
                None => PublicUrl::parse(&format!("http://{bind}"))?,
            },
            trusted_proxies: parse_proxies(&var("ZETTEL_TRUSTED_PROXIES")?.unwrap_or_default())?,
            database_url: Redacted::new(database_url),
            sso,
            password_sign_in,
            mcp: var("ZETTEL_MCP")?
                .map(|word| Mcp::parse(&word))
                .transpose()?
                .unwrap_or_default(),
            public_links: var("ZETTEL_PUBLIC_LINKS")?
                .map(|word| PublicLinks::parse(&word))
                .transpose()?
                .unwrap_or_default(),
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
            mcp: Mcp::On,
            public_links: PublicLinks::On,
            cache_dir: default_cache(),
            memory: Memory::from_mib(1024),
        }
    }
}

fn default_cache() -> PathBuf {
    std::env::temp_dir().join("zettel")
}

/// The value of the variable `name`, or `None` when it is unset or empty. A value that is not text is
/// an error, and is not repeated: it could be `DATABASE_URL`.
fn text(name: &str, value: Option<OsString>) -> anyhow::Result<Option<String>> {
    let value = match value.map(OsString::into_string) {
        None => return Ok(None),
        Some(Ok(value)) => value,
        Some(Err(_not_unicode)) => bail!("{name} is not valid Unicode"),
    };
    Ok(Some(value).filter(|value| !value.trim().is_empty()))
}

/// Libraries that write what they are given into the log, at any length. The one that speaks MCP has several lines for
/// every request, with whatever a client has sent, and a program could fill the disk: the server has a line of its own
/// for each call. The two that read HTML have one for each word of the notes that somebody imports, at `debug`.
const TALKATIVE: [&str; 3] = ["rmcp", "html5ever", "markup5ever"];

/// What to log, from `RUST_LOG`: `info` when it is unset or empty. Nothing from the libraries that say too much,
/// unless one is named.
///
/// # Errors
///
/// Fails if a part of `RUST_LOG` is not a filter, so that a typing error does
/// not silently log something else.
pub fn log_filter_from_env() -> anyhow::Result<EnvFilter> {
    log_filter(std::env::var_os("RUST_LOG"))
}

fn log_filter(raw: Option<OsString>) -> anyhow::Result<EnvFilter> {
    let mut filter = text("RUST_LOG", raw)?.unwrap_or_else(|| "info".to_owned());
    for library in TALKATIVE {
        if !filter.contains(library) {
            filter = format!("{filter},{library}=off");
        }
    }
    EnvFilter::builder().parse(&filter).with_context(|| {
        format!("RUST_LOG={filter:?} is not a log filter such as info,zettel_db=debug")
    })
}

fn parse_proxies(list: &str) -> anyhow::Result<Vec<IpNet>> {
    list.split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            entry.parse().with_context(|| {
                format!("ZETTEL_TRUSTED_PROXIES: {entry:?} is not a range such as 10.0.0.0/8")
            })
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
        for (raw, expected) in [("", Mcp::On), ("on", Mcp::On), ("off", Mcp::Off)] {
            assert_eq!(
                read(&[DATABASE, ("ZETTEL_MCP", raw)]).unwrap().mcp,
                expected
            );
        }
        for bad in ["false", "Off", "0"] {
            let error = read(&[DATABASE, ("ZETTEL_MCP", bad)]).unwrap_err();
            assert!(error.to_string().contains("ZETTEL_MCP"), "{error}");
        }
    }

    #[test]
    fn there_are_public_links_unless_they_are_turned_off() {
        for (raw, expected) in [
            ("", PublicLinks::On),
            ("on", PublicLinks::On),
            ("off", PublicLinks::Off),
        ] {
            let config = read(&[DATABASE, ("ZETTEL_PUBLIC_LINKS", raw)]).unwrap();
            assert_eq!(config.public_links, expected);
        }
        for bad in ["false", "Off", "0"] {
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
            "ZETTEL_MCP",
            "ZETTEL_PUBLIC_LINKS",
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
    fn the_log_filter_has_a_default_unless_it_is_set_and_refuses_what_it_cannot_read() {
        let filter = |raw: Option<&str>| log_filter(raw.map(OsString::from));
        for unset in [None, Some(""), Some(" ")] {
            let filter = filter(unset).unwrap().to_string();
            for library in TALKATIVE {
                let is_off = filter.contains(&format!("{library}=off"));
                assert!(is_off, "{unset:?}: {filter}");
            }
            assert!(filter.split(',').any(|part| part == "info"), "{filter}");
        }
        let set = filter(Some("warn,zettel_db=debug")).unwrap().to_string();
        assert!(
            set.contains("zettel_db=debug") && set.contains("rmcp=off"),
            "{set}"
        );
        let named = filter(Some("info,rmcp=debug")).unwrap().to_string();
        assert!(
            named.contains("rmcp=debug") && !named.contains("rmcp=off"),
            "{named}"
        );
        for bad in ["zettel=loud", "warn,a=b=c"] {
            let error = format!("{:#}", filter(Some(bad)).unwrap_err());
            assert!(error.contains("RUST_LOG"), "{error}");
            assert!(error.contains(bad), "{error}");
        }
    }

    #[test]
    fn the_public_url_defaults_to_the_listen_address() {
        let config = read(&[DATABASE, ("ZETTEL_BIND", "[::1]:3000")]).unwrap();
        assert_eq!(config.public_url.origin(), "http://[::1]:3000");
        assert!(read(&[DATABASE, ("ZETTEL_BIND", "localhost")]).is_err());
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
