//! The address of a link, shown again: to whom, and by which server.

use anyhow::{Context as _, Result};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use zettel_api::{
    ApiErrorCode, AuditAction, AuditPage, CreatedPublicLink, PagePublicLinks, PublicLinkAddress,
    TokenScope,
};
use zettel_server::{Config, SecretKey};
use zettel_test_support::fixtures::Actor;

use super::dialog::shown_again;
use super::{Stage, keep_address, links, secret_in, visit};
use crate::support::{Answer, App, SEC_FETCH_SITE};
use crate::tenancy::{send, send_with_token, uri};

/// What is asked of a link to read its address again, by POST.
const READ: &str = "/address/read";

/// How often the log of the first workspace says that an address was shown again.
async fn shown_times(stage: &Stage) -> Result<usize> {
    let lines = "SELECT id::text FROM audit_log WHERE action = 'public_link_address_shown'";
    Ok(stage.db.texts(lines, &[]).await?.len())
}

/// Fails if an answer is not a refusal, or has something in it that looks like the secret of a link.
fn hands_out_nothing(answer: &Answer, who: &str) -> Result<()> {
    anyhow::ensure!(answer.status.is_client_error(), "{who}: {answer:?}");
    let text = String::from_utf8(answer.body.to_vec())?;
    let is_digit = |byte: &u8| byte.is_ascii_hexdigit();
    let has_secret = text
        .as_bytes()
        .windows(64)
        .any(|it| it.iter().all(is_digit));
    anyhow::ensure!(!has_secret, "{who}: {text}");
    Ok(())
}

