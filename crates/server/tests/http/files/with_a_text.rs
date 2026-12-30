//! Files that come with a text, in one request: what it shows, what it leaves behind when something is wrong with one of them, and
//! that nothing is there twice however often it is sent.

use anyhow::{Context as _, Result, ensure};
use axum::http::{Method, StatusCode};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use zettel_api::{ApiErrorCode, ChangeKey, PageId, TokenScope};
use zettel_fetch_mock::Reply;
use zettel_test_support::until;

use super::support::PNG;
use super::web::{Web, held};
use crate::support::{Answer, App};

const DONE: (u16, ApiErrorCode) = (409, ApiErrorCode::AlreadyDone);
const COMING: (u16, ApiErrorCode) = (429, ApiErrorCode::StillFetching);

/// What `example.org` has: a picture, and nothing below `/gone/`.
fn site(path: &str) -> Reply {
    if path.starts_with("/gone/") {
        Reply::Bytes(b"HTTP/1.1 404 Not Found\r\n\r\n".to_vec())
    } else {
        Reply::ok("image/png", PNG)
    }
}

fn picture(name: &str) -> Value {
    json!({ "url": format!("http://example.org/{name}.png") })
}

fn note(name: &str) -> Value {
    json!({ "content": STANDARD.encode(name), "name": format!("{name}.txt") })
}

/// Adds to the page, unless `body` says something else.
async fn write(web: &Web, page: PageId, body: &Value, key: ChangeKey) -> Result<Answer> {
    let mut body = body.clone();
    if body["mode"].is_null() && body["pieces"].is_null() {
        body["mode"] = json!("append");
    }
    let call = web.app.call(Method::PUT, &web.address(page, "markdown"));
    let call = call.cookie(&web.world.a.member);
    call.json(body.to_string()).key(key).send().await
}

/// Makes a page below `root` that is called `title`.
async fn make(web: &Web, title: &str, rest: &Value, key: ChangeKey) -> Result<Answer> {
    let mut body = json!({ "title": title, "parent_page_id": web.pages.root });
    let fields = body.as_object_mut().context("an object")?;
    fields.extend(rest.as_object().context("an object")?.clone());
    let pages = format!("/api/workspaces/{}/pages", web.world.a.id.0);
    let call = web.app.call(Method::POST, &pages);
    let call = call.cookie(&web.world.a.member);
    call.json(body.to_string()).key(key).send().await
}

/// Has a page made, and gives up once the site is asked for `count` files more.
async fn give_up(web: &Web, body: &Value, count: usize) -> Result<()> {
    let asked = web.internet.requests().len();
    tokio::select! {
        early = make(web, "Trip", body, ChangeKey::generate()) => {
            anyhow::bail!("nothing has come yet: {early:?}")
        }
        begun = until("the site is asked", async || {
            Ok(web.internet.requests().len() == asked + count)
        }) => begun?,
    }
    web.until_waiting(0).await
}

/// The lines of the files in an answer.
fn lines(answer: &Value) -> Vec<String> {
    let lines = answer["files"].as_array().into_iter().flatten();
    lines.filter_map(Value::as_str).map(str::to_owned).collect()
}

fn page_of(made: &Value) -> Result<PageId> {
    Ok(serde_json::from_value(made["id"].clone())?)
}

/// How many pages have this title.
async fn called(web: &Web, title: &str) -> Result<usize> {
    let found = "SELECT id::text FROM pages WHERE title = $1";
    Ok(web.db.texts(found, &[title]).await?.len())
}

async fn until_nothing_waits(web: &Web) -> Result<()> {
    let left = "SELECT id::text FROM blobs WHERE state = 'uploading'";
    until("the room of all that is on no page is free", async || {
        Ok(web.db.texts(left, &[]).await?.is_empty())
    })
    .await
}

