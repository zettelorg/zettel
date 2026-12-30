use anyhow::{Context as _, Result};
use tokio::io::AsyncWriteExt as _;
use tokio::net::{TcpListener, TcpStream};
use zettel_test_support::TestDb;

use super::*;
use crate::connect::read_url;

#[test]
fn a_password_that_ends_the_address_is_explained_and_not_shown() {
    for cut in ["/", "?", "#"] {
        let error = read_url(&format!("postgres://a:hunter{cut}2@db/a")).unwrap_err();
        let error = format!("{error:#}");
        assert!(
            error.contains("%23") && !error.contains("hunter"),
            "{error}"
        );
        // Its beginning looks like a port.
        let url = format!("postgres://a:4711{cut}2@db/a");
        let error = nothing_answers(&url, &read_url(&url).unwrap());
        assert!(error.contains("%23") && !error.contains("4711"), "{error}");
    }
    let url = "postgres://a:hunter2@db:4711/a";
    let error = nothing_answers(url, &read_url(url).unwrap());
    assert!(
        error.contains(" db:4711,") && !error.contains("hunter2"),
        "{error}"
    );
}

/// What Postgres says when it lets nobody in, for this reason.
fn refusal(code: &str, text: &str) -> Vec<u8> {
    let said = format!("SFATAL\0VFATAL\0C{code}\0M{text}\0\0");
    let length = u32::try_from(said.len() + 4).unwrap();
    [b"E", &length.to_be_bytes()[..], said.as_bytes()].concat()
}

fn starting() -> Vec<u8> {
    refusal("57P03", "the system is starting up")
}

/// What becomes of a program that waits for `limit` for somebody who listens like Postgres and has only this answer,
/// and how often it has asked.
async fn refused_by(answer: &[u8], limit: Duration) -> Result<(String, usize)> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("postgres://a:hunter2@{}/a", listener.local_addr()?);
    let mut open = Vec::new();
    let answering = async {
        loop {
            let (mut stream, _) = listener.accept().await?;
            stream.write_all(answer).await?;
            open.push(stream);
        }
    };
    let options = read_url(&url)?;
    let error = tokio::select! {
        reached = reach(&url, &options, Use::Changes, limit) => reached.err().context("it connected")?,
        ended = answering => return ended,
    };
    Ok((format!("{error:#}"), open.len()))
}

#[tokio::test]
async fn a_server_that_is_not_ready_is_not_taken_for_one_that_is_not_there() -> Result<()> {
    let limit = FIRST_PAUSE * 4;
    let starting = starting();
    let ((starting, asked), (silent, _)) =
        tokio::try_join!(refused_by(&starting, limit), refused_by(&[], limit))?;
    assert!(starting.contains("is starting up"), "{starting}");
    assert!(!starting.contains("nothing answers"), "{starting}");
    assert!(asked > 1, "it was asked once");
    assert!(silent.contains("nothing answers at 127.0.0.1:"), "{silent}");
    Ok(())
}

/// It says that it is starting, and then nothing more in the time that is left.
#[tokio::test]
async fn the_last_try_does_not_hide_the_reason_of_those_before_it() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("postgres://a@{}/a", listener.local_addr()?);
    let mut open = Vec::new();
    let answering = async {
        let (mut first, _) = listener.accept().await?;
        first.write_all(&starting()).await?;
        loop {
            let (silent, _) = listener.accept().await?;
            open.push(silent);
        }
    };
    let options = read_url(&url)?;
    let error = tokio::select! {
        reached = reach(&url, &options, Use::Changes, FIRST_PAUSE * 4) => reached.err().context("it connected")?,
        ended = answering => return ended,
    };
    let error = format!("{error:#}");
    assert!(error.contains("is starting up"), "{error}");
    Ok(())
}

/// Nobody makes the password right by waiting.
#[tokio::test]
async fn what_waiting_does_not_help_with_ends_at_once() -> Result<()> {
    for (code, text) in [
        ("28P01", "password authentication failed for user \"a\""),
        ("3D000", "database \"a\" does not exist"),
    ] {
        let (error, asked) = refused_by(&refusal(code, text), FOR_A_SERVER).await?;
        assert!(error.contains(text), "{error}");
        assert!(error.contains("DATABASE_URL"), "{error}");
        assert_eq!(asked, 1, "{error}");
    }
    Ok(())
}

/// As after a power cut: it refuses, and then it is there.
#[tokio::test]
async fn whoever_waits_is_let_in_once_postgres_is_there() -> Result<()> {
    let test_db = TestDb::new().await?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let url = test_db.url_through(listener.local_addr()?);
    let answering = async {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().await?;
            stream.write_all(&starting()).await?;
        }
        let (mut client, _) = listener.accept().await?;
        let mut server = TcpStream::connect(test_db.server()).await?;
        tokio::io::copy_bidirectional(&mut client, &mut server).await?;
        std::future::pending::<Result<()>>().await
    };
    let options = read_url(&url)?;
    tokio::select! {
        reached = reach(&url, &options, Use::Changes, FOR_A_SERVER) => reached?.close().await?,
        ended = answering => return ended,
    }
    test_db.close().await
}

#[tokio::test]
async fn a_postgres_that_takes_no_changes_is_only_for_whoever_looks() -> Result<()> {
    let test_db = TestDb::new().await?;
    let url = test_db.url();
    let copy = read_url(&url)?.options([("default_transaction_read_only", "on")]);
    let refused = reach(&url, &copy, Use::Changes, FIRST_PAUSE * 2).await;
    let refused = format!("{:#}", refused.err().context("it would write there")?);
    assert!(refused.contains("takes no changes now"), "{refused}");
    let looks = reach(&url, &copy, Use::Looks, FOR_A_COMMAND).await?;
    looks.close().await?;
    test_db.close().await
}
