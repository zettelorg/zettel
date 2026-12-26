//! Wherever a connection breaks, a change arrives at the server once at most, and nobody is told that it was
//! made when they cannot know.
//!
//! Not from what the client says, but counted where it goes to the server, and in the database.

use anyhow::{Result, ensure};
use serde_json::{Value, json};
use zettel_api::{PageId, TokenScope};
use zettel_e2e::{Asked, Came, Connection, Moment, Settings, Stage, Tap, Told, shell};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::Tree;

use crate::desk::{ALL, Desk, Way, with_a_yes};

async fn stage() -> Result<(Stage, Tap)> {
    let db = TestDb::new().await?;
    let (tap, settings) = Tap::before(Settings::new(&db.url())?).await?;
    Ok((Stage::with(db, &settings).await?, tap))
}

/// How many pages have this title.
async fn count(stage: &Stage, title: &str) -> Result<usize> {
    let sql = "SELECT title FROM pages WHERE title = $1";
    Ok(stage.db.texts(sql, &[title]).await?.len())
}

/// A page to change, with a name that no other has.
async fn page(stage: &Stage, title: &str) -> Result<PageId> {
    let tree = Tree::new(&stage.db, &stage.world.a);
    tree.page(stage.pages.team.top(), title).await
}

/// Fails unless as many pages have the title as were asked for: none if the request did not arrive as a
/// whole, and one if it did, unless it was cut off so early that it may have been given up.
async fn expect_once(stage: &Stage, title: &str, moment: Moment, sent: &[Asked]) -> Result<()> {
    let [only] = sent else {
        anyhow::bail!("it was sent {} times: {sent:?}", sent.len());
    };
    ensure!(only.came == moment.came(), "{only:?}");
    let made = count(stage, title).await?;
    let is_right = match moment {
        Moment::BeforeTheRequest | Moment::InTheRequest => made == 0,
        Moment::WhileItIsDone => made <= 1,
        Moment::BeforeTheAnswer
        | Moment::AfterTheStatusLine
        | Moment::InTheHeaders
        | Moment::InTheBody => made == 1,
    };
    ensure!(is_right, "there are {made} of {title:?}");
    Ok(())
}

/// Nothing goes on when the server has stopped, so whatever came late is there now.
async fn end_without_twins(stage: Stage) -> Result<()> {
    stage.server.stop().await?;
    let twins = "SELECT title FROM pages GROUP BY title HAVING count(*) > 1";
    let twins = stage.db.texts(twins, &[]).await?;
    ensure!(twins.is_empty(), "made twice: {twins:?}");
    stage.db.close().await
}

