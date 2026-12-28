//! Links that do not work, and secrets in places where they are of no use.

use anyhow::{Context as _, Result};
use axum::http::{Method, header};
use serde_json::{Value, json};
use zettel_api::{ApiErrorCode, FileId, PageId, TokenScope};
use zettel_server::{Config, PublicLinks as Switch};

use super::{Stage, page, visit};
use crate::support::{Answer, App};
use crate::tenancy::{send, uri};

const NEVER: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// What a visitor can see of an answer. A request has a name of its own each time.
fn seen(answer: &Answer) -> Result<String> {
    let mut headers = answer.headers.clone();
    headers.remove("x-request-id").context("no name")?;
    let body = String::from_utf8(answer.body.to_vec())?;
    Ok(format!("{} {headers:?} {body}", answer.status))
}

/// Whatever is wrong with it, and whatever stands behind it: the same answer, to the last header.
#[tokio::test]
async fn every_link_that_does_not_work_gives_the_same_answer() -> Result<()> {
    let stage = Stage::new().await?;
    let never = visit(&stage.app, NEVER, "").await?;
    assert_eq!(never.refused_as()?, (410, ApiErrorCode::LinkInvalid));
    let never = seen(&never)?;
    let secret = stage.public.secret.clone();
    let (open, picture) = (stage.public.open, stage.public.picture);
    let rests = [
        String::new(),
        page(open),
        page(PageId::generate()),
        "/pages/none".to_owned(),
        format!("{}/below", page(open)),
        format!("{}/below?after=none", page(open)),
        format!("{}/files/{}", page(open), picture.0),
        format!("{}/files/{}", page(open), FileId::generate().0),
        format!("{}/files/none?disposition=none", page(open)),
    ];
    let check = async |app: &App, secret: &str, why: &str| -> Result<()> {
        for rest in &rests {
            let answer = seen(&visit(app, secret, rest).await?)?;
            assert_eq!(answer, never, "{why}: {rest}");
        }
        anyhow::Ok(())
    };
    check(&stage.app, NEVER, "never was one").await?;
    for junk in [
        "x",
        &secret.to_uppercase(),
        &secret[1..],
        &format!("{secret}0"),
        "%00",
        "%C3%A9",
    ] {
        check(&stage.app, junk, "is none").await?;
    }
    // An invite, the session of the owner and an API token are no links to a page.
    let a = &stage.world.a;
    let token = a.api_token(&stage.db, &a.owner, TokenScope::Admin).await?;
    for other in [
        &stage.world.a.invite_token,
        &stage.pages.page_invite_token,
        &stage.world.a.owner.session_token,
        &token,
    ] {
        check(&stage.app, other, "is for something else").await?;
    }
    let off = Config {
        public_links: Switch::Off,
        ..Config::for_tests()
    };
    let off = App::with_config(&stage.db, off);
    check(&off, &secret, "turned off on the server").await?;
    assert!(visit(&stage.app, &secret, "").await?.status.is_success());

    let owner = &stage.world.a.owner;
    let link = uri(&stage.world.a, &format!("{}/public-link", page(open)));
    let ended = send(&stage.app, owner, Method::DELETE, &link, Value::Null).await?;
    assert!(ended.status.is_success());
    check(&stage.app, &secret, "ended").await?;
    stage.db.close().await
}

/// The routes that take the secret of another link in their body. Those that ask who is calling are all in the
/// sweep.
#[tokio::test]
async fn the_secret_of_a_link_is_no_other_secret() -> Result<()> {
    let stage = Stage::new().await?;
    let secret = &stage.public.secret;
    let account = json!({ "kind": "new", "with": {
        "email": "vic@example.org", "display_name": "Vic", "password": "correct horse battery",
    } });
    for (uri, body) in [
        ("/api/auth/invites/preview", json!({ "token": secret })),
        (
            "/api/auth/invites/accept",
            json!({ "token": secret, "account": account }),
        ),
        (
            "/api/auth/password-reset",
            json!({ "token": secret, "password": "correct horse battery" }),
        ),
    ] {
        let call = stage.app.call(Method::POST, uri).json(body.to_string());
        let answer = call.send().await?;
        assert_eq!(
            answer.refused_as()?,
            (410, ApiErrorCode::LinkInvalid),
            "{uri}"
        );
    }
    stage.db.close().await
}

/// Whoever is signed in reads the same as everybody else, also the page that says more to them elsewhere.
#[tokio::test]
async fn it_makes_no_difference_who_opens_a_link() -> Result<()> {
    let stage = Stage::new().await?;
    let (public, a) = (&stage.public, &stage.world.a);
    let restricted = page(stage.pages.restricted);
    let token = a.api_token(&stage.db, &a.owner, TokenScope::Admin).await?;
    let rests = [String::new(), page(public.open), restricted];
    for rest in &rests {
        let expected = stage.visit(rest).await?;
        let uri = format!("/api/shared/{}{rest}", public.secret);
        let bearer = format!("Bearer {token}");
        for (name, value) in [
            (header::COOKIE, a.owner.cookie()),
            (header::COOKIE, a.member.cookie()),
            (header::COOKIE, format!("zettel_session={NEVER}")),
            (header::AUTHORIZATION, bearer),
            (header::AUTHORIZATION, "Bearer x".to_owned()),
        ] {
            let call = stage.app.call(Method::GET, &uri).header(name, value);
            let answer = call.send().await?;
            assert_eq!(
                (answer.status, &answer.body),
                (expected.status, &expected.body)
            );
        }
    }
    stage.db.close().await
}

/// Nothing can be changed by a link, whatever somebody sends.
#[tokio::test]
async fn a_link_takes_only_questions() -> Result<()> {
    let stage = Stage::new().await?;
    let base = format!("/api/shared/{}", stage.public.secret);
    let open = page(stage.public.open);
    for rest in [String::new(), open.clone(), format!("{open}/below")] {
        for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
            let call = stage.app.call(method, &format!("{base}{rest}"));
            let answer = call.json("{}").send().await?;
            assert_eq!(answer.refused_as()?, (405, ApiErrorCode::MethodNotAllowed));
        }
    }
    for rest in [
        "/body",
        "/access",
        "/backlinks",
        "/tags",
        "/markdown",
        "/collab",
        "/files",
    ] {
        let answer = visit(&stage.app, &stage.public.secret, &format!("{open}{rest}")).await?;
        assert_eq!(
            answer.refused_as()?,
            (404, ApiErrorCode::UnknownRoute),
            "{rest}"
        );
    }
    stage.db.close().await
}