#[tokio::test]
async fn a_text_shows_its_files_where_it_names_them() -> Result<()> {
    let web = Web::new(site).await?;
    let page = web.pages.child;
    let new = ChangeKey::generate;
    // The second one is not named, and goes to the end.
    let body = json!({
        "mode": "replace", "markdown": "# Trip\n\n![The map](file:1)\n\nSee [this](file:2).",
        "files": [note("list"), picture("map"), note("plan")],
    });
    let written: Value = write(&web, page, &body, new()).await?.json()?;
    let shown = lines(&written);
    let [list, map, plan] = shown.as_slice() else {
        anyhow::bail!("{written}");
    };
    ensure!(map.starts_with("![map.png](zettel:file/"), "{map}");
    ensure!(plan.starts_with("[plan.txt](zettel:file/"), "{plan}");
    let map = map.replace("map.png", "The map");
    let plan = plan.replace("plan.txt", "this");
    let text = format!("# Trip\n\n{map}\n\nSee {plan}.\n\n{list}\n");
    assert_eq!(web.text(page).await?, text);

    // In place of a piece, and with nothing but the files.
    let piece = json!({ "old": format!("See {plan}."), "new": "![](file:0)\n\nand [b](file:1)" });
    let body = json!({ "pieces": [piece], "files": [picture("one"), note("two"), note("three")] });
    let written: Value = write(&web, page, &body, new()).await?.json()?;
    let last = lines(&written).pop().context("three lines")?;
    let text = web.text(page).await?;
    ensure!(!text.contains("See") && !text.contains("file:0"), "{text}");
    ensure!(text.contains("and [b](zettel:file/"), "{text}");
    ensure!(text.ends_with(&format!("{list}\n\n{last}\n")), "{text}");
    let body = json!({ "files": [picture("alone")] });
    let written: Value = write(&web, page, &body, new()).await?.json()?;
    let alone = lines(&written).pop().context("one line")?;
    assert_eq!(
        web.text(page).await?,
        format!("{}\n\n{alone}\n", text.trim_end())
    );
    // Under a heading they stand where the text would.
    let body = json!({ "heading": "Trip", "markdown": "x", "files": [note("four")] });
    write(&web, page, &body, new()).await?.json::<Value>()?;
    assert_eq!(web.files(page).await?.len(), 8);
    // Without files the answer has nothing about any.
    let body = json!({ "mode": "append", "markdown": "The end" });
    let plain: Value = write(&web, page, &body, new()).await?.json()?;
    assert_eq!(plain.get("files"), None);
    web.close().await
}

#[tokio::test]
async fn a_page_is_made_with_its_files() -> Result<()> {
    let web = Web::new(site).await?;
    let body = json!({
        "markdown": "# Trip\n\n![The map](file:0)",
        "files": [picture("map"), note("plan")],
    });
    let key = ChangeKey::generate();
    let made: Value = make(&web, "Trip", &body, key).await?.json()?;
    let page = page_of(&made)?;
    let lines = lines(&made);
    let [map, plan] = lines.as_slice() else {
        anyhow::bail!("{made}");
    };
    let text = format!("{}\n\n{plan}\n", map.replace("map.png", "The map"));
    assert_eq!(web.text(page).await?, text);
    assert_eq!(web.files(page).await?.len(), 2);
    // Sent again, it asks nobody for anything.
    let again = make(&web, "Trip", &body, key).await?;
    assert_eq!(again.refused_as()?, DONE);
    assert_eq!(
        (called(&web, "Trip").await?, web.internet.requests().len()),
        (1, 1)
    );
    until_nothing_waits(&web).await?;

    // A page can be nothing but its files.
    let body = json!({ "files": [picture("map")] });
    let made = make(&web, "Pictures", &body, ChangeKey::generate());
    let made: Value = made.await?.json()?;
    assert_eq!(made.get("lost"), None);
    assert_eq!(web.files(page_of(&made)?).await?, ["map.png"]);
    web.close().await
}

