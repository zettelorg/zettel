//! Files that their page shows from the start. The file and the edit of the page are two commits, so these tests are about
//! what is there when only the first of them was made.

use anyhow::{Context as _, Result};
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use zettel_api::{
    ActivityOutcome, ApiErrorCode, ChangeKey, Made, PageId, TokenActivityPage, TokenScope,
    UploadedFile,
};
use zettel_fetch_mock::Reply;
use zettel_test_support::until_some;

use super::support::PNG;
use super::web::{Web, held};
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
    // Both at once. The second waits for the file of the first, or comes when that is there.
    let (first, second) = tokio::try_join!(
        web.fetch(member, page, &body, fetched),
        web.fetch(member, page, &body, fetched),
    )?;
    let (made, done): (Vec<_>, Vec<_>) = [first, second]
        .into_iter()
        .partition(|answer| answer.status == StatusCode::CREATED);
    let made = made.iter().map(Answer::json::<UploadedFile>);
    let made = made.collect::<Result<Vec<_>>>()?;
    let notes = made.first().context("neither has the file")?;
    assert!(made.iter().all(|file| file == notes), "{made:?}");
    let mut answers: Vec<_> = done.into_iter().map(|answer| (answer, notes)).collect();
    answers.push((web.fetch(member, page, &body, fetched).await?, notes));
    answers.push((upload(&web, page, query, sent).await?, &picture));
    for (answer, file) in answers {
        assert_eq!(answer.refused_as()?, DONE);
        let made = Some(Made::File { file_id: file.id });
        assert_eq!(answer.error()?.made, made);
    }
    let text = web.text(page).await?;
    for file in [&picture, notes] {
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

/// Two requests with a name each have asked for one fetch, and its file could not be shown. Whichever of them asks again gets
/// the edit alone.
#[tokio::test]
async fn whoever_joined_a_fetch_that_was_not_shown_has_only_that_done() -> Result<()> {
    let (goes_on, reply) = held();
    let web = Web::new(reply).await?;
    let (member, page) = (&web.world.a.member, web.bodies.damaged);
    let before = web.files(page).await?.len();
    let body = json!({ "url": "http://example.org/notes.txt", "show": true });
    let (first, joined) = (ChangeKey::generate(), ChangeKey::generate());
    web.give_up(page, &body, first).await?;
    let let_go = async {
        web.until_waiting(1).await?;
        goes_on.add_permits(1);
        anyhow::Ok(())
    };
    let (refused, ()) = tokio::try_join!(web.fetch(member, page, &body, joined), let_go)?;
    assert_eq!(refused.refused_as()?, (409, ApiErrorCode::PageDamaged));
    let made = refused.error()?.made;

    let recover = web.address(page, "body/recover");
    let recover = web.app.call(Method::POST, &recover).cookie(member);
    let recover = recover.json(json!({ "from": null }).to_string());
    recover.send().await?.json::<Value>()?;
    let file = web.fetch(member, page, &body, joined).await?;
    assert_eq!(file.status, StatusCode::CREATED, "{file:?}");
    let file: UploadedFile = file.json()?;
    assert_eq!(made, Some(Made::File { file_id: file.id }));
    for key in [joined, first] {
        let again = web.fetch(member, page, &body, key).await?;
        assert_eq!(again.refused_as()?, DONE);
        assert_eq!(again.error()?.made, made);
    }
    assert_eq!(web.internet.requests().len(), 1);
    assert_eq!(web.files(page).await?.len(), before + 1);
    let text = web.text(page).await?;
    assert_eq!(text.matches(&file.markdown).count(), 1, "{text}");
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

/// The file is on the page, so whoever made the token of a program reads that it was put there, although the page could not
/// show it.
#[tokio::test]
async fn a_file_that_was_stored_is_said_to_be_there_in_the_list_of_what_programs_did() -> Result<()>
{
    let web = Web::new(|_| Reply::ok("text/plain", "notes")).await?;
    let (a, page) = (&web.world.a, web.bodies.damaged);
    let token = a.api_token(&web.db, &a.member, TokenScope::Write).await?;
    let bearer = format!("Bearer {token}");
    web.db.run("DELETE FROM token_activity", &[]).await?;
    let body = json!({ "url": "http://example.org/notes.txt", "show": true }).to_string();
    let sent = web.app.call(
        Method::POST,
        &web.address(page, "files?name=map.png&show=true"),
    );
    let fetched = web
        .app
        .call(Method::POST, &web.address(page, "files/fetch"));
    let file = json!({ "content": "aGk=", "name": "a.txt" });
    let text = json!({ "mode": "append", "files": [file] }).to_string();
    let written = web.app.call(Method::PUT, &web.address(page, "markdown"));
    for call in [sent.bytes(PNG), fetched.json(body), written.json(text)] {
        let refused = call.header(header::AUTHORIZATION, &bearer).send().await?;
        assert_eq!(refused.refused_as()?, (409, ApiErrorCode::PageDamaged));
        assert!(refused.error()?.made.is_some());
    }
    let lines = format!("/api/workspaces/{}/token-activity", a.id.0);
    // The refusal may be written first, and does not stay.
    let lines = until_some("all lines say that it was done", async || {
        let lines = web.app.call(Method::GET, &lines).cookie(&a.member);
        let lines: TokenActivityPage = lines.send().await?.json()?;
        let lines = lines.entries;
        let is_done = lines.iter().all(|it| it.outcome == ActivityOutcome::Done);
        Ok((lines.len() == 3 && is_done).then_some(lines))
    })
    .await?;
    let named = Some(page.0.to_string());
    for line in lines {
        assert_eq!(line.subject, named);
    }
    web.close().await
}
