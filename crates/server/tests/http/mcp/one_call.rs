//! What takes one call: a page with its text, and a file.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use anyhow::{Context as _, Result, ensure};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use tokio::sync::Semaphore;
use zettel_api::{ChangeKey, PageId, TokenScope};
use zettel_fetch_mock::{Internet, Reply};
use zettel_test_support::fixtures::{PageWorld, World};
use zettel_test_support::{TestDb, until};

use super::{Assistant, Told};
use crate::support::App;

/// The smallest there is.
const GIF: &[u8] = b"GIF89a\x01\0\x01\0\0\0\0;";

struct Scene {
    db: TestDb,
    app: App,
    pages: PageWorld,
    internet: Internet,
    /// What is below `/held/` comes once there is a permit for it.
    goes_on: Arc<Semaphore>,
    /// May write wherever the member may.
    assistant: Assistant,
}

impl Scene {
    async fn new() -> Result<Self> {
        let db = TestDb::new().await?;
        let world = World::create(&db).await?;
        let pages = PageWorld::create(&db, &world.a).await?;
        let internet = Internet::new();
        let site = IpAddr::from([93, 184, 216, 34]);
        internet.name("example.org", &[&[site]]);
        let goes_on = Arc::new(Semaphore::new(0));
        let held = Arc::clone(&goes_on);
        internet.site(SocketAddr::new(site, 80), move |path| {
            if path.starts_with("/held/") {
                let head = format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\r\n", GIF.len());
                Reply::Held(head.into_bytes(), Arc::clone(&held), GIF.to_vec())
            } else {
                Reply::ok("image/gif", GIF)
            }
        });
        let app = App::with_rooms(&db).await?.fetching_from(&internet)?;
        let token = world
            .a
            .api_token(&db, &world.a.member, TokenScope::Write)
            .await?;
        Ok(Self {
            assistant: Assistant::new(&app, token),
            db,
            app,
            pages,
            internet,
            goes_on,
        })
    }

    async fn close(self) -> Result<()> {
        self.app.stop().await;
        self.db.close().await
    }
}

/// The place of a page among its siblings need not be said.
#[tokio::test]
async fn a_page_is_made_with_its_text() -> Result<()> {
    let scene = Scene::new().await?;
    // Far more than an id or a title may have.
    let long = "All that there is to say about soup. ".repeat(200);
    let text = format!("- [ ] peas\n\n{}\n", long.trim_end());
    // Programs write the title there too, and the page has it already.
    let sent = format!("# Soup\n\n{text}");
    let parent = scene.pages.root;
    let page = json!({ "parent_page_id": parent, "title": "Soup", "markdown": sent });
    let made = scene.assistant.call("create_page", page).await?.done()?;
    assert_eq!(made["lost"], json!([]));
    assert_eq!(made["path"], json!(["General", "Plan"]));
    let id = json!({ "page_id": made["id"] });
    let read = scene.assistant.call("read_page", id).await?.done()?;
    assert_eq!(read["markdown"], text);
    // Where it is says the same as when it was made.
    assert_eq!((&read["path"], &read["url"]), (&made["path"], &made["url"]));
    ensure!(made["url"].as_str().is_some_and(|url| url.contains("/w/")));
    // It is the last one below its parent.
    let sibling = json!({ "page_id": scene.pages.extended });
    let sibling = scene.assistant.call("get_page", sibling).await?.done()?;
    let position = |page: &Value| page["sort_key"].as_str().map(str::to_owned);
    ensure!(position(&made) > position(&sibling), "{made} {sibling}");
    scene.close().await
}

/// The page as an assistant reads it.
async fn text_of(scene: &Scene, page: PageId) -> Result<String> {
    let read = json!({ "page_id": page });
    let mut read = scene.assistant.call("read_page", read).await?.done()?;
    let text = read["markdown"].take();
    text.as_str().map(str::to_owned).context("no text")
}