/// The text is not lost with a file: whoever sent it hears which one is wrong and why, and the same without that one works at
/// once, without asking for the others again.
#[tokio::test]
async fn a_file_that_does_not_come_is_named_and_nothing_is_written() -> Result<()> {
    let web = Web::new(site).await?;
    let page = web.pages.child;
    let before = web.text(page).await?;
    let gone = json!({ "url": "http://example.org/gone/b.png" });
    let text = |files: Value| json!({ "markdown": "![](file:0)", "files": files });
    let bad = text(json!([picture("map"), gone, note("plan")]));
    let good = text(json!([picture("map"), note("plan")]));
    let is_refused = |answer: &Answer| {
        assert_eq!(answer.refused_as()?, (400, ApiErrorCode::BadRequest));
        let error = answer.error()?;
        assert_eq!(error.field.as_deref(), Some("files[1].url"));
        for words in [
            "answered with 404",
            "The text was not written",
            "without this one",
        ] {
            ensure!(error.message.contains(words), "{}", error.message);
        }
        anyhow::Ok(())
    };
    is_refused(&write(&web, page, &bad, ChangeKey::generate()).await?)?;
    is_refused(&make(&web, "Trip", &bad, ChangeKey::generate()).await?)?;
    assert_eq!(
        (web.text(page).await?, called(&web, "Trip").await?),
        (before, 0)
    );
    // Both have asked for one picture, and each for the file that is not there.
    until("the picture is asked for", async || {
        Ok(web.internet.requests().len() == 3)
    })
    .await?;
    // What was sent along is stored last, so it is nowhere.
    let sent = "SELECT id::text FROM files WHERE name = 'plan.txt'";
    assert!(web.db.texts(sent, &[]).await?.is_empty());

    let written = write(&web, page, &good, ChangeKey::generate()).await?;
    assert_eq!(written.status, StatusCode::OK, "{written:?}");
    let made = make(&web, "Trip", &good, ChangeKey::generate()).await?;
    assert_eq!(made.status, StatusCode::CREATED, "{made:?}");
    assert_eq!(web.internet.requests().len(), 4);
    assert_eq!(web.files(page).await?.len(), 2);
    web.close().await
}

/// Before anybody is asked for a file.
#[tokio::test]
async fn what_is_wrong_with_the_request_is_said_at_once() -> Result<()> {
    let web = Web::new(site).await?;
    let page = web.pages.child;
    let map = picture("map");
    let many = vec![map.clone(); 11];
    for (body, field) in [
        (
            json!({ "markdown": "![](file:1)", "files": [map] }),
            "markdown",
        ),
        (json!({ "markdown": "![](file:0)" }), "markdown"),
        (json!({ "files": [map, {}] }), "files[1].url"),
        (
            json!({ "files": [map, { "content": "aGk=" }] }),
            "files[1].name",
        ),
        (
            json!({ "files": [{ "content": "no base64!", "name": "a" }] }),
            "files[0].content",
        ),
        (
            json!({ "files": [{ "url": "file:///etc/passwd" }] }),
            "files[0].url",
        ),
        (json!({ "files": many }), "files"),
    ] {
        for refused in [
            write(&web, page, &body, ChangeKey::generate()).await?,
            make(&web, "Trip", &body, ChangeKey::generate()).await?,
        ] {
            assert_eq!(
                refused.refused_as()?,
                (400, ApiErrorCode::BadRequest),
                "{body}"
            );
            assert_eq!(refused.error()?.field.as_deref(), Some(field), "{body}");
        }
    }
    let piece = json!({ "old": "x", "new": "[a](file:0)" });
    let pieces = json!({ "pieces": [{ "old": "y", "new": "" }, piece] });
    let refused = write(&web, page, &pieces, ChangeKey::generate()).await?;
    assert_eq!(refused.error()?.field.as_deref(), Some("pieces[1].new"));
    // Nor for whoever may not write there.
    let body = json!({ "files": [map] });
    let trashed = write(&web, web.pages.trashed, &body, ChangeKey::generate()).await?;
    assert_eq!(trashed.refused_as()?, (409, ApiErrorCode::PageTrashed));
    let nowhere = json!({ "parent_page_id": web.pages.trashed, "files": [map] });
    let nowhere = make(&web, "Trip", &nowhere, ChangeKey::generate()).await?;
    assert_eq!(nowhere.refused_as()?, (409, ApiErrorCode::PageTrashed));
    assert!(web.internet.connected().is_empty());
    web.close().await
}

