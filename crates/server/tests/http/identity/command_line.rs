//! What the real binary prints for whoever runs it.

use std::process::Output;
use std::time::Duration;

use anyhow::{Context as _, Result};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::{Child, Command};
use zettel_api::{InstanceRole, ResetToken, SetupToken};
use zettel_db::{Db, SecretHash};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, ISSUER};

const URL: &str = "https://notes.example.org";

/// A provider that nobody asks anything.
const PROVIDER: [(&str, &str); 3] = [
    ("ZETTEL_OIDC_ISSUER", "https://auth.example.org/"),
    ("ZETTEL_OIDC_CLIENT_ID", "zettel"),
    ("ZETTEL_OIDC_CLIENT_SECRET", "hunter2"),
];

/// `zettel` with its settings, and nothing else in its environment.
fn command(db: &TestDb, bind: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_zettel"));
    command
        .env_clear()
        .env("DATABASE_URL", db.url())
        .env("ZETTEL_BIND", bind)
        .env("ZETTEL_PUBLIC_URL", URL)
        .env("RUST_LOG", "off")
        .env("NO_COLOR", "1")
        .kill_on_drop(true);
    command
}

/// Runs it until it ends. It has to end by itself.
async fn finish(command: &mut Command) -> Result<Output> {
    let ended = tokio::time::timeout(Duration::from_secs(20), command.output()).await;
    Ok(ended.context("it did not end")??)
}

async fn zettel(db: &TestDb, bind: &str, arguments: &[&str]) -> Result<Output> {
    finish(command(db, bind).args(arguments)).await
}

/// What follows `before` in the only line that has it.
fn after(output: &[u8], before: &str) -> Result<String> {
    let output = String::from_utf8(output.to_vec())?;
    let mut found = output.lines().filter_map(|line| line.strip_prefix(before));
    let secret = found.next().with_context(|| format!("not in {output:?}"))?;
    assert_eq!(found.next(), None, "{output}");
    Ok(secret.to_owned())
}

/// The address is taken, so the server ends when it wants to listen. The link is there by then.
#[tokio::test]
async fn an_unclaimed_server_prints_its_setup_link_before_it_listens() -> Result<()> {
    let test_db = TestDb::new().await?;
    let db = Db::from_pool(test_db.pool().clone());
    let taken = TcpListener::bind("127.0.0.1:0").await?;
    let bind = taken.local_addr()?.to_string();
    let mut links = Vec::new();
    for _ in 0..2 {
        let output = zettel(&test_db, &bind, &[]).await?;
        assert!(!output.status.success());
        let said = "Set up Zettel: https://notes.example.org/setup#";
        let token = SetupToken::try_from(after(&output.stderr, said)?)?;
        db.check_setup_link(&SecretHash::of(&token)).await?;
        links.push(token);
    }
    let old = db.check_setup_link(&SecretHash::of(&links[0])).await;
    assert!(old.is_err(), "a restart makes a new one");

    let claim = "UPDATE instance_settings SET claimed_at = now(), setup_token_sha256 = NULL";
    test_db.run(claim, &[]).await?;
    let output = zettel(&test_db, &bind, &[]).await?;
    let said = String::from_utf8(output.stderr)?;
    assert!(!said.contains("Set up"), "{said}");
    test_db.close().await
}

/// Otherwise a stricter setting would only count once old sessions expire.
#[tokio::test]
async fn at_startup_sessions_end_that_the_settings_no_longer_allow() -> Result<()> {
    let test_db = TestDb::new().await?;
    let pool = test_db.pool();
    let root = Actor::create(pool, "Root", InstanceRole::Admin).await?;
    Actor::create(pool, "Ana", InstanceRole::User).await?;
    let taken = TcpListener::bind("127.0.0.1:0").await?;
    let bind = taken.local_addr()?.to_string();
    let left = "SELECT user_id::text FROM sessions";
    zettel(&test_db, &bind, &[]).await?;
    assert_eq!(test_db.texts(left, &[]).await?.len(), 2);

    let mut strict = command(&test_db, &bind);
    strict
        .env("ZETTEL_PASSWORD_SIGN_IN", "admins")
        .envs(PROVIDER)
        .env("RUST_LOG", "warn");
    let output = finish(&mut strict).await?;
    let root = Some(root.id.0.to_string());
    assert_eq!(test_db.texts(left, &[]).await?, [root]);
    let said = String::from_utf8(output.stdout)?;
    assert!(
        said.contains("cannot sign in") && said.contains("accounts=1"),
        "{said}"
    );
    assert!(!said.contains("ana@"), "{said}");
    test_db.close().await
}

#[tokio::test]
async fn a_reset_link_is_printed_without_starting_a_server() -> Result<()> {
    let test_db = TestDb::new().await?;
    let db = Db::from_pool(test_db.pool().clone());
    Actor::create(test_db.pool(), "Ana", InstanceRole::Admin).await?;
    let taken = TcpListener::bind("127.0.0.1:0").await?;
    let bind = taken.local_addr()?.to_string();

    let output = zettel(&test_db, &bind, &["reset-link", "Ana@example.org"]).await?;
    assert!(output.status.success(), "{output:?}");
    let token = after(&output.stdout, "https://notes.example.org/reset#")?;
    let token = SecretHash::of(&ResetToken::try_from(token)?);
    assert!(db.reset_link_valid(&token).await?);
    let said = String::from_utf8(output.stderr)?;
    assert!(!said.contains("Set up"), "{said}");

    for (arguments, why) in [
        (&["reset-link", "ben@example.org"][..], "no such account"),
        (&["reset-link", "ben"], "email address"),
        (&["reset-link"], "zettel reset-link <email>"),
        (&["reset-link", "a@b.c", "x"], "zettel reset-link <email>"),
        (&["--help"], "zettel reset-link <email>"),
    ] {
        let output = zettel(&test_db, &bind, arguments).await?;
        assert_eq!(output.status.code(), Some(1), "{arguments:?}");
        assert!(output.stdout.is_empty(), "{arguments:?}");
        let said = String::from_utf8(output.stderr)?;
        assert!(said.contains(why), "{arguments:?}: {said}");
    }
    test_db.close().await
}