/// One call puts the image on the page, where people see it.
#[tokio::test]
async fn an_image_is_uploaded_and_shown() -> Result<()> {
    let scene = Scene::new().await?;
    let page = scene.pages.child;
    let before = text_of(&scene, page).await?;
    let mut upload = json!({ "page_id": page, "name": "dot.gif", "content": STANDARD.encode(GIF) });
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
    let line = format!("![dot.gif](zettel:file/{id})");
    assert_eq!(file["markdown"], line);
    let shown = text_of(&scene, page).await?;
    ensure!(
        shown.starts_with(before.trim_end()) && shown.ends_with(&format!("{line}\n")),
        "{shown}"
    );

    // Where the assistant wants it elsewhere, it says so, and has the line for it.
    upload["show"] = json!(false);
    let file = scene
        .assistant
        .call("upload_file", upload.clone())
        .await?
        .done()?;
    assert_eq!(text_of(&scene, page).await?, shown);
    let line = &file["markdown"];
    let show = json!({ "page_id": page, "mode": "append", "markdown": line });
    scene.assistant.call("write_page", show).await?.done()?;
    let line = file["markdown"].as_str().context("no line")?;
    let shown = text_of(&scene, page).await?;
    ensure!(shown.ends_with(&format!("{line}\n")), "{shown}");

    upload["content"] = json!("no base64!");
    let told = scene.assistant.call("upload_file", upload).await?;
    assert_eq!(told.code(), "bad_request");
    scene.close().await
}

/// A model cannot write out a photo, and names its address.
#[tokio::test]
async fn a_file_from_the_web_takes_one_call() -> Result<()> {
    let scene = Scene::new().await?;
    let page = scene.pages.child;
    let fetch = |url: &str| json!({ "page_id": page, "url": url });
    let url = "http://example.org/pictures/dot.gif";
    // The same message sent again is the same call.
    let key = ChangeKey::generate();
    let assistant = scene.assistant.clone().with_key(key);
    let file = assistant.call("upload_file", fetch(url)).await?.done()?;
    assert_eq!(
        (&file["name"], &file["kind"], &file["size_bytes"]),
        (&json!("dot.gif"), &json!("image"), &json!(GIF.len()))
    );
    let again = assistant.call("upload_file", fetch(url)).await?.done()?;
    assert_eq!(
        again["made"],
        json!({ "kind": "file", "file_id": file["id"] })
    );
    let line = file["markdown"].as_str().context("no line")?;
    let text = text_of(&scene, page).await?;
    assert_eq!(text.matches(line).count(), 1, "{text}");
    let files = scene
        .assistant
        .call("list_files", json!({ "page_id": page }));
    let files = files.await?.done()?;
    let shown = files["items"]
        .as_array()
        .context("no list")?
        .iter()
        .filter(|it| it["id"] == file["id"]);
    assert_eq!(shown.count(), 1);

    let Told::Refused(refused) = scene
        .assistant
        .call("upload_file", fetch("http://10.0.0.1/secret"))
        .await?
    else {
        anyhow::bail!("it was fetched");
    };
    assert_eq!(
        (&refused["code"], &refused["field"]),
        (&json!("bad_request"), &json!("url"))
    );
    assert_eq!(text_of(&scene, page).await?, text);
    scene.close().await
}