/// The files are commits of their own on a page that is there. A server that ends after them leaves them on the page and nothing
/// of the text, and the same request, sent to the next server, writes the text with the files that are there.
#[tokio::test]
async fn a_text_that_is_not_written_finds_its_files_the_next_time() -> Result<()> {
    let mut web = Web::new(site).await?;
    let page = web.pages.child;
    let body = json!({
        "pieces": [{ "old": "Soup", "new": "![](file:0)" }],
        "files": [picture("map"), note("plan")],
    });
    let key = ChangeKey::generate();
    // The page has no such piece yet.
    let refused = write(&web, page, &body, key).await?;
    assert_eq!(refused.refused_as()?, (400, ApiErrorCode::BadRequest));
    let error = refused.error()?;
    assert_eq!(error.field.as_deref(), Some("pieces"));
    for words in [
        "need not be sent again",
        "\n![map.png](zettel:file/",
        "\n[plan.txt](zettel:file/",
    ] {
        ensure!(error.message.contains(words), "{}", error.message);
    }
    assert_eq!(web.files(page).await?.len(), 2);

    web.app.stop().await;
    web.app = App::with_rooms(&web.db)
        .await?
        .fetching_from(&web.internet)?;
    let soup = json!({ "mode": "append", "markdown": "Soup" });
    write(&web, page, &soup, ChangeKey::generate())
        .await?
        .json::<Value>()?;
    let written: Value = write(&web, page, &body, key).await?.json()?;
    for line in lines(&written) {
        ensure!(error.message.contains(&line), "{line} is new");
    }
    let again = write(&web, page, &body, key).await?;
    assert_eq!(again.refused_as()?, DONE);
    assert_eq!(web.files(page).await?.len(), 2);
    assert_eq!(web.internet.requests().len(), 1);
    web.close().await
}

/// A page that is not made has no file, and nothing of one stays when the server ends.
#[tokio::test]
async fn a_page_that_nobody_waited_for_leaves_nothing() -> Result<()> {
    let (goes_on, reply) = held();
    let web = Web::new(reply).await?;
    let body = json!({ "files": [{ "url": "http://example.org/notes.txt" }] });
    give_up(&web, &body, 1).await?;
    goes_on.add_permits(1);
    // It is there for whoever asks again, however they name it.
    let made: Value = make(&web, "Trip", &body, ChangeKey::generate())
        .await?
        .json()?;
    assert_eq!(web.files(page_of(&made)?).await?, ["notes.txt"]);
    assert_eq!(
        (called(&web, "Trip").await?, web.internet.requests().len()),
        (1, 1)
    );
    until_nothing_waits(&web).await?;

    give_up(&web, &body, 1).await?;
    goes_on.add_permits(1);
    let arrived = "SELECT c.blob_id::text FROM blob_chunks c JOIN blobs b ON b.id = c.blob_id
                    WHERE b.state = 'uploading'";
    until("the file has come", async || {
        Ok(!web.db.texts(arrived, &[]).await?.is_empty())
    })
    .await?;
    web.app.state()?.shutdown().cancel();
    until_nothing_waits(&web).await?;
    assert_eq!(called(&web, "Trip").await?, 1);
    let named = "SELECT id::text FROM files WHERE name = 'notes.txt'";
    assert_eq!(web.db.texts(named, &[]).await?.len(), 1);
    web.close().await
}

/// One of an account waits for its files, and the others hear that theirs are coming. Nothing is written for them, and what they
/// are told to do gets them everything, once.
#[tokio::test]
async fn whoever_waits_no_longer_is_told_to_ask_again() -> Result<()> {
    let (goes_on, reply) = held();
    let web = Web::new(reply).await?;
    let page = web.pages.child;
    let before = web.text(page).await?;
    let body = |name: &str| {
        let files = json!([{ "url": format!("http://example.org/{name}.txt") }, note("plan")]);
        json!({ "markdown": "[a](file:0)", "files": files })
    };
    let (slow, other) = (body("slow"), body("other"));
    let new = ChangeKey::generate;
    let meanwhile = async {
        web.until_waiting(1).await?;
        for told in [
            write(&web, page, &other, new()).await?,
            make(&web, "Trip", &other, new()).await?,
        ] {
            assert_eq!(told.refused_as()?, COMING);
            let message = told.error()?.message;
            ensure!(message.contains("nothing is written yet"), "{message}");
            ensure!(message.contains("send the same request again"), "{message}");
            assert_eq!(told.error()?.field.as_deref(), Some("files[0]"));
        }
        assert_eq!(
            (web.text(page).await?, called(&web, "Trip").await?),
            (before, 0)
        );
        goes_on.add_permits(3);
        anyhow::Ok(())
    };
    let (first, ()) = tokio::try_join!(write(&web, page, &slow, new()), meanwhile)?;
    assert_eq!(first.status, StatusCode::OK, "{first:?}");
    let second = write(&web, page, &other, new()).await?;
    assert_eq!(second.status, StatusCode::OK, "{second:?}");
    let made = make(&web, "Trip", &other, new()).await?;
    assert_eq!(made.status, StatusCode::CREATED, "{made:?}");
    assert_eq!(web.internet.requests().len(), 3);
    // Two that were fetched, and two that were sent along: those of the request that was told to wait were not stored then.
    assert_eq!(web.files(page).await?.len(), 4);
    web.close().await
}