#[tokio::test]
async fn an_address_is_shown_again_to_a_person_with_full_access_and_to_nobody_else() -> Result<()> {
    let stage = Stage::new().await?;
    let (app, a, world) = (&stage.app, &stage.world.a, &stage.world);
    // Only the member can open this page. An owner and an admin of the workspace cannot.
    let link = (stage.pages.restricted, stage.public.restricted_link);
    let secret = keep_address(app, a, &a.member, link).await?;
    let at = links(a, link.0, Some((link.1, READ)));
    for (who, actor, status) in [
        ("the owner", &a.owner, StatusCode::NOT_FOUND),
        ("an admin", &a.admin, StatusCode::NOT_FOUND),
        ("a guest", &a.guest, StatusCode::FORBIDDEN),
        (
            "the owner of another workspace",
            &world.b.owner,
            StatusCode::NOT_FOUND,
        ),
        (
            "somebody without a workspace",
            &world.outsider,
            StatusCode::NOT_FOUND,
        ),
    ] {
        let answer = send(app, actor, Method::POST, &at, Value::Null).await?;
        assert_eq!(answer.status, status, "{who}");
        hands_out_nothing(&answer, who)?;
    }
    let nobody = app.call(Method::POST, &at).send().await?;
    assert_eq!(nobody.refused_as()?, (401, ApiErrorCode::Unauthenticated));

    // Programs of the person who keeps the link, with every right that a token can have.
    for scope in [TokenScope::Full, TokenScope::Admin] {
        let token = a.api_token(&stage.db, &a.member, scope).await?;
        let answer = send_with_token(app, &token, Method::POST, &at, Value::Null).await?;
        assert_eq!(answer.status, StatusCode::FORBIDDEN, "{scope:?}");
        hands_out_nothing(&answer, "a program")?;
        // The same as an AI client.
        let client = App::for_ai_clients(&stage.db);
        let answer = send_with_token(&client, &token, Method::POST, &at, Value::Null).await?;
        hands_out_nothing(&answer, "an AI client")?;
    }
    // The assistant of the server, which asks with the session of that person.
    let assistant = app.as_the_assistant();
    let asked = assistant.call(Method::POST, &at).cookie(&a.member);
    hands_out_nothing(&asked.undescribed().await?, "the assistant")?;
    assert_eq!(shown_times(&stage).await?, 0);

    // Whoever may edit a page and not share it: the member on the page of the owner.
    let of_owner = (stage.public.open, stage.public.link);
    keep_address(app, a, &a.owner, of_owner).await?;
    let edited = links(a, of_owner.0, Some((of_owner.1, READ)));
    for (who, actor) in [("an editor", &a.member), ("an admin who edits", &a.admin)] {
        let answer = send(app, actor, Method::POST, &edited, Value::Null).await?;
        assert_eq!(answer.status, StatusCode::FORBIDDEN, "{who}");
        hands_out_nothing(&answer, who)?;
    }
    assert_eq!(shown_times(&stage).await?, 0);

    // Another site cannot make the browser of the person who may ask do so: the answer has a secret in it,
    // and the log would say that they asked. A link that somebody follows is a GET, which leads nowhere.
    let asked = app.call(Method::POST, &at).cookie(&a.member);
    let elsewhere = asked.header(SEC_FETCH_SITE, "cross-site").send().await?;
    assert_eq!(elsewhere.refused_as()?, (403, ApiErrorCode::CrossOrigin));
    let followed = app.call_from_anywhere(Method::GET, &at).cookie(&a.member);
    let followed = followed.undescribed().await?;
    assert_eq!(
        followed.refused_as()?,
        (405, ApiErrorCode::MethodNotAllowed)
    );
    hands_out_nothing(&followed, "a link")?;
    assert_eq!(shown_times(&stage).await?, 0);

    // The person who has full access, at a browser. The log says so, and names the page to nobody who cannot
    // open it.
    let shown = send(app, &a.member, Method::POST, &at, Value::Null).await?;
    assert_eq!(shown_again(&shown)?.as_deref(), Some(secret.as_str()));
    // Nothing between the server and the person keeps an answer with an address in it.
    assert_eq!(shown.headers["cache-control"], "no-store");
    assert!(visit(app, &secret, "").await?.status.is_success());
    assert_eq!(shown_times(&stage).await?, 1);
    let log = send(app, &a.admin, Method::GET, &uri(a, "/audit"), Value::Null).await?;
    let log: AuditPage = log.json()?;
    let mut lines = log.items.iter();
    let line = lines.find(|line| line.action == AuditAction::PublicLinkAddressShown);
    let line = line.context("no line")?;
    let actor = line.actor.as_ref().map(|person| person.user_id);
    assert_eq!(actor, Some(a.member.id));
    // The admin cannot open the page, so the line does not name it. It says which link it was, by its id.
    let which = link.1.0.to_string();
    assert_eq!(
        (&line.subject, line.detail.as_deref()),
        (&None, Some(which.as_str()))
    );
    // An address of a link that the page does not have.
    let other = links(a, link.0, Some((of_owner.1, READ)));
    let none = send(app, &a.member, Method::POST, &other, Value::Null).await?;
    assert_eq!(none.refused_as()?, (404, ApiErrorCode::NotFound));
    assert_eq!(shown_times(&stage).await?, 1);
    stage.db.close().await
}

fn with_key(digits: &str) -> Result<Config> {
    Ok(Config {
        secret_key: Some(SecretKey::parse("ZETTEL_SECRET_KEY", &digits.repeat(32))?.into()),
        ..Config::for_tests()
    })
}

/// Reads the address of a link again at `app`, for somebody who may.
async fn read_again(app: &App, actor: &Actor, at: &str) -> Result<Option<String>> {
    let again = send(app, actor, Method::POST, at, Value::Null).await?;
    assert_eq!(again.status, StatusCode::OK);
    shown_again(&again)
}

