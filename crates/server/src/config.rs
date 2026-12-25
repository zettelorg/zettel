//! What the server reads from its environment.

use std::net::{Ipv4Addr, SocketAddr};

use anyhow::{Context as _, bail, ensure};
use ipnet::IpNet;
use url::Url;

use crate::redacted::Redacted;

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
}

impl Config {
    /// Reads the environment, and logs what an admin should know about it.
    ///
    /// # Errors
    ///
    /// Fails if `DATABASE_URL` is missing or a variable is malformed. No
    /// message repeats `DATABASE_URL`.
    pub fn from_env() -> anyhow::Result<Self> {
        let config = Self::read(|name| std::env::var(name).ok())?;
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
    fn read(var: impl Fn(&str) -> Option<String>) -> anyhow::Result<Self> {
        let var = |name: &str| var(name).filter(|value| !value.trim().is_empty());
        let bind = match var("ZETTEL_BIND") {
            Some(bind) => bind
                .parse()
                .with_context(|| format!("ZETTEL_BIND={bind:?} is not a socket address"))?,
            None => DEFAULT_BIND,
        };
        let public_url = var("ZETTEL_PUBLIC_URL").unwrap_or_else(|| format!("http://{bind}"));
        let database_url = var("DATABASE_URL").context(
            "DATABASE_URL must be set to a Postgres URL, e.g. postgres://user:pass@localhost/zettel",
        )?;
        Ok(Self {
            bind,
            public_url: PublicUrl::parse(&public_url)?,
            trusted_proxies: parse_proxies(&var("ZETTEL_TRUSTED_PROXIES").unwrap_or_default())?,
            database_url: Redacted::new(database_url),
        })
    }

    /// The setup tests use: `http://localhost:8080`, no proxies, and no database URL, because
    /// tests bring their own pool.
    #[must_use]
    pub fn for_tests() -> Self {
        Self {
            bind: DEFAULT_BIND,
            public_url: PublicUrl {
                origin: "http://localhost:8080".to_owned(),
            },
            trusted_proxies: Vec::new(),
            database_url: Redacted::new(String::new()),
        }
    }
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
mod tests {
    use super::*;

    const DATABASE: (&str, &str) = ("DATABASE_URL", "postgres://zettel:hunter2@db/zettel");

    fn read(vars: &[(&str, &str)]) -> anyhow::Result<Config> {
        Config::read(|name| {
            let (_, value) = vars.iter().find(|(known, _)| *known == name)?;
            Some((*value).to_owned())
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