/// Two files of one page have one address. The site is asked for both once, however often the page is asked for, and nothing is left.
#[tokio::test]
async fn an_address_that_a_text_names_twice_is_fetched_twice() -> Result<()> {
    let (goes_on, reply) = held();
    let web = Web::new(reply).await?;
    let logo = json!({ "url": "http://example.org/logo.txt" });
    let body = json!({ "files": [logo, logo] });
    give_up(&web, &body, 2).await?;
    goes_on.add_permits(2);
    let made = make(&web, "Trip", &body, ChangeKey::generate()).await?;
    let page = page_of(&made.json()?)?;
    assert_eq!(web.files(page).await?, ["logo.txt", "logo.txt"]);
    assert_eq!(
        (called(&web, "Trip").await?, web.internet.requests().len()),
        (1, 2)
    );
    until_nothing_waits(&web).await?;
    web.close().await
}

/// Leaves room for one more file on a page that has none.
async fn fill(web: &Web, page: PageId) -> Result<()> {
    let fill = "INSERT INTO files (workspace_id, id, page_id, blob_id, name, created_by)
                SELECT f.workspace_id, gen_random_uuid(), $1::uuid, f.blob_id, 'old', f.created_by
                  FROM files f, generate_series(1, 1999) WHERE f.id = $2::uuid";
    let (on, like) = (page.0.to_string(), web.bodies.file.0.to_string());
    web.db.run(fill, &[&on, &like]).await?;
    Ok(())
}

/// Takes one of those away.
async fn make_room(web: &Web) -> Result<()> {
    let one = "DELETE FROM files WHERE id = (SELECT id FROM files WHERE name = 'old' LIMIT 1)";
    ensure!(web.db.run(one, &[]).await? == 1);
    Ok(())
}

/// The names of all others on the page.
async fn brought(web: &Web, page: PageId) -> Result<Vec<String>> {
    let names = "SELECT name FROM files WHERE page_id = $1::uuid AND name <> 'old' ORDER BY name";
    let names = web.db.texts(names, &[&page.0.to_string()]).await?;
    Ok(names.into_iter().flatten().collect())
}

/// The first file goes on a page that has no room for the second. So the text is not written, and whoever sent it hears which
/// file is there and which one is not. Once there is room, the same request brings the second one alone.
#[tokio::test]
async fn a_page_that_is_full_says_which_files_it_has() -> Result<()> {
    let web = Web::new(site).await?;
    let page = web.pages.child;
    let before = web.text(page).await?;
    fill(&web, page).await?;
    let body = json!({ "markdown": "x", "files": [note("list"), note("plan")] });
    let key = ChangeKey::generate();
    let refused = write(&web, page, &body, key).await?;
    assert_eq!(refused.refused_as()?, (409, ApiErrorCode::Conflict));
    let error = refused.error()?;
    assert_eq!(error.field.as_deref(), Some("files[1]"));
    let is_named = |name: &str| {
        error
            .message
            .contains(&format!("[{name}.txt](zettel:file/"))
    };
    ensure!(is_named("list") && !is_named("plan"), "{}", error.message);
    assert_eq!(web.text(page).await?, before);
    until_nothing_waits(&web).await?;

    make_room(&web).await?;
    let written: Value = write(&web, page, &body, key).await?.json()?;
    assert_eq!(lines(&written).len(), 2);
    assert_eq!(brought(&web, page).await?, ["list.txt", "plan.txt"]);
    web.close().await
}

/// The first of two files with one address is on the page already, and the second one still waits for whoever asks.
#[tokio::test]
async fn the_second_of_two_equal_files_is_not_fetched_again() -> Result<()> {
    let web = Web::new(site).await?;
    let page = web.pages.child;
    fill(&web, page).await?;
    let body = json!({ "files": [picture("logo"), picture("logo")] });
    let key = ChangeKey::generate();
    let refused = write(&web, page, &body, key).await?;
    assert_eq!(refused.error()?.field.as_deref(), Some("files[1]"));
    make_room(&web).await?;
    write(&web, page, &body, key).await?.json::<Value>()?;
    assert_eq!(brought(&web, page).await?, ["logo.png", "logo.png"]);
    assert_eq!(web.internet.requests().len(), 2);
    web.close().await
}

