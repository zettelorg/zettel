//! What takes one call when the line is known: a page with its text, and a file.

use anyhow::{Context as _, Result, ensure};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use zettel_api::TokenScope;
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{PageWorld, World};

use super::Assistant;
use crate::support::App;

struct Scene {
    db: TestDb,
    app: App,
    pages: PageWorld,
    /// May write wherever the member may.
    assistant: Assistant,
}

impl Scene {
    async fn new() -> Result<Self> {
        let db = TestDb::new().await?;
        let world = World::create(&db).await?;
        let pages = PageWorld::create(&db, &world.a).await?;
        let app = App::with_rooms(&db).await?;
        let token = world
            .a
            .api_token(&db, &world.a.member, TokenScope::Write)
            .await?;
        Ok(Self {
            assistant: Assistant::new(&app, token),
            db,
            app,
            pages,
        })
    }

    async fn count(&self, table: &str) -> Result<Option<String>> {
        let all = match table {
            "pages" => "SELECT count(*)::text FROM pages",
            "files" => "SELECT count(*)::text FROM files",
            _ => "SELECT count(*)::text FROM blobs",
        };
        Ok(self.db.texts(all, &[]).await?.pop().flatten())
    }

    async fn close(self) -> Result<()> {
        self.app.stop().await;
        self.db.close().await
    }
}

/// Without the right line there is neither the page nor its text. The place of a page need not be said.
#[tokio::test]
async fn a_page_is_made_with_its_text() -> Result<()> {
    let scene = Scene::new().await?;
    // Far more than an id or a title may have.
    let long = "All that there is to say about soup. ".repeat(200);
    let text = format!("# Soup\n\n- [ ] peas\n\n{}\n", long.trim_end());
    let parent = json!({ "in": "page", "page_id": scene.pages.root });
    let mut page = json!({ "parent": parent, "title": "Soup", "markdown": text });
    let before = scene.count("pages").await?;
    let asked = scene.assistant.call("create_page", page.clone()).await?;
    assert_eq!(asked.code(), "destination_needed");
    page["destination"] = json!("Read by nobody: General");
    let wrong = scene.assistant.call("create_page", page.clone()).await?;
    assert_eq!(wrong.code(), "destination_changed");
    assert_eq!(scene.count("pages").await?, before);

    page["destination"] = json!("Read by 4 people: General / Plan");
    let made = scene.assistant.call("create_page", page).await?.done()?;
    assert_eq!(made["lost"], json!([]));
    let id = json!({ "page_id": made["node"]["id"] });
    let read = scene.assistant.call("read_page", id).await?.done()?;
    assert_eq!(read["markdown"], text);
    // It is the last one below its parent.
    let sibling = json!({ "page_id": scene.pages.extended });
    let sibling = scene.assistant.call("get_page", sibling).await?.done()?;
    let position = |page: &Value| page["node"]["position"].as_str().map(str::to_owned);
    ensure!(position(&made) > position(&sibling), "{made} {sibling}");
    // What comes next can be written without asking.
    assert_eq!(read["destination"], made["destination"]);
    scene.close().await
}

#[tokio::test]
async fn an_image_is_uploaded_and_shown() -> Result<()> {
    let scene = Scene::new().await?;
    // The smallest GIF there is.
    let image = b"GIF89a\x01\0\x01\0\0\0\0;";
    let page = scene.pages.child;
    let mut upload =
        json!({ "page_id": page, "name": "dot.gif", "content": STANDARD.encode(image) });
    let asked = scene.assistant.call("upload_file", upload.clone()).await?;
    assert_eq!(asked.code(), "destination_needed");
    let nothing = Some("0".to_owned());
    assert_eq!(scene.count("files").await?, nothing);
    assert_eq!(scene.count("blobs").await?, nothing);

    // The same line as for text on that page.
    let read = scene
        .assistant
        .call("read_page", json!({ "page_id": page }));
    upload["destination"] = read.await?.done()?["destination"].take();
    let file = scene
        .assistant
        .call("upload_file", upload.clone())
        .await?
        .done()?;
    assert_eq!(
        (&file["name"], &file["kind"]),
        (&json!("dot.gif"), &json!("image"))
    );
    let id = file["id"].as_str().context("no id")?;
    let line = format!("![A dot](zettel:file/{id})\n");
    let body = json!({ "mode": "append", "markdown": line });
    let show = json!({ "page_id": page, "body": body, "destination": upload["destination"] });
    scene.assistant.call("write_page", show).await?.done()?;
    let read = scene
        .assistant
        .call("read_page", json!({ "page_id": page }));
    let text: Value = read.await?.done()?["markdown"].take();
    ensure!(
        text.as_str().is_some_and(|text| text.ends_with(&line)),
        "{text}"
    );

    upload["content"] = json!("no base64!");
    let told = scene.assistant.call("upload_file", upload).await?;
    assert_eq!(told.code(), "bad_request");
    scene.close().await
}
