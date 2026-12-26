//! A request that is sent again, as Chrome does by itself when a connection that it had kept ends before the
//! answer. The change is there once, wherever the first one broke, and whatever became of the server.

use std::time::Instant;

use anyhow::{Context as _, Result, bail};
use serde_json::{Value, json};
use zettel_api::{ApiErrorCode, ChangeKey, CreatedApiToken, Made, Page, PageId, TokenScope};
use zettel_e2e::{Asked, CallError, Came, Member, Moment, Settings, Stage, Tap, refused, rounds};
use zettel_test_support::TestDb;

fn is_change(asked: &Asked) -> bool {
    asked.line.starts_with("POST ")
}

/// Asks for a page with this title.
async fn write(
    member: &Member,
    stage: &Stage,
    title: &str,
    key: ChangeKey,
) -> Result<Page, CallError> {
    let page = json!({ "parent": stage.pages.team.top(), "order": { "to": "last" }, "title": title,
                       "icon": null });
    member
        .call("create_page", &[])
        .body(&page)
        .key(key)
        .get()
        .await
}

/// The one page with this title. Fails if there is none, or more than one.
async fn only(stage: &Stage, title: &str) -> Result<String> {
    let sql = "SELECT id::text FROM pages WHERE title = $1";
    let found: Vec<_> = stage.db.texts(sql, &[title]).await?;
    match found.as_slice() {
        [Some(id)] => Ok(id.clone()),
        other => bail!("{title}: {other:?}"),
    }
}

/// What the second request says about the page that is there: that it has just made it, or that it was made.
async fn is_told_of_it(
    stage: &Stage,
    title: &str,
    answer: Result<Page, CallError>,
) -> Result<Told> {
    let there = only(stage, title).await?;
    let (told, page): (_, Option<PageId>) = match answer {
        Ok(page) => (Told::Made, Some(page.node.id)),
        Err(CallError::Refused(body)) if body.code == ApiErrorCode::AlreadyDone => {
            let page = match body.made {
                Some(Made::Page { page_id }) => Some(page_id),
                Some(_) | None => None,
            };
            (Told::MadeBefore, page)
        }
        Err(other) => return Err(other.into()),
    };
    assert_eq!(page.map(|page| page.0.to_string()), Some(there), "{title}");
    Ok(told)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Told {
    Made,
    MadeBefore,
}

#[tokio::test]
async fn it_changes_a_thing_once_wherever_the_connection_breaks() -> Result<()> {
    let db = TestDb::new().await?;
    let (tap, settings) = Tap::before(Settings::new(&db.url())?).await?;
    let stage = Stage::with(db, &settings).await?;
    let member = stage.member_at(tap.url(), &stage.world.a.member)?;
    for moment in Moment::ALL {
        let title = format!("Sent {moment:?}");
        let key = ChangeKey::generate();
        // So that the connection is one that was kept.
        member.titles().await?;
        tap.cut(moment, is_change);
        let lost = write(&member, &stage, &title, key).await;
        assert!(
            matches!(lost, Err(CallError::Lost(_))),
            "{moment:?}: {lost:?}"
        );
        let again = write(&member, &stage, &title, key).await;
        let told = is_told_of_it(&stage, &title, again).await?;
        match moment.came() {
            Came::NotAtAll | Came::InPart => assert_eq!(told, Told::Made, "{moment:?}"),
            // The first one goes on although nobody listens, or is given up.
            Came::Whole if moment == Moment::WhileItIsDone => {}
            Came::Whole => assert_eq!(told, Told::MadeBefore, "{moment:?}"),
        }
        // A second click is another change.
        write(&member, &stage, &title, ChangeKey::generate()).await?;
        assert!(only(&stage, &title).await.is_err(), "{moment:?}");
    }
    stage.end().await
}

/// Nobody has seen the secret, so whoever asks again is told which token to take back.
#[tokio::test]
async fn a_token_that_nobody_has_seen_can_be_taken_back() -> Result<()> {
    let db = TestDb::new().await?;
    let (tap, settings) = Tap::before(Settings::new(&db.url())?).await?;
    let stage = Stage::with(db, &settings).await?;
    let member = stage.member_at(tap.url(), &stage.world.a.member)?;
    let token = json!({ "name": "Backup", "scope": TokenScope::Read, "lifetime": "week",
                        "reach": { "kind": "workspace", "mcp": "refused" } });
    let key = ChangeKey::generate();
    let make = async || {
        let call = member.call("create_token", &[]).body(&token).key(key);
        call.get::<CreatedApiToken>().await
    };
    tap.cut(Moment::BeforeTheAnswer, is_change);
    assert!(matches!(make().await, Err(CallError::Lost(_))));
    let Err(CallError::Refused(body)) = make().await else {
        bail!("there are two of them");
    };
    let Some(Made::Token { token_id }) = body.made else {
        bail!("it does not say which: {body:?}");
    };
    member.call("revoke_token", &[&token_id]).done().await?;
    let left: Vec<Value> = member.call("list_tokens", &[]).get().await?;
    assert!(
        !left.iter().any(|token| token["name"] == "Backup"),
        "{left:?}"
    );
    stage.end().await
}

#[tokio::test]
async fn a_server_that_starts_again_knows_what_it_has_done() -> Result<()> {
    let db = TestDb::new().await?;
    let (tap, settings) = Tap::before(Settings::new(&db.url())?).await?;
    let mut stage = Stage::with(db, &settings).await?;
    let member = stage.member_at(tap.url(), &stage.world.a.member)?;
    let key = ChangeKey::generate();
    tap.cut(Moment::BeforeTheAnswer, is_change);
    let lost = write(&member, &stage, "Kept", key).await;
    assert!(matches!(lost, Err(CallError::Lost(_))), "{lost:?}");
    stage.server.kill().await?;
    stage.server = stage.server.settings().clone().start().await?;
    let again = write(&member, &stage, "Kept", key).await;
    let told = is_told_of_it(&stage, "Kept", again).await?;
    assert_eq!(told, Told::MadeBefore);
    // And whoever has used it for that cannot use it for something else.
    let other = write(&member, &stage, "Other", key).await;
    assert_eq!(refused(other)?, ApiErrorCode::BadRequest);
    stage.end().await
}

/// `ZETTEL_E2E_ROUNDS` says how many times.
#[tokio::test]
async fn a_server_that_is_killed_at_any_moment_has_done_it_once_in_the_end() -> Result<()> {
    let mut told = Vec::new();
    for rounds in rounds(12)? {
        let mut stage = Stage::new().await?;
        let member = stage.member(&stage.world.a.member)?;
        // The moments go from the start of a change to a little after its end, however fast this machine is.
        let before = Instant::now();
        write(&member, &stage, "To measure", ChangeKey::generate()).await?;
        let took = before.elapsed();
        for round in rounds {
            let (title, key) = (format!("Round {round}"), ChangeKey::generate());
            let moment = took * (round % 12) / 8;
            let sent = write(&member, &stage, &title, key);
            let first = tokio::time::timeout(moment, sent).await;
            stage.server.kill().await?;
            stage.server = stage.server.settings().clone().start().await?;
            let again = write(&member, &stage, &title, key).await;
            let second = is_told_of_it(&stage, &title, again)
                .await
                .with_context(|| format!("{title}, first {first:?}"))?;
            told.push(second);
        }
        stage.end().await?;
    }
    // Otherwise it was never killed at a moment that matters.
    for one in [Told::Made, Told::MadeBefore] {
        assert!(told.contains(&one), "{told:?}");
    }
    Ok(())
}
