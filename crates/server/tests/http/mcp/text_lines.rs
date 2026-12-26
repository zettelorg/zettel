//! What a person reads before a program changes the text of a page, and that nothing happens without it.

use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json};
use zettel_api::{PageId, TokenScope};
use zettel_doc::blocks;
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Bodies, PageWorld, World, paragraph};

use super::lines::{line, say};
use super::{Assistant, trusted};
use crate::support::App;

/// `Budget` has ten lines, and an assistant of the member may write.
struct Scene {
    db: TestDb,
    app: App,
    world: World,
    pages: PageWorld,
    assistant: Assistant,
}

impl Scene {
    async fn new() -> Result<Self> {
        let db = TestDb::new().await?;
        let world = World::create(&db).await?;
        let pages = PageWorld::create(&db, &world.a).await?;
        let bodies = Bodies::new(&db, &world.a).await?;
        let lines: Vec<_> = (0..10).map(|it| paragraph(&format!("Line {it}"))).collect();
        // As the server stores it: every block has an id.
        bodies.draw(pages.child, blocks::write(&lines)?).await?;
        let app = App::with_rooms(&db).await?;
        let token = trusted(&db, &world.a, &world.a.member, TokenScope::Write).await?;
        Ok(Self {
            assistant: Assistant::new(&app, token),
            db,
            app,
            world,
            pages,
        })
    }

    async fn read(&self, page: PageId) -> Result<Value> {
        let told = self.assistant.call("read_page", json!({ "page_id": page }));
        told.await?.done()
    }

    async fn close(self) -> Result<()> {
        self.app.stop().await;
        self.db.close().await
    }
}

fn write(page: PageId, body: Value) -> Value {
    json!({ "page_id": page, "body": body })
}

#[tokio::test]
async fn the_line_says_how_much_of_which_page_goes_and_who_reads_it() -> Result<()> {
    let scene = Scene::new().await?;
    let page = scene.pages.child;
    let read = scene.read(page).await?;
    let version = &read["version"];
    let piece = |old: &str, new: &str| json!({ "old": old, "new": new });
    let pieces = [piece("Line 3", "Line three"), piece("Line 4\n\n", "")];
    let replace = |text: &str| json!({ "mode": "replace", "markdown": text, "expected": version });
    let point = scene
        .assistant
        .call("get_page_blocks", json!({ "page_id": page }));
    let point = point.await?.done()?["version"].take();
    let blocks = json!({ "mode": "replace", "blocks": [], "expected": point });
    let same = read["markdown"].as_str().context("no text")?;
    let extended = scene.pages.extended;
    let expected = [
        (
            "write_page",
            write(page, json!({ "mode": "append", "markdown": "More" })),
            "Read by 4 people: General / Plan / Budget",
        ),
        (
            "write_page",
            write(
                page,
                json!({ "mode": "exchange", "pieces": pieces, "expected": version }),
            ),
            "Change the text of a page of 10 blocks: 1 changed, 1 removed, and 7 characters are gone. \
             Read by 4 people. Page: General / Plan / Budget",
        ),
        (
            "write_page",
            write(page, replace("Something else")),
            "Change the text of a page of 10 blocks: 1 changed, 9 removed, and 60 characters are gone. \
             Read by 4 people. Page: General / Plan / Budget",
        ),
        (
            "write_page",
            write(page, replace(same)),
            "Change nothing in the text of a page of 10 blocks. Read by 4 people. \
             Page: General / Plan / Budget",
        ),
        (
            "write_page_blocks",
            write(page, blocks),
            "Change the text of a page of 10 blocks: 10 removed, and 60 characters are gone. \
             Read by 4 people. Page: General / Plan / Budget",
        ),
        (
            "write_page",
            write(
                extended,
                json!({ "mode": "append", "markdown": "Hello, Gus" }),
            ),
            "Read by 5 people, 1 of them a guest: General / Plan / Notes for Gus",
        ),
    ];
    say(&scene.assistant, &expected).await?;
    assert_eq!(
        scene.read(page).await?,
        read,
        "asking has changed something"
    );
    scene.close().await
}