/// The next server has to fetch the second file again, and the first one is on the page. Whoever asks hears both.
#[tokio::test]
async fn a_file_that_is_slow_the_next_time_does_not_hide_the_first() -> Result<()> {
    let (goes_on, reply) = held();
    let mut web = Web::new(reply).await?;
    let page = web.pages.child;
    fill(&web, page).await?;
    let slow = json!({ "url": "http://example.org/notes.txt" });
    let body = json!({ "files": [note("list"), slow] });
    let key = ChangeKey::generate();
    goes_on.add_permits(1);
    let refused = write(&web, page, &body, key).await?;
    assert_eq!(refused.refused_as()?, (409, ApiErrorCode::Conflict));
    web.app.stop().await;
    web.app = App::with_rooms(&web.db)
        .await?
        .fetching_from(&web.internet)?;
    make_room(&web).await?;

    let other = json!({ "files": [{ "url": "http://example.org/other.txt" }] });
    let meanwhile = async {
        web.until_waiting(1).await?;
        let told = write(&web, page, &body, key).await?;
        assert_eq!(told.refused_as()?, COMING);
        let error = told.error()?;
        assert_eq!(error.field.as_deref(), Some("files[1]"));
        let message = error.message;
        ensure!(message.contains("\n[list.txt](zettel:file/"), "{message}");
        ensure!(!message.contains("nothing is written"), "{message}");
        goes_on.add_permits(2);
        anyhow::Ok(())
    };
    let (made, ()) =
        tokio::try_join!(make(&web, "Trip", &other, ChangeKey::generate()), meanwhile)?;
    assert_eq!(made.status, StatusCode::CREATED, "{made:?}");
    write(&web, page, &body, key).await?.json::<Value>()?;
    assert_eq!(brought(&web, page).await?, ["list.txt", "notes.txt"]);
    web.close().await
}

/// A file is on one page. So of two pages with the same picture that are made at the same time, each has one of its own.
#[tokio::test]
async fn two_new_pages_do_not_share_a_file() -> Result<()> {
    let web = Web::new(site).await?;
    let body = json!({ "files": [picture("logo"), picture("logo")] });
    let new = ChangeKey::generate;
    let (one, other) = tokio::try_join!(
        make(&web, "One", &body, new()),
        make(&web, "Other", &body, new()),
    )?;
    for (title, mut made) in [("One", one), ("Other", other)] {
        if made.status != StatusCode::CREATED {
            // The one that did not get to wait for long.
            assert_eq!(made.refused_as()?, COMING);
            made = make(&web, title, &body, new()).await?;
        }
        let page = page_of(&made.json()?)?;
        assert_eq!(web.files(page).await?, ["logo.png", "logo.png"]);
        assert_eq!(called(&web, title).await?, 1);
    }
    until_nothing_waits(&web).await?;
    web.close().await
}

/// That the text of a page cannot be read is found when it is opened, and the files are there by then.
#[tokio::test]
async fn files_on_a_damaged_page_are_named() -> Result<()> {
    let web = Web::new(site).await?;
    let page = web.bodies.damaged;
    let before = web.files(page).await?.len();
    let body = json!({ "files": [note("plan")] });
    let refused = write(&web, page, &body, ChangeKey::generate()).await?;
    assert_eq!(refused.refused_as()?, (409, ApiErrorCode::PageDamaged));
    let message = refused.error()?.message;
    ensure!(message.contains("\n[plan.txt](zettel:file/"), "{message}");
    assert_eq!(web.files(page).await?.len(), before + 1);
    web.close().await
}

#[tokio::test]
async fn whoever_may_only_read_has_nothing_fetched() -> Result<()> {
    let web = Web::new(site).await?;
    let a = &web.world.a;
    let token = a.api_token(&web.db, &a.member, TokenScope::Read).await?;
    let body = json!({ "mode": "append", "files": [picture("map")] });
    let call = web
        .app
        .call(Method::PUT, &web.address(web.pages.child, "markdown"));
    let call = call.header(axum::http::header::AUTHORIZATION, format!("Bearer {token}"));
    let refused = call.json(body.to_string()).send().await?;
    assert_eq!(refused.refused_as()?, (403, ApiErrorCode::Forbidden));
    assert!(web.internet.connected().is_empty());
    web.close().await
}
