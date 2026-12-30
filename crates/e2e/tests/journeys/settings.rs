//! Every setting that `docs/configuration.md` has: what it does, and what a wrong value says.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt as _;

use anyhow::{Context as _, Result};
use zettel_api::{InstanceRole, LoginRequest, Me, PasswordSignIn, SessionKind, SignInMethods};
use zettel_e2e::{Person, Settings, program, typed};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, PASSWORD};

/// The one place that lists the settings. `zettel-server` compares its names and its defaults with the code.
const REFERENCE: &str = include_str!("../../../../docs/configuration.md");

/// The database in the examples there.
const EXAMPLE: &str = "postgres://zettel:password@db.example.org:5432/zettel";

/// Any text is the name of a group.
const NEVER_WRONG: [&str; 1] = ["ZETTEL_OIDC_ADMIN_GROUP"];

/// The standard library of Rust reads it, whose program does not have the name in one piece.
const NOT_IN_THE_PROGRAM: [&str; 1] = ["TMPDIR"];

/// Nothing listens where the database would be.
fn nowhere() -> Result<Settings> {
    Settings::new("postgres://nobody:hunter2@127.0.0.1:1/none")
}

/// With a provider, which nobody asks.
fn complete() -> Result<Settings> {
    Ok(with_provider(nowhere()?))
}

fn with_provider(settings: Settings) -> Settings {
    settings
        .set("ZETTEL_OIDC_ISSUER", "https://auth.example.org/")
        .set("ZETTEL_OIDC_CLIENT_ID", "zettel")
        .set("ZETTEL_OIDC_CLIENT_SECRET", "hunter2")
}

/// The headings of the reference that are something in backticks.
fn headings() -> impl Iterator<Item = &'static str> {
    let lines = REFERENCE.lines();
    lines.filter_map(|line| line.strip_prefix("### `")?.strip_suffix('`'))
}

/// The variables that have a section.
fn documented() -> BTreeSet<&'static str> {
    headings().filter(|name| !name.contains(' ')).collect()
}

/// A mistake that the reference shows, with the answer to it.
#[derive(Debug)]
struct Mistake {
    section: &'static str,
    /// Lines such as `ZETTEL_MCP=false`, or a command.
    given: &'static str,
    answer: &'static str,
}

/// Every block of the reference that shows one: what was given, and below that the last words of the server.
fn mistakes() -> Result<Vec<Mistake>> {
    let sections = REFERENCE.split("\n### ").skip(1);
    let blocks = sections.flat_map(|text| {
        let section = text.lines().next().unwrap_or_default().trim_matches('`');
        let blocks = text.split("\n```console\n").skip(1);
        blocks.map(move |block| (section, block))
    });
    blocks
        .map(|(section, block)| {
            let (block, _) = block.split_once("\n```").context("no end of the block")?;
            let (given, answer) = block.split_once("\nError: ").context("no error")?;
            Ok(Mistake {
                section,
                given,
                answer,
            })
        })
        .collect()
}

/// The last words of a program that failed.
fn last_words(said: &str) -> Result<&str> {
    // The log may have a warning before it.
    let (_, reason) = said.rsplit_once("Error: ").context("no reason")?;
    Ok(reason.trim_end())
}

#[test]
fn there_is_a_wrong_value_for_everything_that_can_be_set() {
    let given: Vec<&str> = mistakes()
        .unwrap()
        .iter()
        .flat_map(|it| it.given.lines())
        .collect();
    let given = given
        .iter()
        .filter_map(|line| Some(line.split_once('=')?.0));
    let tried: BTreeSet<&str> = given.chain(NEVER_WRONG).collect();
    assert_eq!(tried, documented());
}

#[tokio::test]
async fn a_mistake_ends_with_the_words_that_the_reference_has() -> Result<()> {
    let db = TestDb::new().await?;
    let url = db.url();
    let (url, _) = url.split_once('?').unwrap_or((&url, ""));
    for mistake in mistakes()? {
        let mut settings = match mistake.section {
            section if section.starts_with("ZETTEL_OIDC_") => complete()?,
            _ => nowhere()?,
        };
        let mut arguments = Vec::new();
        for line in mistake.given.lines() {
            if let Some(command) = line.strip_prefix("zettel ") {
                arguments = command.split(' ').collect();
                continue;
            }
            let (name, value) = line.split_once('=').context("no variable")?;
            settings = settings.set(name, value.replace(EXAMPLE, url));
        }
        let run = settings.run(&arguments).await?;
        assert_eq!(run.code, 1, "{mistake:?}: {run:?}");
        assert_eq!(last_words(&run.err)?, mistake.answer, "{mistake:?}");
        assert!(!format!("{run:?}").contains("hunter2"), "{run:?}");
    }
    db.close().await
}

