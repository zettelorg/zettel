//! Every variable that the README lists: what it does, and what a wrong value says.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt as _;

use anyhow::{Context as _, Result};
use zettel_api::{InstanceRole, LoginRequest, Me, PasswordSignIn, SessionKind, SignInMethods};
use zettel_e2e::{Person, Settings, typed};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, PASSWORD};

/// Values that cannot be right, with what has to be in the sentence about each, next to the name. The
/// server stops before it looks for the database.
const WRONG: &[(&str, &str, &str)] = &[
    ("DATABASE_URL", "", "must be set to a Postgres URL"),
    (
        "DATABASE_URL",
        "mysql://zettel:hunter2@db/zettel",
        "is not a Postgres URL",
    ),
    ("ZETTEL_BIND", "localhost", "is not a socket address"),
    ("ZETTEL_PUBLIC_URL", "notes.example.org", "is not a URL"),
    (
        "ZETTEL_PUBLIC_URL",
        "https://example.org/notes",
        "a scheme, a host and a port",
    ),
    (
        "ZETTEL_TRUSTED_PROXIES",
        "10.0.0.1",
        "is not a range such as",
    ),
    ("RUST_LOG", "zettel=loud", "is not a log filter"),
    ("ZETTEL_MCP", "maybe", "must be on or off"),
    (
        "ZETTEL_NEW_WORKSPACES",
        "everyone",
        "must be anyone or admins",
    ),
    ("ZETTEL_CACHE_DIR", "cache", "must begin with a slash"),
    ("ZETTEL_MEMORY", "a lot", "must be a number with MiB or GiB"),
    ("ZETTEL_OIDC_ISSUER", "auth example", "contains white space"),
    ("ZETTEL_OIDC_CLIENT_ID", "", "must be set too"),
    ("ZETTEL_OIDC_CLIENT_SECRET", "", "must be set too"),
    ("ZETTEL_OIDC_CLIENT_SECRET_FILE", "/nowhere", "not both"),
    ("ZETTEL_OIDC_NAME", "\u{202e}", "text direction overrides"),
    ("ZETTEL_OIDC_SCOPES", "profile", "openid"),
    (
        "ZETTEL_OIDC_NEW_ACCOUNTS",
        "everybody",
        "must be invited or anyone",
    ),
    (
        "ZETTEL_OIDC_WORKSPACES",
        "family",
        "is not group=workspace:admin",
    ),
    (
        "ZETTEL_OIDC_SESSION_DAYS",
        "181",
        "is not a number from 1 to 180",
    ),
    ("ZETTEL_OIDC_AUTO_REDIRECT", "yes", "must be true or false"),
    (
        "ZETTEL_PASSWORD_SIGN_IN",
        "nobody",
        "must be everyone or admins",
    ),
];

/// Any text is the name of a group.
const NEVER_WRONG: [&str; 1] = ["ZETTEL_OIDC_ADMIN_GROUP"];

/// With a provider, which nobody asks. Nothing listens where the database would be.
fn complete() -> Result<Settings> {
    Ok(with_provider(Settings::new(
        "postgres://nobody:hunter2@127.0.0.1:1/none",
    )?))
}

fn with_provider(settings: Settings) -> Settings {
    settings
        .set("ZETTEL_OIDC_ISSUER", "https://auth.example.org/")
        .set("ZETTEL_OIDC_CLIENT_ID", "zettel")
        .set("ZETTEL_OIDC_CLIENT_SECRET", "hunter2")
}

/// The names in the two tables of the README.
fn documented() -> BTreeSet<&'static str> {
    let rows = include_str!("../../../../README.md").lines();
    let names = rows.filter_map(|row| row.strip_prefix("| `")?.split_once('`'));
    let names = names.map(|(name, _)| name);
    // The file is not in a row of its own.
    names.chain(["ZETTEL_OIDC_CLIENT_SECRET_FILE"]).collect()
}

#[test]
fn there_is_a_wrong_value_for_everything_that_can_be_set() {
    let wrong = WRONG.iter().map(|(name, _, _)| *name);
    let tried: BTreeSet<&str> = wrong.chain(NEVER_WRONG).collect();
    assert_eq!(tried, documented());
}

