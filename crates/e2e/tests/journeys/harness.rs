//! The promises of `crates/e2e/src`.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::{Context as _, Result, ensure};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio::task::JoinSet;
use zettel_e2e::{Commit, Stage, Wire, free_address, until};
use zettel_test_support::container::is_alive;

#[tokio::test]
async fn a_test_that_panics_leaves_no_server_behind() -> Result<()> {
    let (tell, told) = oneshot::channel();
    let mut test = JoinSet::new();
    test.spawn(async move {
        let stage = Stage::new().await.unwrap();
        tell.send(stage.server.id().unwrap()).unwrap();
        panic!("a test that fails");
    });
    let id = told.await?;
    let ended = test.join_next().await.context("no test")?;
    assert!(ended.unwrap_err().is_panic());
    until("gone", async || Ok(!is_alive(id))).await
}

/// Stands in for Postgres: it answers every packet, and counts the `COMMIT`s that reach it. It ends with
/// what is returned.
async fn answering() -> Result<(SocketAddr, Arc<AtomicUsize>, JoinSet<()>)> {
    let address = free_address()?;
    let listener = TcpListener::bind(address).await?;
    let commits = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&commits);
    let mut listening = JoinSet::new();
    listening.spawn(async move {
        let mut open = JoinSet::new();
        while let Ok((mut client, _)) = listener.accept().await {
            let counted = Arc::clone(&counted);
            open.spawn(async move {
                let mut packet = vec![0; 1024];
                while let Ok(count @ 1..) = client.read(&mut packet).await {
                    if packet[..count].windows(6).any(|word| word == b"COMMIT") {
                        counted.fetch_add(1, Ordering::SeqCst);
                    }
                    if client.write_all(b"ok").await.is_err() {
                        break;
                    }
                }
            });
        }
    });
    Ok((address, commits, listening))
}

/// Says each of these in a packet of its own. Returns whether all of them were answered: if not, the
/// connection has ended.
async fn says(connection: &mut TcpStream, packets: &[&str]) -> Result<bool> {
    for packet in packets {
        connection.write_all(packet.as_bytes()).await?;
        let mut answer = [0; 2];
        if connection.read(&mut answer).await.unwrap_or(0) == 0 {
            return Ok(false);
        }
    }
    Ok(true)
}

/// A server has workers, which store things whenever they like. The `COMMIT` that a test loses is that of
/// the change which it makes: the wire knows it by what its transaction says.
#[tokio::test]
async fn the_wire_loses_the_commit_of_the_transaction_that_a_test_names() -> Result<()> {
    let (postgres, commits, _answering) = answering().await?;
    let wire = Wire::to((postgres.ip(), postgres.port())).await?;
    for (commit, arrived) in [(Commit::Lost, 1), (Commit::Unanswered, 4)] {
        let mut worker = TcpStream::connect(wire.address()).await?;
        let mut change = TcpStream::connect(wire.address()).await?;
        wire.set(commit.of("a new title"));
        // What it says can come in two packets.
        let begun = ["BEGIN", "UPDATE pages SET title = 'a new ti", "tle'"];
        ensure!(says(&mut change, &begun).await?, "{commit:?}");
        // A worker is done first.
        let other = ["BEGIN", "UPDATE searches SET words = 'other'", "COMMIT"];
        ensure!(says(&mut worker, &other).await?, "{commit:?}: the worker");
        ensure!(!says(&mut change, &["COMMIT"]).await?, "{commit:?}");
        wire.has_failed().await?;
        assert_eq!(commits.load(Ordering::SeqCst), arrived, "{commit:?}");
        // Then all is well again, also for a change that says the same.
        let mut again = TcpStream::connect(wire.address()).await?;
        let whole = ["BEGIN", "UPDATE pages SET title = 'a new title'", "COMMIT"];
        ensure!(says(&mut again, &whole).await?, "{commit:?}: again");
    }
    Ok(())
}

/// A connection is used again and again. What it said in a transaction that is over is not said in the
/// next one, and neither is what it said in none.
#[tokio::test]
async fn the_wire_forgets_what_a_transaction_said_when_it_is_over() -> Result<()> {
    let (postgres, commits, _answering) = answering().await?;
    let wire = Wire::to((postgres.ip(), postgres.port())).await?;
    let mut pooled = TcpStream::connect(wire.address()).await?;
    wire.set(Commit::Lost.of("a new title"));
    let named = "UPDATE pages SET title = 'a new title'";
    let other = ["BEGIN", "UPDATE searches SET words = 'other'", "COMMIT"];
    ensure!(says(&mut pooled, &["BEGIN", named, "ROLLBACK"]).await?);
    ensure!(
        says(&mut pooled, &other).await?,
        "after one that was undone"
    );
    ensure!(says(&mut pooled, &[named]).await?);
    ensure!(
        says(&mut pooled, &other).await?,
        "after what was said in none"
    );
    assert_eq!(commits.load(Ordering::SeqCst), 2);
    // Whoever is next, if a test says so.
    wire.set(Commit::Lost.of_anybody());
    ensure!(!says(&mut pooled, &other).await?, "anybody");
    wire.has_failed().await
}