/// Without `ZETTEL_SECRET_KEY`, which is how a new installation runs, an address is stored as it is and can be
/// copied again, also once the server has got a key.
#[tokio::test]
async fn a_server_without_a_secret_key_shows_an_address_again() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    assert!(Config::for_tests().secret_key.is_none());
    let without = App::with_config(&stage.db, Config::for_tests());
    let all = links(a, stage.pages.root, None);
    let wish = json!({ "name": null, "shows": "page", "ends_at": null });
    let made = send(&without, &a.owner, Method::POST, &all, wish).await?;
    assert_eq!(made.status, StatusCode::CREATED);
    let made: CreatedPublicLink = made.json()?;
    assert_eq!(made.link.address, PublicLinkAddress::Kept);
    let first = secret_in(made.address.expose())?;
    let sealed = "SELECT id::text FROM public_links WHERE address_sealed IS NOT NULL";
    assert_eq!(stage.db.texts(sealed, &[]).await?.len(), 0);

    // Copying changes nothing about the link, and is written down each time.
    let address = links(a, stage.pages.root, Some((made.link.id, READ)));
    for times in 1..=2 {
        let again = read_again(&without, &a.owner, &address).await?;
        assert_eq!(again.as_deref(), Some(first));
        assert!(visit(&without, first, "").await?.status.is_success());
        assert_eq!(shown_times(&stage).await?, times);
    }
    // It is in no list, and nobody else gets it.
    let listed = send(&without, &a.owner, Method::GET, &all, Value::Null).await?;
    assert!(!String::from_utf8(listed.body.to_vec())?.contains(first));
    let refused = send(&without, &a.member, Method::POST, &address, Value::Null).await?;
    hands_out_nothing(&refused, "an editor")?;

    // The server gets a key: what is there still opens, and a new address is sealed in its place.
    let again = read_again(&stage.app, &a.owner, &address).await?;
    assert_eq!(again.as_deref(), Some(first));
    let link = (stage.pages.root, made.link.id);
    let second = keep_address(&stage.app, a, &a.owner, link).await?;
    let old = visit(&without, first, "").await?;
    assert_eq!(old.refused_as()?, (410, ApiErrorCode::LinkInvalid));
    let plain = "SELECT id::text FROM public_links WHERE address_plain IS NOT NULL";
    assert_eq!(stage.db.texts(sealed, &[]).await?.len(), 1);
    assert_eq!(stage.db.texts(plain, &[]).await?.len(), 0);

    // The key is taken away again, or is another one: the link works, and its address is not shown, nor does the
    // log say that it was.
    let before = shown_times(&stage).await?;
    let other = App::with_config(&stage.db, with_key("77")?);
    for server in [&without, &other] {
        assert_eq!(read_again(server, &a.owner, &address).await?, None);
        assert!(visit(server, &second, "").await?.status.is_success());
    }
    assert_eq!(shown_times(&stage).await?, before);
    // The server that sealed it shows it.
    let again = read_again(&stage.app, &a.owner, &address).await?;
    assert_eq!(again.as_deref(), Some(second.as_str()));
    stage.db.close().await
}

/// A link from a version that kept no address has none to show. It works, and a new address is kept.
#[tokio::test]
async fn a_link_from_before_addresses_were_kept_is_shown_once_until_it_has_a_new_one() -> Result<()>
{
    let stage = Stage::new().await?;
    let (app, a) = (&stage.app, &stage.world.a);
    // As the fixture has stored it, with the hash of its secret alone.
    let old = &stage.public.secret;
    assert!(visit(app, old, "").await?.status.is_success());
    let all = links(a, stage.public.open, None);
    let listed = send(app, &a.owner, Method::GET, &all, Value::Null).await?;
    let listed: PagePublicLinks = listed.json()?;
    let link = listed.items.iter().find(|it| it.id == stage.public.link);
    let link = link.context("it is not listed")?;
    assert_eq!(link.address, PublicLinkAddress::ShownOnce);
    let address = links(a, stage.public.open, Some((link.id, READ)));
    let again = send(app, &a.owner, Method::POST, &address, Value::Null).await?;
    assert_eq!((again.status, shown_again(&again)?), (StatusCode::OK, None));
    assert_eq!(shown_times(&stage).await?, 0);

    let new = keep_address(app, a, &a.owner, (stage.public.open, link.id)).await?;
    let gone = visit(app, old, "").await?;
    assert_eq!(gone.refused_as()?, (410, ApiErrorCode::LinkInvalid));
    let again = send(app, &a.owner, Method::POST, &address, Value::Null).await?;
    assert_eq!(shown_again(&again)?.as_deref(), Some(new.as_str()));
    let listed = send(app, &a.owner, Method::GET, &all, Value::Null).await?;
    let listed: PagePublicLinks = listed.json()?;
    let kept = listed
        .items
        .iter()
        .filter(|it| it.address == PublicLinkAddress::Kept);
    assert_eq!(kept.map(|it| it.id).collect::<Vec<_>>(), [link.id]);
    stage.db.close().await
}