#[tokio::test]
async fn a_wrong_value_stops_the_start_with_a_sentence_that_names_it() -> Result<()> {
    for (name, value, why) in WRONG {
        let run = complete()?.set(name, value).run(&[]).await?;
        assert_ne!(run.code, 0, "{name}={value:?}");
        // The log may have a warning before it. The last words are the reason.
        let (_, said) = run.err.rsplit_once("Error: ").context("no reason")?;
        assert!(said.contains(name) && said.contains(why), "{name}: {said}");
        assert!(!format!("{run:?}").contains("hunter2"), "{run:?}");
        assert!(!said.contains("stack backtrace"), "{said}");
    }
    Ok(())
}

#[tokio::test]
async fn a_value_that_is_no_text_is_not_ignored() -> Result<()> {
    for name in documented() {
        let latin1 = OsStr::from_bytes(b"caf\xe9");
        let run = complete()?.set(name, latin1).run(&[]).await?;
        let (_, said) = run.err.rsplit_once("Error: ").context("no reason")?;
        assert_eq!(said.trim(), format!("{name} is not valid Unicode"));
    }
    Ok(())
}

/// What is not there cannot be waited for either: whoever starts the server learns of it.
#[tokio::test]
async fn without_a_database_the_server_does_not_start() -> Result<()> {
    let run = complete()?.run(&[]).await?;
    assert_ne!(run.code, 0);
    assert!(run.err.contains("connecting to DATABASE_URL"), "{run:?}");
    assert!(!format!("{run:?}").contains("hunter2"), "{run:?}");
    Ok(())
}

#[tokio::test]
async fn what_is_set_is_what_the_server_does() -> Result<()> {
    let db = TestDb::new().await?;
    db.run("UPDATE instance_settings SET claimed_at = now()", &[])
        .await?;
    let root = Actor::create(db.pool(), "Root", InstanceRole::Admin).await?;
    let settings = Settings::new(&db.url())?
        .set("RUST_LOG", "warn,zettel=info")
        .set("ZETTEL_TRUSTED_PROXIES", "127.0.0.0/8")
        .set("ZETTEL_PUBLIC_URL", "https://notes.example.org");
    let secret = std::env::temp_dir().join(format!("zettel-e2e-secret-{}", std::process::id()));
    std::fs::write(&secret, "hunter2\n")?;
    let with_provider = with_provider(settings.clone())
        .unset("ZETTEL_OIDC_CLIENT_SECRET")
        .set("ZETTEL_OIDC_CLIENT_SECRET_FILE", &secret)
        .set("ZETTEL_OIDC_NAME", "authentik")
        .set("ZETTEL_OIDC_AUTO_REDIRECT", "true")
        .set("ZETTEL_PASSWORD_SIGN_IN", "admins");

    // ZETTEL_PUBLIC_URL: over HTTPS the cookie may go nowhere else.
    let server = settings.start().await?;
    let browser = Person::stranger(server.url())?;
    let login = LoginRequest {
        email: typed(&root.email)?,
        password: typed(PASSWORD)?,
        kind: SessionKind::Browser,
    };
    let login = browser.call("start_session", &[]).body(&login);
    let login = login.header("x-forwarded-for", "203.0.113.7");
    login.get::<Me>().await?;
    let (_, cookie) = browser.credential().context("no cookie")?;
    assert!(cookie.starts_with("__Host-"), "{cookie}");
    // ZETTEL_TRUSTED_PROXIES: the address that the proxy names is the one that is shown.
    let addresses = "SELECT host(ip) FROM sessions WHERE ip IS NOT NULL";
    let addresses = db.texts(addresses, &[]).await?;
    assert_eq!(addresses, [Some("203.0.113.7".to_owned())]);
    // RUST_LOG: the parts that were asked for, and no others.
    let log = server.log();
    assert!(log.contains("INFO zettel: listening"), "{log}");
    assert!(!log.contains("INFO sqlx"), "{log}");
    server.stop().await?;

    let server = with_provider.start().await?;
    let browser = Person::stranger(server.url())?;
    let methods = browser.call("list_sign_in_methods", &[]);
    let methods: SignInMethods = methods.get().await?;
    assert_eq!(methods.password, PasswordSignIn::Admins);
    let [provider] = &methods.providers[..] else {
        panic!("{methods:?}");
    };
    assert_eq!(provider.name.as_str(), "authentik");
    assert_eq!(methods.redirect_to.as_ref(), Some(&provider.key));
    server.stop().await?;
    std::fs::remove_file(secret)?;
    db.close().await
}
