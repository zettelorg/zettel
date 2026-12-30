//! A request that is sent again, as Chrome does by itself when a connection that it had kept ends before the
//! answer, and as `ztl` does. The change is there once, wherever the first one broke, and whatever became of the
//! server or of its database.

use std::time::Instant;

use anyhow::{Context as _, Result, bail};
use serde_json::{Value, json};
use zettel_api::{ApiErrorCode, ChangeKey, CreatedApiToken, Made, Page, PageId, TokenScope};
use zettel_e2e::{
    Asked, CallError, Came, Commit, Member, Moment, Settings, Speaks, Stage, Tap, Told as Heard,
    Wire, refused, rounds, shell, until,
};
use zettel_test_support::TestDb;
use zettel_test_support::shell::{Ran, Shell};

use crate::command_line::{page_in, sign_in_at};
use crate::desk::{Desk, Way, with_a_yes};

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

/// A shell of somebody who writes at this address.
async fn writes_at(stage: &Stage, url: &str) -> Result<Shell> {
    let a = &stage.world.a;
    let secret = a.api_token(&stage.db, &a.member, TokenScope::Write);
    Ok(shell()?
        .set("ZTL_SERVER", url)
        .set("ZTL_WORKSPACE", &a.id.0.to_string())
        .set("ZTL_TOKEN", &secret.await?))
}

/// What `ztl` says about the page that is there, which it was told to make. Either way it is a success.
async fn says_that_it_is_there(stage: &Stage, title: &str, ran: &Ran) -> Result<Told> {
    let there = only(stage, title).await?;
    assert_eq!(ran.code, 0, "{title}: {ran:?}");
    let (told, said) = if ran.err.is_empty() {
        (Told::Made, &ran.out)
    } else {
        assert_eq!(ran.out, "", "{title}");
        assert!(ran.err.contains("it was done once"), "{title}: {ran:?}");
        (Told::MadeBefore, &ran.err)
    };
    assert!(said.contains(&there), "{title}: {ran:?}");
    Ok(told)
}

#[tokio::test]
async fn ztl_makes_a_page_once_wherever_the_connection_breaks() -> Result<()> {
    let db = TestDb::new().await?;
    let (tap, settings) = Tap::before(Settings::new(&db.url())?).await?;
    let stage = Stage::with(db, &settings).await?;
    let home = writes_at(&stage, &tap.url()).await?;
    for moment in Moment::ALL {
        let title = format!("Shell-{moment:?}");
        tap.seen()?;
        tap.cut(moment, is_change);
        let ran = home.run(&page_in(stage.pages.team.id, &title)).await?;
        let told = says_that_it_is_there(&stage, &title, &ran).await?;
        let mut sent = tap.seen()?;
        sent.retain(is_change);
        let came: Vec<_> = sent.iter().map(|asked| asked.came).collect();
        assert_eq!(came, [moment.came(), Came::Whole], "{moment:?}");
        assert_eq!(sent[0].body, sent[1].body, "{moment:?}");
        match moment.came() {
            Came::NotAtAll | Came::InPart => assert_eq!(told, Told::Made, "{moment:?}"),
            // As above: the first one goes on, or is given up.
            Came::Whole if moment == Moment::WhileItIsDone => {}
            Came::Whole => assert_eq!(told, Told::MadeBefore, "{moment:?}"),
        }
    }
    stage.end().await
}

/// Nobody has seen the secret, so whoever asked for it does not have what they wanted.
#[tokio::test]
async fn ztl_does_not_call_a_token_made_that_nobody_has_seen() -> Result<()> {
    let db = TestDb::new().await?;
    let (tap, settings) = Tap::before(Settings::new(&db.url())?).await?;
    let stage = Stage::with(db, &settings).await?;
    let email = &stage.world.a.member.email;
    let home = sign_in_at(&tap.url(), email, "a").await?;
    tap.cut(Moment::BeforeTheAnswer, is_change);
    let make = "tokens create --name Backup --scope read --lifetime week --reach.kind workspace \
                --reach.mcp refused --yes";
    let ran = home.run(make).await?;
    let said = ran.failed(10);
    let (_, command) = said.split_once("`ztl ").context("no way to take it back")?;
    let (command, _) = command.split_once('`').context("no end of the command")?;
    home.run(&format!("{command} --yes")).await?.printed();
    stage.end().await
}

