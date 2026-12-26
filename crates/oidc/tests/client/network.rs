//! Answers that are late, large, elsewhere or missing. The clock runs by itself when everybody
//! waits, so nothing here takes as long as it says.

use std::time::Duration;

use anyhow::Result;
use tokio::io::AsyncWriteExt as _;
use tokio::net::TcpListener;
use tokio::task::JoinSet;
use tokio::time::{Instant, advance};
use zettel_oidc::{Client, Error, Registration, Settings};
use zettel_oidc_mock::{Endpoint, Misbehaviour, Trouble};

use crate::rig::{REDIRECT, Rig};

const EVERY: [Endpoint; 4] = [
    Endpoint::Discovery,
    Endpoint::Keys,
    Endpoint::Token,
    Endpoint::Userinfo,
];

/// Userinfo is only asked if something is missing.
fn at(endpoint: Endpoint, trouble: Trouble) -> [Misbehaviour; 2] {
    [
        Misbehaviour::At(endpoint, trouble),
        Misbehaviour::NoClaim("email"),
    ]
}

#[tokio::test(start_paused = true)]
async fn no_endpoint_can_redirect_or_flood_this_server() -> Result<()> {
    let mut rig = Rig::new().await?;
    for endpoint in EVERY {
        rig.forget()?;
        let before = rig.provider.requests().discovery;
        let error = rig.refusal(&at(endpoint, Trouble::Redirect)).await?;
        assert!(matches!(error, Error::Invalid(_)), "{endpoint:?}: {error}");
        assert!(error.to_string().contains("redirect"), "{error}");
        assert_eq!(rig.provider.requests().discovery, before + 1, "followed");

        rig.forget()?;
        let error = rig.refusal(&at(endpoint, Trouble::TooLarge)).await?;
        assert!(matches!(error, Error::Invalid(_)), "{endpoint:?}: {error}");
        assert!(error.to_string().contains("too large"), "{error}");
    }
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn no_endpoint_can_keep_this_server_waiting() -> Result<()> {
    let mut rig = Rig::new().await?;
    for endpoint in EVERY {
        rig.forget()?;
        let before = Instant::now();
        let error = rig.refusal(&at(endpoint, Trouble::Hangs)).await?;
        assert!(
            matches!(error, Error::Unavailable(_)),
            "{endpoint:?}: {error}"
        );
        let took = before.elapsed();
        assert!(took <= Duration::from_secs(11), "{endpoint:?}: {took:?}");
    }
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn all_requests_of_a_sign_in_share_one_deadline() -> Result<()> {
    let rig = Rig::new().await?;
    rig.client.check().await?;
    // Each of these is in time by itself. Together they are not.
    rig.provider.replace_keys(zettel_oidc_mock::KeyName::New)?;
    advance(Duration::from_secs(10)).await;
    let late = |endpoint| Misbehaviour::At(endpoint, Trouble::Late(8));
    let before = Instant::now();
    let error = rig
        .refusal(&[
            late(Endpoint::Token),
            late(Endpoint::Keys),
            late(Endpoint::Userinfo),
            Misbehaviour::NoClaim("email"),
        ])
        .await?;
    assert!(matches!(error, Error::Unavailable(_)), "{error}");
    assert!(error.to_string().contains("20 seconds"), "{error}");
    let took = before.elapsed();
    assert!(took >= Duration::from_secs(20) && took < Duration::from_secs(21));
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn an_answer_that_stops_halfway_is_given_up() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let issuer = format!("http://{}/", listener.local_addr()?);
    let mut server = JoinSet::new();
    server.spawn(async move {
        let (mut stream, _) = listener.accept().await?;
        let head = "HTTP/1.1 200 OK\r\ncontent-length: 100\r\n\r\n{\"issuer\":";
        stream.write_all(head.as_bytes()).await?;
        std::future::pending::<std::io::Result<()>>().await
    });
    let client = Client::new(Settings::new(Registration {
        issuer: &issuer,
        client_id: "zettel",
        client_secret: "secret",
        scopes: "openid",
        redirect_uri: REDIRECT,
        other_audiences: &[],
    })?);
    let before = Instant::now();
    assert!(matches!(client.check().await, Err(Error::Unavailable(_))));
    assert!(before.elapsed() <= Duration::from_secs(11));
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn a_provider_that_comes_back_is_noticed_within_ten_seconds() -> Result<()> {
    let rig = Rig::new().await?;
    for _ in 0..5 {
        let error = rig.refusal(&[Misbehaviour::Down]).await?;
        assert!(matches!(error, Error::Unavailable(_)), "{error}");
    }
    assert_eq!(rig.provider.requests().discovery, 1, "it is left in peace");
    advance(Duration::from_secs(10)).await;
    rig.sign_in().await??;
    Ok(())
}

#[tokio::test]
async fn a_port_where_nobody_listens_is_unavailable() -> Result<()> {
    let rig = Rig::new().await?;
    let Rig {
        provider, client, ..
    } = rig;
    drop(provider);
    tokio::task::yield_now().await;
    let error = client.check().await.err();
    assert!(matches!(error, Some(Error::Unavailable(_))), "{error:?}");
    Ok(())
}

#[tokio::test]
async fn refusals_and_passing_troubles_are_told_apart() -> Result<()> {
    let rig = Rig::new().await?;
    let status = |status, body: &str| {
        let trouble = Trouble::Status(status, body.to_owned());
        [Misbehaviour::At(Endpoint::Token, trouble)]
    };
    let error = rig
        .refusal(&status(400, r#"{"error":"invalid_grant"}"#))
        .await?;
    let expected = "invalid_grant (400 Bad Request)".to_owned();
    assert_eq!(error, Error::Refused(expected));
    let error = rig
        .refusal(&status(401, r#"{"error":"invalid_client"}"#))
        .await?;
    assert!(matches!(error, Error::Refused(_)), "{error}");
    for passing in [429, 500, 502, 503] {
        let error = rig.refusal(&status(passing, "")).await?;
        assert!(matches!(error, Error::Unavailable(_)), "{error}");
    }
    Ok(())
}