/// A model writes a page with its pictures, and one more into it, with one call for each.
#[tokio::test]
async fn a_text_brings_its_files_along() -> Result<()> {
    let scene = Scene::new().await?;
    let url = |name: &str| json!({ "url": format!("http://example.org/{name}.gif") });
    let new = json!({
        "parent_page_id": scene.pages.root, "title": "Trip",
        "markdown": "The way: ![way](file:1)", "files": [url("map"), url("way")],
    });
    let made = scene.assistant.call("create_page", new).await?.done()?;
    let page: PageId = serde_json::from_value(made["id"].clone())?;
    let map = made["files"][0].as_str().context("no line")?;
    let text = text_of(&scene, page).await?;
    ensure!(text.ends_with(&format!("{map}\n")), "{text}");
    ensure!(!text.contains("file:1"), "{text}");
    let files = json!([{ "content": STANDARD.encode(GIF), "name": "dot.gif" }]);
    let write =
        json!({ "page_id": page, "mode": "append", "markdown": "![dot](file:0)", "files": files });
    let written = scene.assistant.call("write_page", write).await?.done()?;
    let dot = written["files"][0].as_str().context("no line")?;
    let dot = dot.replace("dot.gif", "dot");
    let text = text_of(&scene, page).await?;
    ensure!(text.ends_with(&format!("{map}\n\n{dot}\n")), "{text}");

    let gone = json!({ "page_id": page, "files": [{ "url": "http://10.0.0.1/secret" }] });
    let Told::Refused(refused) = scene.assistant.call("write_page", gone).await? else {
        anyhow::bail!("it was fetched");
    };
    assert_eq!(
        (&refused["code"], &refused["field"]),
        (&json!("bad_request"), &json!("files[0].url"))
    );
    assert_eq!(text_of(&scene, page).await?, text);
    scene.close().await
}

/// The programs of an account have three places. Three slow files leave two of them for whatever else is asked.
#[tokio::test]
async fn slow_files_keep_no_other_call_waiting() -> Result<()> {
    let scene = Scene::new().await?;
    let page = scene.pages.child;
    let calls = [1, 2, 3].map(|it| {
        let url = format!("http://example.org/held/{it}.gif");
        json!({ "page_id": page, "url": url })
    });
    let upload = async |call: &Value| scene.assistant.call("upload_file", call.clone()).await;
    let uploads = futures_util::future::try_join_all(calls.iter().map(&upload));
    let meanwhile = async {
        until("all three are asked", async || {
            Ok(scene.internet.requests().len() == calls.len())
        })
        .await?;
        // None of them has come, and this one has its answer.
        text_of(&scene, page).await?;
        scene.goes_on.add_permits(calls.len());
        anyhow::Ok(())
    };
    let (told, ()) = tokio::try_join!(uploads, meanwhile)?;
    for (call, told) in calls.iter().zip(told) {
        let file = if told.code() == "still_fetching" {
            upload(call).await?.done()?
        } else {
            told.done()?
        };
        let line = file["markdown"].as_str().context("no line")?;
        let text = text_of(&scene, page).await?;
        assert_eq!(text.matches(line).count(), 1, "{text}");
    }
    assert_eq!(scene.internet.requests().len(), calls.len());
    scene.close().await
}

/// A text that waits for its file is in nobody's way: whoever sends another one meanwhile hears of their own file.
#[tokio::test]
async fn a_text_with_a_slow_file_keeps_no_other_text_waiting() -> Result<()> {
    let scene = Scene::new().await?;
    let write = async |page: PageId, name: &str| {
        let files = json!([{ "url": format!("http://example.org/held/{name}.gif") }]);
        let text =
            json!({ "page_id": page, "mode": "append", "markdown": "![](file:0)", "files": files });
        scene.assistant.call("write_page", text).await
    };
    let (page, other) = (scene.pages.child, scene.pages.extended);
    let meanwhile = async {
        until("the first one waits", async || {
            Ok(scene.internet.requests().len() == 1)
        })
        .await?;
        let told = write(other, "other").await?;
        assert_eq!(told.code(), "still_fetching");
        scene.goes_on.add_permits(2);
        anyhow::Ok(())
    };
    let (first, ()) = tokio::try_join!(write(page, "first"), meanwhile)?;
    first.done()?;
    write(other, "other").await?.done()?;
    for page in [page, other] {
        assert!(text_of(&scene, page).await?.contains("(zettel:file/"));
    }
    assert_eq!(scene.internet.requests().len(), 2);
    scene.close().await
}
