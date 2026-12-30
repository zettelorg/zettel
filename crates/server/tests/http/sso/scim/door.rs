//! Who may write the list, and what the secret for that opens: the list, and nothing else.

use anyhow::Result;
use axum::http::{Method, header};
use serde_json::{Value, json};
use zettel_api::ApiTokenSecret;

use super::super::rig::{Browser, Rig};
use super::{BASE, Listed, SCIM, SECRET, call, make_secret, setup};

const PATHS: [(Method, &str); 12] = [
    (Method::GET, "/ServiceProviderConfig"),
    (Method::GET, "/ResourceTypes"),
    (Method::GET, "/Schemas"),
    (Method::GET, "/Users"),
    (Method::POST, "/Users"),
    (Method::GET, "/Users/0190b2f0-7c3a-7e4b-9a51-0242ac120002"),
    (Method::PUT, "/Users/0190b2f0-7c3a-7e4b-9a51-0242ac120002"),
    (Method::PATCH, "/Users/0190b2f0-7c3a-7e4b-9a51-0242ac120002"),
    (
        Method::DELETE,
        "/Users/0190b2f0-7c3a-7e4b-9a51-0242ac120002",
    ),
    (Method::GET, "/Groups"),
    (Method::POST, "/Groups"),
    (
        Method::DELETE,
        "/Groups/0190b2f0-7c3a-7e4b-9a51-0242ac120002",
    ),
];

/// A cookie of an admin, an API token, another secret, two of them, a page of another site: none of them is the provider.
#[tokio::test]
async fn nothing_but_the_secret_opens_the_list() -> Result<()> {
    let it = Listed::new().await?;
    let token = ApiTokenSecret::from_bytes(&[7; 32]);
    let bearer = |secret: &str| vec![(header::AUTHORIZATION, format!("Bearer {secret}"))];
    let shown = [
        vec![],
        vec![(header::COOKIE, it.rig.root.cookie())],
        bearer(token.expose()),
        bearer(&"ab".repeat(32)),
        bearer(&it.secret[..63]),
        vec![(header::AUTHORIZATION, format!("Basic {}", it.secret))],
        [bearer(&it.secret), bearer(&it.secret)].concat(),
    ];
    for (method, path) in PATHS {
        // Few enough that no limit says something else.
        let some = if path == "/Users" {
            &shown[..]
        } else {
            &shown[3..4]
        };
        for headers in some {
            let mut call = it
                .rig
                .app
                .call_from_anywhere(method.clone(), &format!("{BASE}{path}"));
            for (name, value) in headers {
                call = call.header(name.clone(), value.clone());
            }
            let answer = call.json("{}").send().await?;
            assert!(
                [401, 403].contains(&answer.status.as_u16()),
                "{method} {path}: {answer:?}"
            );
            if answer.status == 401 {
                assert!(answer.headers.contains_key(header::WWW_AUTHENTICATE));
                let body: Value = serde_json::from_slice(&answer.body)?;
                assert_eq!(body["status"], "401", "in the form of the standard");
            }
        }
    }
    it.close().await
}

/// As for an API token, but it is for nothing else at all.
#[tokio::test]
async fn the_secret_opens_nothing_but_the_list() -> Result<()> {
    let it = Listed::new().await?;
    for path in ["/api/me/tokens", SCIM, "/api/admin/users", "/api/mcp"] {
        let call = it.rig.app.call_from_anywhere(Method::GET, path);
        let bearer = format!("Bearer {}", it.secret);
        let answer = call
            .header(header::AUTHORIZATION, bearer)
            .undescribed()
            .await?;
        assert!(answer.status.is_client_error(), "{path}: {answer:?}");
    }
    let call = it.rig.app.call_from_anywhere(Method::GET, "/api/session");
    let bearer = format!("Bearer {}", it.secret);
    let session: Value = call
        .header(header::AUTHORIZATION, bearer)
        .send()
        .await?
        .json()?;
    assert_eq!(session, json!({ "state": "anonymous" }));
    it.close().await
}

/// The old one is good until the new one was used, or ends at once, as the admin says. It ends when SCIM is turned off.
#[tokio::test]
async fn a_secret_is_replaced_without_a_gap_and_ends() -> Result<()> {
    let mut it = Listed::new().await?;
    let config = async |secret: &str| {
        let asked = (Method::GET, "/ServiceProviderConfig", None);
        anyhow::Ok(call(&it.rig, secret, asked).await?.status.as_u16())
    };
    let first = it.secret.clone();
    let second = make_secret(&it.rig, &mut it.root, "until_the_new_one_is_used").await?;
    assert_eq!((config(&first).await?, config(&first).await?), (200, 200));
    assert_eq!(config(&second).await?, 200);
    assert_eq!(config(&first).await?, 401);
    let third = make_secret(&it.rig, &mut it.root, "ends_now").await?;
    assert_eq!((config(&second).await?, config(&third).await?), (401, 200));
    let answer = it.root.delete(&it.rig.app, SCIM).await?;
    assert_eq!(answer.status.as_u16(), 204);
    assert_eq!(config(&third).await?, 401);
    it.close().await
}

/// Without a provider there is nobody who could have a list here, whatever is stored. A secret for nobody would take the place
/// of the one that the provider has, and is refused.
#[tokio::test]
async fn a_server_without_a_provider_has_no_list() -> Result<()> {
    let rig = Rig::with(|config| {
        setup(config);
        config.sso = None;
    })
    .await?;
    let stored = "INSERT INTO scim_access (issuer, token_sha256) VALUES ('https://auth.example.org/', sha256(convert_to($1, 'UTF8')))";
    let secret = "ab".repeat(32);
    rig.db.run(stored, &[&secret]).await?;
    let made = json!({ "before": "ends_now" });
    let made = Browser::of(&rig.root).post(&rig.app, SECRET, made).await?;
    assert_eq!(made.status.as_u16(), 404);
    let kept = "SELECT issuer FROM scim_access WHERE token_sha256 = sha256(convert_to($1, 'UTF8'))";
    assert_eq!(rig.db.texts(kept, &[&secret]).await?.len(), 1);
    let answer = call(&rig, &secret, (Method::GET, "/Users", None)).await?;
    assert_eq!(answer.status.as_u16(), 401);
    rig.db.close().await
}

/// Thousands of people are sent in one go, over many connections. Whoever were refused would be skipped, and somebody who is
/// deleted there is never mentioned again.
#[tokio::test]
async fn nothing_that_the_provider_says_is_refused_for_being_much() -> Result<()> {
    let it = Listed::new().await?;
    for _ in 0..6 {
        let all = (0..400).map(|_| {
            let gone = "/Users/0190b2f0-7c3a-7e4b-9a51-0242ac120002";
            call(&it.rig, &it.secret, (Method::DELETE, gone, None))
        });
        for answer in futures_util::future::try_join_all(all).await? {
            assert_eq!(answer.status.as_u16(), 404);
        }
    }
    it.close().await
}

/// Whoever tries secrets out is told to wait, and the provider goes on meanwhile.
#[tokio::test]
async fn wrong_secrets_are_counted_and_do_not_stop_the_provider() -> Result<()> {
    let it = Listed::new().await?;
    let wrong = "cd".repeat(32);
    let asked = || (Method::GET, "/Users", None);
    let mut last = 0;
    for _ in 0..40 {
        last = call(&it.rig, &wrong, asked()).await?.status.as_u16();
    }
    assert_eq!(last, 429);
    assert_eq!(call(&it.rig, &it.secret, asked()).await?.status, 200);
    it.close().await
}