/// A tool, what it is called with, and the title that a page has once it was called.
async fn orders(stage: &Stage, name: &str) -> Result<[(&'static str, Value, String); 3]> {
    let [old, original] = [format!("old {name}"), format!("original {name}")];
    let (renamed, new) = (format!("renamed {name}"), format!("new {name}"));
    let top = stage.pages.team.top();
    Ok([
        (
            "create_page",
            json!({ "parent": top, "order": { "to": "last" }, "title": new }),
            new,
        ),
        (
            "duplicate_page",
            json!({ "page_id": page(stage, &original).await?, "subpages": "none" }),
            format!("{original} (copy)"),
        ),
        (
            "change_page",
            json!({
                "page_id": page(stage, &old).await?,
                "body": { "edit": "set_title", "title": renamed },
            }),
            renamed,
        ),
    ])
}

/// Whether this is the call of a tool with a yes. The one before it, which asks for the line, has none.
fn is_order(asked: &Asked) -> bool {
    let message: Value = serde_json::from_str(&asked.body).unwrap_or_default();
    message["method"] == "tools/call" && message["params"]["arguments"]["destination"].is_string()
}

fn only(mut seen: Vec<Asked>, meant: impl Fn(&Asked) -> bool) -> Vec<Asked> {
    seen.retain(|asked| meant(asked));
    seen
}

#[tokio::test]
async fn an_assistant_changes_a_thing_once_wherever_the_connection_breaks() -> Result<()> {
    let (stage, tap) = stage().await?;
    let member = stage.member(&stage.world.a.member)?;
    let mut kept = 0;
    for way in ALL {
        let token = member.make_token("AI", TokenScope::Write).await?;
        let desk = Desk::new(way, &tap.url(), token.secret.expose()).await?;
        for moment in Moment::ALL {
            for (tool, order, title) in orders(&stage, &format!("{way:?} {moment:?}")).await? {
                let order = with_a_yes(&desk, tool, order).await?;
                tap.seen()?;
                tap.cut(moment, is_order);
                let told = desk.call(tool, order).await?;
                let Told::Nothing(said) = &told else {
                    anyhow::bail!("{title:?} was cut off: {told:?}");
                };
                let sent = only(tap.seen()?, is_order);
                expect_once(&stage, &title, moment, &sent).await?;
                match way {
                    Way::Directly(_) => {
                        kept += usize::from(sent[0].connection == Connection::Kept);
                    }
                    Way::ThroughZtl(_) => {
                        assert!(said.contains("may have been done"), "{said}");
                        // So there is none that could have ended just before.
                        assert_eq!(sent[0].connection, Connection::New, "{title}");
                    }
                }
            }
        }
    }
    assert!(kept > 0, "every request had a connection of its own");
    end_without_twins(stage).await
}

/// The client learns that its connection has ended only when it uses it, or just before.
#[tokio::test]
async fn a_connection_that_has_just_ended_does_not_make_two_of_one() -> Result<()> {
    let (stage, tap) = stage().await?;
    let member = stage.member(&stage.world.a.member)?;
    for way in ALL {
        let token = member.make_token("AI", TokenScope::Write).await?;
        let desk = Desk::new(way, &tap.url(), token.secret.expose()).await?;
        for round in 0..4 {
            for (tool, order, title) in orders(&stage, &format!("{way:?} {round}")).await? {
                let order = with_a_yes(&desk, tool, order).await?;
                tap.seen()?;
                tap.close_idle();
                let told = desk.call(tool, order).await?;
                let sent = only(tap.seen()?, is_order).len();
                let made = count(&stage, &title).await?;
                match told {
                    Told::Done(_) => assert_eq!((sent, made), (1, 1), "{title}"),
                    Told::Nothing(_) => assert!(made <= sent && sent <= 1, "{title}"),
                    Told::Refused(why) => anyhow::bail!("{title}: {why}"),
                }
            }
        }
    }
    end_without_twins(stage).await
}

#[tokio::test]
async fn ztl_changes_a_thing_once_and_reads_again_wherever_the_connection_breaks() -> Result<()> {
    let (stage, tap) = stage().await?;
    let a = &stage.world.a;
    let secret = a.api_token(&stage.db, &a.member, TokenScope::Write).await?;
    let home = shell()?
        .set("ZTL_SERVER", &tap.url())
        .set("ZTL_WORKSPACE", &a.id.0.to_string())
        .set("ZTL_TOKEN", &secret);
    let space = stage.pages.team.id.0;
    let is_change = |asked: &Asked| !asked.line.starts_with("GET ");
    for moment in Moment::ALL {
        let old = page(&stage, &format!("Old-{moment:?}")).await?.0;
        let original = page(&stage, &format!("Original-{moment:?}")).await?.0;
        let body = json!({
            "parent": stage.pages.team.top(), "order": { "to": "last" }, "title": format!("Raw-{moment:?}"),
            "icon": null,
        });
        for (command, input, title) in [
            (
                format!(
                    "pages create --title New-{moment:?} --no-icon --order.to last --parent.in space \
                     --parent.space-id {space}"
                ),
                String::new(),
                format!("New-{moment:?}"),
            ),
            (
                format!("pages duplicate {original} --subpages none"),
                String::new(),
                format!("Original-{moment:?} (copy)"),
            ),
            (
                format!("pages change {old} --edit set_title --title Renamed-{moment:?}"),
                String::new(),
                format!("Renamed-{moment:?}"),
            ),
            (
                format!("raw POST /api/workspaces/{}/pages --body -", a.id.0),
                body.to_string(),
                format!("Raw-{moment:?}"),
            ),
        ] {
            tap.cut(moment, is_change);
            let ran = home.run_with(&command, &input).await?;
            let said = ran.failed(8);
            assert!(said.contains("may have been done"), "{command}: {said}");
            let sent = only(tap.seen()?, is_change);
            expect_once(&stage, &title, moment, &sent).await?;
            assert_eq!(sent[0].connection, Connection::New, "{command}");
        }

        // What only reads is asked for again, which is what is counted here as well.
        tap.cut(moment, |asked| asked.line.contains("/tree"));
        let read = home.run("pages list-tree").await?;
        assert_eq!(read.code, 0, "{read:?}");
        let sent = only(tap.seen()?, |asked| asked.line.contains("/tree"));
        let came: Vec<Came> = sent.iter().map(|asked| asked.came).collect();
        assert_eq!(came, [moment.came(), Came::Whole]);
    }
    end_without_twins(stage).await
}