/// Whoever has read a page can add something to it without asking first: the line came with the text.
#[tokio::test]
async fn the_line_for_more_text_comes_with_what_is_there() -> Result<()> {
    let scene = Scene::new().await?;
    let page = scene.pages.child;
    let read = scene.read(page).await?;
    let mut more = write(page, json!({ "mode": "append", "markdown": "More" }));
    more["destination"] = read["destination"].clone();
    scene.assistant.call("write_page", more).await?.done()?;
    let now = scene.read(page).await?;
    let text = now["markdown"].as_str().context("no text")?;
    ensure!(text.ends_with("Line 9\n\nMore\n"), "{text}");
    // It is not enough to take something away.
    let mut all = json!({ "mode": "replace", "markdown": "", "expected": now["version"] });
    all = write(page, all);
    all["destination"] = read["destination"].clone();
    let told = scene.assistant.call("write_page", all).await?;
    assert_eq!(told.code(), "destination_changed");
    assert_eq!(scene.read(page).await?, now);
    scene.close().await
}

/// Other people can read it by now, or it says something else. What they agreed to is not what would happen.
#[tokio::test]
async fn a_line_of_before_does_not_do() -> Result<()> {
    let scene = Scene::new().await?;
    let page = scene.pages.child;
    let version = scene.read(page).await?["version"].take();
    let pieces = [json!({ "old": "Line 1", "new": "One" })];
    let exchange = json!({ "mode": "exchange", "expected": version, "pieces": pieces });
    let exchange = write(page, exchange);
    let mut asked = exchange.clone();
    asked["destination"] = line(&scene.assistant, "write_page", exchange).await?.into();
    // The line of a smaller change is none for a larger one.
    let mut larger = asked.clone();
    larger["body"]["pieces"] = json!([pieces[0], { "old": "Line 2", "new": "Two" }]);
    let told = scene.assistant.call("write_page", larger).await?;
    assert_eq!(told.code(), "destination_changed", "{told:?}");
    let demote = "UPDATE memberships SET role = 'guest' WHERE user_id = $1::uuid";
    let admin = scene.world.a.admin.id.0.to_string();
    scene.db.run(demote, &[&admin]).await?;
    let told = scene.assistant.call("write_page", asked.clone()).await?;
    assert_eq!(told.code(), "destination_changed", "{told:?}");
    assert_eq!(scene.read(page).await?["version"], version);

    // With the right one it goes through, and that is written down once.
    let done = scene.assistant.insist("write_page", asked).await?.done()?;
    ensure!(done["version"] != version, "{done}");
    let text = scene.read(page).await?["markdown"].take();
    let text = text.as_str().context("no text")?;
    ensure!(text.contains("One") && !text.contains("Line 1"), "{text}");
    let lines = "SELECT count(*)::text FROM token_activity WHERE operation = 'write_page' AND outcome = 'done'";
    for _ in 0..100 {
        if scene.db.texts(lines, &[]).await? == [Some("1".to_owned())] {
            return scene.close().await;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    anyhow::bail!("it is not written down once")
}

/// Text is on its way to the page while the person thinks, and the model gets `body_changed` and not a line.
#[tokio::test]
async fn a_version_that_is_gone_is_said_before_anybody_is_asked() -> Result<()> {
    let scene = Scene::new().await?;
    let page = scene.pages.child;
    let read = scene.read(page).await?;
    let more = write(page, json!({ "mode": "append", "markdown": "Meanwhile" }));
    scene.assistant.insist("write_page", more).await?.done()?;
    let all = json!({ "mode": "replace", "markdown": "x", "expected": read["version"] });
    let told = scene.assistant.call("write_page", write(page, all)).await?;
    assert_eq!(told.code(), "body_changed");
    scene.close().await
}