#[tokio::test]
async fn people_stay_connected_when_the_provider_gets_a_new_address() -> Result<()> {
    let test_db = TestDb::new().await?;
    let ana = Actor::create(test_db.pool(), "Ana", InstanceRole::User).await?;
    ana.connect(test_db.pool(), ISSUER, None).await?;
    let (_, new) = PROVIDER[0];
    let bind = "127.0.0.1:0";
    let connected = async || test_db.texts("SELECT issuer FROM identities", &[]).await;

    // To an address that the next start would take for another provider.
    let strange = ["sso-move-issuer", ISSUER, new.trim_end_matches('/')];
    let nowhere = ["sso-move-issuer", ISSUER, new];
    for (arguments, settings) in [(strange, &PROVIDER[..]), (nowhere, &[])] {
        let mut command = command(&test_db, bind);
        let refused = finish(command.args(arguments).envs(settings.iter().copied())).await?;
        assert_eq!(refused.status.code(), Some(1), "{arguments:?}");
        let said = String::from_utf8(refused.stderr)?;
        assert!(said.contains("is not ZETTEL_OIDC_ISSUER"), "{said}");
        assert_eq!(connected().await?, [Some(ISSUER.to_owned())]);
    }

    let without_slash = ["sso-move-issuer", ISSUER.trim_end_matches('/'), new];
    let wrong = finish(command(&test_db, bind).args(without_slash).envs(PROVIDER)).await?;
    assert_eq!(wrong.status.code(), Some(1));
    assert!(String::from_utf8(wrong.stderr)?.contains("nobody is connected"));

    let right = ["sso-move-issuer", ISSUER, new];
    let moved = finish(command(&test_db, bind).args(right).envs(PROVIDER)).await?;
    assert!(moved.status.success(), "{moved:?}");
    let said = String::from_utf8(moved.stdout)?;
    assert_eq!(said, format!("Accounts moved to {new}: 1\n"));
    assert_eq!(connected().await?, [Some(new.to_owned())]);
    test_db.close().await
}

#[cfg(unix)]
async fn terminate(server: &Child) -> Result<()> {
    let pid = server.id().context("it has ended")?.to_string();
    let told = Command::new("kill").args(["-TERM", &pid]).status().await?;
    assert!(told.success());
    Ok(())
}

/// Somebody has sent half a request, and nothing since. Whoever runs the server kills it if it does not
/// stop within 10 seconds, and that could cut off a commit.
#[cfg(unix)]
#[tokio::test]
async fn half_a_request_does_not_keep_the_server_from_stopping() -> Result<()> {
    let test_db = TestDb::new().await?;
    let free = TcpListener::bind("127.0.0.1:0").await?;
    let address = free.local_addr()?;
    drop(free);
    let mut server = command(&test_db, &address.to_string()).spawn()?;
    let connect = async {
        loop {
            if let Ok(stream) = TcpStream::connect(address).await {
                break stream;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    let mut half = tokio::time::timeout(Duration::from_secs(10), connect).await?;
    half.write_all(b"GET / HTTP/1.1\r\nHost: x\r\n").await?;
    // It speaks no HTTP/2, which has no limit for a client that says hello and then nothing.
    let mut http2 = TcpStream::connect(address).await?;
    let preface = b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n\0\0\0\x04\0\0\0\0\0";
    http2.write_all(preface).await?;
    let mut answer = Vec::new();
    let closed = http2.read_to_end(&mut answer);
    // Closed or reset: both end it.
    let _ = tokio::time::timeout(Duration::from_secs(5), closed)
        .await
        .context("it speaks HTTP/2")?;
    terminate(&server).await?;
    let ended = tokio::time::timeout(Duration::from_secs(10), server.wait()).await;
    assert!(ended.context("it did not stop")??.success());
    test_db.close().await
}

/// The server is told to stop before it listens, while it waits for the database.
#[cfg(unix)]
#[tokio::test]
async fn a_server_that_is_still_starting_stops_as_cleanly() -> Result<()> {
    let test_db = TestDb::new().await?;
    let hold = "WITH held AS MATERIALIZED (SELECT 1 FROM instance_settings FOR UPDATE)
                SELECT pg_sleep(6)::text FROM held";
    let waiting = "SELECT pid::text FROM pg_stat_activity
                    WHERE datname = current_database() AND wait_event_type = 'Lock'";
    let stop = async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        let mut server = command(&test_db, "127.0.0.1:0").spawn()?;
        while test_db.texts(waiting, &[]).await?.is_empty() {
            assert_eq!(server.try_wait()?, None, "it did not wait");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        terminate(&server).await?;
        let ended = tokio::time::timeout(Duration::from_secs(3), server.wait()).await;
        anyhow::Ok(ended.context("it did not stop")??)
    };
    let (held, ended) = tokio::join!(test_db.texts(hold, &[]), stop);
    held?;
    assert!(ended?.success(), "it was killed");
    test_db.close().await
}
