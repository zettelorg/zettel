//! Files that their page shows from the start. The file and the edit of the page are two commits, so these tests are about
//! what is there when only the first of them was made.

use anyhow::Result;
use axum::http::{Method, StatusCode};
use serde_json::json;
use zettel_api::{ApiErrorCode, ChangeKey, Made, PageId, UploadedFile};
use zettel_fetch_mock::Reply;

use super::support::PNG;
use super::web::Web;
use crate::support::Answer;

const DONE: (u16, ApiErrorCode) = (409, ApiErrorCode::AlreadyDone);

async fn upload(web: &Web, page: PageId, query: &str, key: ChangeKey) -> Result<Answer> {
    let address = web.address(page, &format!("files{query}"));
    let call = web.app.call(Method::POST, &address);
    call.cookie(&web.world.a.member)
        .bytes(PNG)
        .key(key)
        .send()
        .await
}

#[tokio::test]
async fn a_file_is_the_last_block_of_its_page() -> Result<()> {
    let web = Web::new(|_| Reply::ok("text/plain", "notes")).await?;
    let page = web.pages.child;
    let before = web.text(page).await?;
    let picture = upload(&web, page, "?name=map.png&show=true", ChangeKey::generate()).await?;
    assert_eq!(picture.status, StatusCode::CREATED);
    let picture: UploadedFile = picture.json()?;
    let notes = json!({ "url": "http://example.org/notes.txt", "show": true });
    let notes = web.fetched(&notes).await?;
    let text = web.text(page).await?;
    assert!(text.starts_with(before.trim_end()), "{text}");
    let end = format!("{}\n\n{}\n", picture.markdown, notes.markdown);
    assert!(text.ends_with(&end), "{text}");
    // Not before somebody asks for it.
    let hidden = upload(&web, page, "?name=map.png", ChangeKey::generate()).await?;
    assert_eq!(hidden.status, StatusCode::CREATED);
    assert_eq!(web.text(page).await?, text);
    web.close().await
}

/// A browser, a proxy, `ztl` and the tools send a request again when its answer got lost.
#[tokio::test]
async fn a_request_that_comes_twice_shows_one_file() -> Result<()> {
    let web = Web::new(|_| Reply::ok("text/plain", "notes")).await?;
    let (member, page) = (&web.world.a.member, web.pages.child);
    let (sent, fetched) = (ChangeKey::generate(), ChangeKey::generate());
    let query = "?name=map.png&show=true";
    let picture: UploadedFile = upload(&web, page, query, sent).await?.json()?;
    let body = json!({ "url": "http://example.org/notes.txt", "show": true });
    // Both at once.
    let both = tokio::try_join!(
        web.fetch(member, page, &body, fetched),
        web.fetch(member, page, &body, fetched),
    )?;
    let (first, second) = match both.0.status {
        StatusCode::CREATED => both,
        _ => (both.1, both.0),
    };
    let notes: UploadedFile = first.json()?;
    let third = web.fetch(member, page, &body, fetched).await?;
    let again = upload(&web, page, query, sent).await?;
    for (answer, file) in [(second, &notes), (third, &notes), (again, &picture)] {
        assert_eq!(answer.refused_as()?, DONE);
        let made = Some(Made::File { file_id: file.id });
        assert_eq!(answer.error()?.made, made);
    }
    let text = web.text(page).await?;
    for file in [&picture, &notes] {
        assert_eq!(text.matches(&file.markdown).count(), 1, "{text}");
    }
    assert_eq!(web.files(page).await?.len(), 2);
    // Another request with the same key is no repetition.
    let other = json!({ "url": "http://example.org/other.txt", "show": true });
    let other = web.fetch(member, page, &other, fetched).await?;
    assert_eq!(other.refused_as()?, (400, ApiErrorCode::BadRequest));
    assert_eq!(web.files(page).await?.len(), 2);
    web.close().await
}

/// The text of the page cannot be read, so nothing can be added to it. The file is there: whoever asked is told, with the
/// line that shows it, and does not send it again. Whoever does so all the same finds it.
#[tokio::test]
async fn a_file_that_cannot_be_shown_is_named_and_stored_once() -> Result<()> {
    let web = Web::new(|_| Reply::ok("text/plain", "notes")).await?;
    let (member, page) = (&web.world.a.member, web.bodies.damaged);
    let before = web.files(page).await?.len();
    let body = json!({ "url": "http://example.org/notes.txt", "show": true });
    let key = ChangeKey::generate();
    let mut named = Vec::new();
    for _ in 0..2 {
        let refused = web.fetch(member, page, &body, key).await?;
        assert_eq!(refused.refused_as()?, (409, ApiErrorCode::PageDamaged));
        let error = refused.error()?;
        let Some(Made::File { file_id }) = error.made else {
            anyhow::bail!("the file is not named: {error:?}");
        };
        let line = format!("[notes.txt](zettel:file/{})", file_id.0);
        assert!(error.message.ends_with(&line), "{}", error.message);
        named.push(file_id);
    }
    assert_eq!(named[0], named[1]);
    assert_eq!(web.files(page).await?.len(), before + 1);
    // The other server was asked once.
    assert_eq!(web.internet.requests().len(), 1);
    web.close().await
}

/// What would be refused whatever the file is, is refused before it is stored.
#[tokio::test]
async fn nothing_is_stored_for_a_page_in_the_trash() -> Result<()> {
    let web = Web::new(|_| Reply::ok("text/plain", "notes")).await?;
    let page = web.pages.trashed;
    let refused = upload(&web, page, "?name=map.png&show=true", ChangeKey::generate()).await?;
    assert_eq!(refused.refused_as()?, (409, ApiErrorCode::PageTrashed));
    let stored = "SELECT id::text FROM files WHERE name = 'map.png'";
    assert!(web.db.texts(stored, &[]).await?.is_empty());
    web.close().await
}