/// A call has one key however often `ztl mcp` sends it.
#[tokio::test]
async fn an_assistant_behind_ztl_makes_a_page_once_wherever_the_connection_breaks() -> Result<()> {
    let db = TestDb::new().await?;
    let (tap, settings) = Tap::before(Settings::new(&db.url())?).await?;
    let stage = Stage::with(db, &settings).await?;
    let a = &stage.world.a;
    let secret = a.api_token(&stage.db, &a.member, TokenScope::Write).await?;
    let desk = Desk::new(Way::ThroughZtl(Speaks::Older), &tap.url(), &secret).await?;
    for moment in Moment::ALL {
        let title = format!("Assistant {moment:?}");
        let page =
            json!({ "parent": stage.pages.team.top(), "order": { "to": "last" }, "title": title });
        let order = with_a_yes(&desk, "create_page", page).await?;
        tap.seen()?;
        tap.cut(moment, |asked| asked.body.contains("tools/call"));
        let told = desk.call("create_page", order).await?;
        assert!(matches!(told, Heard::Done(_)), "{moment:?}: {told:?}");
        // It hears which page it is, whether this has made it or the one before.
        let there = only(&stage, &title).await?;
        assert!(format!("{told:?}").contains(&there), "{moment:?}: {told:?}");
        let mut sent = tap.seen()?;
        sent.retain(|asked| asked.body.contains("tools/call"));
        assert_eq!(sent.len(), 2, "{moment:?}: {sent:?}");
    }
    stage.end().await
}

/// The server does not know whether the change is stored, and `ztl` finds out.
#[tokio::test]
async fn ztl_finds_out_what_became_of_a_commit() -> Result<()> {
    let db = TestDb::new().await?;
    let wire = Wire::to(db.server()).await?;
    let settings = Settings::new(&db.url_through(wire.address()))?;
    let stage = Stage::with(db, &settings).await?;
    let home = writes_at(&stage, &stage.server.url()).await?;
    for (commit, told) in [
        (Commit::Lost, Told::Made),
        (Commit::Unanswered, Told::MadeBefore),
    ] {
        let title = format!("Commit-{commit:?}");
        wire.set(commit.of(&title));
        let ran = home.run(&page_in(stage.pages.team.id, &title)).await?;
        wire.has_failed().await?;
        assert_eq!(says_that_it_is_there(&stage, &title, &ran).await?, told);
    }
    stage.end().await
}

/// Whoever writes while the database is away waits a little, and is done when it is back.
#[tokio::test]
async fn ztl_goes_on_when_the_database_is_back() -> Result<()> {
    let db = TestDb::new().await?;
    let mut wire = Wire::to(db.server()).await?;
    let (tap, settings) = Tap::before(Settings::new(&db.url_through(wire.address()))?).await?;
    let stage = Stage::with(db, &settings).await?;
    let home = writes_at(&stage, &tap.url()).await?;
    wire.cut().await;
    let command = page_in(stage.pages.team.id, "Patience");
    let mut tried = 0;
    let away = async {
        // The second one comes once the first was refused.
        until("it has tried twice", async || {
            tried += tap.seen()?.iter().filter(|asked| is_change(asked)).count();
            Ok(tried >= 2)
        })
        .await?;
        wire.mend().await
    };
    let (ran, ()) = tokio::try_join!(home.run(&command), away)?;
    says_that_it_is_there(&stage, "Patience", &ran).await?;
    stage.end().await
}
