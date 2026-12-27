//! A pooler that gives each transaction to another session, as small as one can be.

use std::sync::Arc;

use anyhow::{Context as _, Result};
use sqlx::postgres::PgConnectOptions;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Mutex, OwnedMutexGuard};
use tokio::task::JoinSet;
use zettel_test_support::TestDb;

use super::*;
use crate::body::start;

type Session = Arc<Mutex<TcpStream>>;

/// One message of a side that says how long it is. The first one of a client has no letter before that.
async fn message(from: &mut TcpStream, has_letter: bool) -> Result<Vec<u8>> {
    let mut message = vec![0; if has_letter { 5 } else { 4 }];
    from.read_exact(&mut message).await?;
    let start = message.len();
    let length = u32::from_be_bytes(message[start - 4..].try_into()?);
    message.resize(start - 4 + usize::try_from(length)?, 0);
    from.read_exact(&mut message[start..]).await?;
    Ok(message)
}

/// Passes on what Postgres says until it is ready for more, and tells whether a transaction is open then.
async fn answer(session: &mut TcpStream, client: &mut TcpStream) -> Result<bool> {
    loop {
        let said = message(session, true).await?;
        client.write_all(&said).await?;
        if said[0] == b'Z' {
            return Ok(said.last() != Some(&b'I'));
        }
    }
}

/// The first session that nobody uses.
fn free(sessions: &[Session]) -> Result<OwnedMutexGuard<TcpStream>> {
    let mut sessions = sessions.iter();
    let free = sessions.find_map(|session| Arc::clone(session).try_lock_owned().ok());
    free.context("all are in use")
}

/// `ignores_options` leaves out the settings that a client asks for.
async fn serve(
    mut client: TcpStream,
    server: String,
    sessions: Arc<Mutex<Vec<Session>>>,
) -> Result<()> {
    let hello = message(&mut client, false).await?;
    let mut session = TcpStream::connect(server).await?;
    session.write_all(&hello).await?;
    // The password: what Postgres asks, and what the client answers, until it is let in.
    loop {
        let said = message(&mut session, true).await?;
        client.write_all(&said).await?;
        match said[0] {
            b'R' if !matches!(said[5..9], [0, 0, 0, 0 | 12]) => {
                let answered = message(&mut client, true).await?;
                session.write_all(&answered).await?;
            }
            b'Z' => break,
            _ => {}
        }
    }
    sessions.lock().await.push(Arc::new(Mutex::new(session)));
    let mut held: Option<OwnedMutexGuard<TcpStream>> = None;
    loop {
        let asked = message(&mut client, true).await?;
        let mut session = match held.take() {
            Some(session) => session,
            None => free(&sessions.lock().await)?,
        };
        session.write_all(&asked).await?;
        // A simple query, or the end of several messages.
        let is_whole = matches!(asked[0], b'Q' | b'S');
        if !is_whole || answer(&mut session, &mut client).await? {
            held = Some(session);
        }
    }
}

/// Where to connect to it.
async fn pooler(db: &TestDb, tasks: &mut JoinSet<()>) -> Result<PgConnectOptions> {
    let options = PgConnectOptions::clone(&db.pool().connect_options());
    let server = format!("{}:{}", options.get_host(), options.get_port());
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    tasks.spawn(async move {
        let sessions = Arc::<Mutex<Vec<Session>>>::default();
        let mut clients = JoinSet::new();
        while let Ok((client, _)) = listener.accept().await {
            clients.spawn(serve(client, server.clone(), Arc::clone(&sessions)));
        }
    });
    let options = options.host(&address.ip().to_string()).port(address.port());
    Ok(options.ssl_mode(sqlx::postgres::PgSslMode::Disable))
}

#[tokio::test]
async fn behind_a_pooler_of_transactions_no_server_starts() -> Result<()> {
    use sqlx::ConnectOptions as _;

    let db = TestDb::new().await?;
    let mut tasks = JoinSet::new();
    let options = pooler(&db, &mut tasks).await?;
    let refused = start(options.to_url_lossy().as_str()).await.err();
    let refused = format!("{:#}", refused.context("it has started")?);
    assert!(refused.contains("pool_mode = transaction"), "{refused}");
    let reference = include_str!("../../../../docs/configuration.md");
    assert!(reference.contains(&refused), "{refused}");
    db.close().await
}

#[tokio::test]
async fn without_its_settings_no_server_starts() -> Result<()> {
    let db = TestDb::new().await?;
    let mut one = db.pool().acquire().await?;
    let mut other = db.pool().acquire().await?;
    // Another one than that of the tests may have it on.
    sqlx::raw_sql("SET synchronous_commit = off")
        .execute(&mut *other)
        .await?;
    let refused = require_sessions(&mut one, &mut other).await.err();
    let refused = format!("{:#}", refused.context("it was let in")?);
    assert!(refused.contains("synchronous_commit"), "{refused}");
    sqlx::raw_sql("SET synchronous_commit = on")
        .execute(&mut *other)
        .await?;
    require_sessions(&mut one, &mut other).await?;
    drop((one, other));
    db.close().await
}