/// A new column needs a row in the reference, or a place in this query if it is no setting.
#[tokio::test]
async fn the_settings_in_the_database_begin_as_the_reference_says() -> Result<()> {
    let db = TestDb::left_at(None).await?;
    let made = Settings::new(&db.url())?.run(&["migrate"]).await?;
    assert_eq!(made.printed(), "The database is up to date.\n");
    let stored = "SELECT key || ' ' || coalesce(value, 'nothing')
                    FROM instance_settings s, jsonb_each_text(to_jsonb(s))
                   WHERE key NOT IN ('singleton', 'setup_token_sha256', 'claimed_at')";
    let stored = db.texts(stored, &[]).await?;
    let (_, table) = REFERENCE
        .split_once("| Name in the database ")
        .context("no table")?;
    let rows = table
        .lines()
        .skip(2)
        .take_while(|line| line.starts_with('|'));
    let documented: BTreeSet<String> = rows
        .map(|row| {
            let code: Vec<&str> = row.split('`').skip(1).step_by(2).take(2).collect();
            code.join(" ")
        })
        .collect();
    assert_eq!(
        documented,
        stored.into_iter().flatten().collect::<BTreeSet<_>>()
    );
    db.close().await
}

/// The words of its usage, which another test compares with the program, and the sections about them.
#[test]
fn every_command_of_the_program_has_a_section() {
    let mistakes = mistakes().unwrap();
    let usage = mistakes.iter().find(|it| it.given == "zettel start");
    let usage = usage.expect("the usage").answer;
    let known = usage.split("zettel ").skip(1);
    let known: BTreeSet<&str> = known
        .filter_map(|text| text.split([' ', ',']).next())
        .collect();
    let sections = headings().filter_map(|heading| heading.strip_prefix("zettel "));
    assert_eq!(sections.collect::<BTreeSet<_>>(), known);
}

/// Of the parts that are not ours the reference only names variables that are in the program.
#[test]
fn the_variables_of_other_parts_are_read_by_the_program() -> Result<()> {
    let program = std::fs::read(program("zettel")?)?;
    let program = String::from_utf8_lossy(&program);
    let (_, table) = REFERENCE
        .split_once("## Variables that other parts read\n")
        .context("no table")?;
    let table = table.split("\n#").next().unwrap_or_default();
    let names = table
        .lines()
        .filter_map(|row| row.strip_prefix("| `")?.split_once('`'));
    let names: Vec<&str> = names.map(|(name, _)| name).collect();
    assert!(names.len() > 10, "{names:?}");
    for name in names {
        let is_there = program.contains(name);
        assert_eq!(is_there, !NOT_IN_THE_PROGRAM.contains(&name), "{name}");
    }
    Ok(())
}

#[tokio::test]
async fn a_value_that_is_no_text_is_not_ignored() -> Result<()> {
    for name in documented() {
        let latin1 = OsStr::from_bytes(b"caf\xe9");
        let run = complete()?.set(name, latin1).run(&[]).await?;
        assert_eq!(
            last_words(&run.err)?,
            format!("{name} is not valid Unicode")
        );
    }
    Ok(())
}

/// Somebody has typed the command, and learns soon that nothing is there. A server says the same in its log and waits.
#[tokio::test]
async fn without_a_database_a_command_ends_and_a_server_waits() -> Result<()> {
    let mut server = complete()?.spawn()?;
    server.says("nothing answers at 127.0.0.1:1,").await?;
    assert!(!server.log().contains("hunter2"), "{}", server.log());
    // Nobody has to kill it meanwhile.
    server.terminate()?;
    assert!(server.ends().await?.success());

    let run = complete()?.run(&["migrate"]).await?;
    assert_ne!(run.code, 0);
    let said = last_words(&run.err)?;
    assert!(said.contains("127.0.0.1:1,"), "{said}");
    let said = said.replace("127.0.0.1:1,", "db.example.org:5432,");
    assert!(REFERENCE.contains(&format!("Error: {said}")), "{said}");
    assert!(!format!("{run:?}").contains("hunter2"), "{run:?}");
    Ok(())
}

/// The warning in the log that names `part` is in the reference, word for word.
fn expect_as_documented(log: &str, part: &str) -> Result<()> {
    let line = log.lines().find(|line| line.contains(part));
    let line = line.with_context(|| format!("nothing about {part}: {log}"))?;
    let (_, said) = line.split_once(" WARN ").context("no warning")?;
    assert!(REFERENCE.contains(said), "{said}");
    Ok(())
}

/// With these the server starts, and what is wrong would only show much later.
#[tokio::test]
async fn what_looks_wrong_is_in_the_log_at_the_start() -> Result<()> {
    let db = TestDb::new().await?;
    let settings = Settings::new(&db.url())?
        .set("ZETTEL_PUBLC_URL", "https://notes.example.org")
        .set("ZETTEL_LISTEN", "127.0.0.1:8080")
        .set("ZETTEL_MEMORY", "9999999GiB");
    let server = settings.start().await?;
    let log = server.log();
    expect_as_documented(&log, "ZETTEL_PUBLC_URL")?;
    assert!(!log.contains("ZETTEL_LISTEN"), "{log}");
    assert!(log.contains("ZETTEL_MEMORY is more than there is"), "{log}");
    // Nobody sits at a terminal here, and the database was made before.
    assert!(!log.contains('\u{1b}'), "{log}");
    assert!(!log.contains("already exists"), "{log}");
    server.stop().await?;

    let usual = settings.set("ZETTEL_MEMORY", "256Mi");
    let server = usual.unset("ZETTEL_PUBLC_URL").start().await?;
    assert!(!server.log().contains("ZETTEL_MEMORY"), "{}", server.log());
    assert!(!server.log().contains("not a setting"), "{}", server.log());
    server.stop().await?;
    db.close().await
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
        .set("ZETTEL_OIDC_AUTO_REDIRECT", "on")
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
