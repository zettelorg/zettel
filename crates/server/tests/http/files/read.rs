//! Who gets a file, and which part of it.

use anyhow::{Context as _, Result};
use axum::http::header::{IF_NONE_MATCH, IF_RANGE, RANGE};
use axum::http::{Method, StatusCode};
use zettel_api::{ApiErrorCode, FileId, FileKind, FileList, StoredFile};

use super::support::{PNG, Stage, header};
use crate::support::Answer;

const CHUNK: usize = 256 * 1024;

fn is_refused(answer: &Answer, status: u16, code: ApiErrorCode) -> Result<()> {
    assert_eq!(answer.refused_as()?, (status, code));
    Ok(())
}

#[tokio::test]
async fn a_page_lists_its_files_oldest_first() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.extended;
    let picture = stage.upload(page, "fish.png", PNG).await?;
    assert_eq!((picture.kind, picture.size_bytes), (FileKind::Image, 18));
    let listed = stage.get(&stage.world.a.guest, page, "").await?;
    let listed: Vec<StoredFile> = listed.json::<FileList>()?.items;
    let report = listed.first().context("the file of the fixtures")?;
    assert_eq!(
        (report.id, report.kind),
        (stage.bodies.file, FileKind::Document)
    );
    assert_eq!(listed.get(1), Some(&picture));
    let none = stage
        .get(&stage.world.a.member, stage.pages.root, "")
        .await?;
    assert!(none.json::<FileList>()?.items.is_empty());
    stage.db.close().await
}

/// An id is worth nothing. Whoever knows one has to be able to read its page, and to know which that is.
#[tokio::test]
async fn a_file_is_given_to_those_who_can_read_its_page_now() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, pages) = (&stage.world.a, &stage.pages);
    let diary = stage.upload(pages.diary, "private.png", PNG).await?.id;
    let nobody = FileId::generate();
    let not_found = ApiErrorCode::NotFound;
    let mut answers = Vec::new();
    for (who, page, file) in [
        // Cannot open the page.
        (&a.owner, pages.diary, diary),
        (&a.guest, pages.diary, diary),
        // Claims that it is on a page that they can open.
        (&a.owner, pages.root, diary),
        (&a.guest, pages.extended, diary),
        // Can open both pages, and asks the wrong one.
        (&a.member, pages.root, diary),
        // There is no such file at all.
        (&a.owner, pages.root, nobody),
    ] {
        let answer = stage.get(who, page, &format!("/{}", file.0)).await?;
        is_refused(&answer, 404, not_found)?;
        answers.push((page == pages.diary, answer.body));
    }
    // One that exists elsewhere is refused in the same words as one that does not.
    answers.sort();
    answers.dedup();
    assert_eq!(answers.len(), 2, "{answers:?}");

    let (extended, report) = (pages.extended, format!("/{}", stage.bodies.file.0));
    let got = stage.get(&a.guest, extended, &report).await?;
    assert_eq!(got.body, stage.bodies.file_content);
    let tag = header(&got, "etag").context("no tag")?.to_owned();
    let revoke = "DELETE FROM access_grants WHERE access_list_id = $1::uuid";
    stage
        .db
        .run(revoke, &[&pages.extended_list.0.to_string()])
        .await?;
    // Also if they have it already.
    let again = stage.call(&a.guest, Method::GET, extended, &report);
    is_refused(
        &again.header(IF_NONE_MATCH, tag).send().await?,
        404,
        not_found,
    )?;
    let uri = format!(
        "/api/workspaces/{}/pages/{}/files{report}",
        a.id.0, extended.0
    );
    let signed_out = stage.app.get(&uri);
    is_refused(&signed_out.await?, 401, ApiErrorCode::Unauthenticated)?;
    stage.db.close().await
}

#[tokio::test]
async fn whoever_has_a_file_already_gets_nothing_but_the_word() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.root;
    let file = (page, stage.upload(page, "a.png", PNG).await?.id);
    let other = (page, stage.upload(page, "b.png", PNG).await?.id);
    let first = stage.download(file, "?disposition=inline", &[]).await?;
    let tag = header(&first, "etag").context("no tag")?.to_owned();
    // Nothing says that the two are the same.
    let second = stage.download(other, "", &[]).await?;
    assert_ne!(header(&second, "etag"), Some(&*tag));
    let hash = "SELECT encode(sha256, 'hex') FROM blobs WHERE media_type = 'image/png'";
    let hash = stage
        .db
        .texts(hash, &[])
        .await?
        .remove(0)
        .context("a hash")?;
    let sent = format!("{first:?}").to_lowercase();
    assert!(!sent.contains(hash.get(..16).context("a hash")?), "{sent}");

    // The name of a version comes before any range.
    for headers in [
        vec![(IF_NONE_MATCH, &*tag)],
        vec![(IF_NONE_MATCH, &*tag), (RANGE, "bytes=0-1")],
    ] {
        let same = stage
            .download(file, "?disposition=inline", &headers)
            .await?;
        assert_eq!(
            (same.status, same.body.len()),
            (StatusCode::NOT_MODIFIED, 0)
        );
        for name in [
            "etag",
            "content-security-policy",
            "cache-control",
            "content-disposition",
        ] {
            assert_eq!(header(&same, name), header(&first, name), "{name}");
        }
    }
    let changed = stage.download(other, "", &[(IF_NONE_MATCH, &tag)]).await?;
    assert_eq!(changed.status, StatusCode::OK);
    stage.db.close().await
}

#[tokio::test]
async fn a_part_of_a_file_is_that_part() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.root;
    let content: Vec<u8> = (0_u32..)
        .flat_map(u32::to_le_bytes)
        .take(2 * CHUNK + 9)
        .collect();
    let file = (page, stage.upload(page, "a.bin", &content).await?.id);
    let size = content.len();
    for (range, start, end) in [
        ("bytes=0-0".to_owned(), 0, 1),
        ("bytes=0-".to_owned(), 0, size),
        (
            format!("bytes={}-{}", CHUNK - 1, CHUNK),
            CHUNK - 1,
            CHUNK + 1,
        ),
        (format!("bytes={CHUNK}-"), CHUNK, size),
        (format!("bytes=5-{}", 2 * CHUNK + 3), 5, 2 * CHUNK + 4),
        ("bytes=-9".to_owned(), size - 9, size),
        (format!("bytes={}-99999999", size - 1), size - 1, size),
    ] {
        let part = stage.download(file, "", &[(RANGE, &range)]).await?;
        assert_eq!(part.status, StatusCode::PARTIAL_CONTENT, "{range}");
        assert!(content.get(start..end) == Some(&part.body[..]), "{range}");
        let expected = format!("bytes {start}-{}/{size}", end - 1);
        assert_eq!(header(&part, "content-range"), Some(&*expected));
        assert_eq!(
            header(&part, "content-length"),
            Some(&*(end - start).to_string())
        );
        // As strict as the whole.
        assert!(
            header(&part, "content-security-policy")
                .context("none")?
                .contains("sandbox")
        );
    }
    let tag = format!("\"{}\"", file.1.0);
    for headers in [
        vec![(RANGE, "bytes=0-1,5-6")],
        vec![(RANGE, "bytes=9-1")],
        vec![(RANGE, "bytes=0-1"), (IF_RANGE, "\"old\"")],
    ] {
        let whole = stage.download(file, "", &headers).await?;
        assert_eq!((whole.status, whole.body.len()), (StatusCode::OK, size));
        assert_eq!(header(&whole, "content-range"), None);
    }
    let part = stage
        .download(file, "", &[(RANGE, "bytes=0-1"), (IF_RANGE, &tag)])
        .await?;
    assert_eq!(part.status, StatusCode::PARTIAL_CONTENT);
    let nothing = stage
        .download(file, "", &[(RANGE, &format!("bytes={size}-"))])
        .await?;
    assert_eq!(
        (nothing.status, nothing.body.len()),
        (StatusCode::RANGE_NOT_SATISFIABLE, 0)
    );
    assert_eq!(
        header(&nothing, "content-range"),
        Some(&*format!("bytes */{size}"))
    );
    stage.db.close().await
}

#[tokio::test]
async fn asking_for_the_headers_alone_is_about_the_whole_file() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.root;
    let file = stage.upload(page, "a.png", PNG).await?.id;
    let head = stage.call(
        &stage.world.a.member,
        Method::HEAD,
        page,
        &format!("/{}", file.0),
    );
    let head = head.header(RANGE, "bytes=0-1").send().await?;
    assert_eq!((head.status, head.body.len()), (StatusCode::OK, 0));
    assert_eq!(header(&head, "content-length"), Some("18"));
    stage.db.close().await
}

/// A page in the trash can be read, and so can its files.
#[tokio::test]
async fn the_files_of_a_page_in_the_trash_can_be_read_and_not_added_to() -> Result<()> {
    let stage = Stage::new().await?;
    let (page, member) = (stage.pages.extended, &stage.world.a.member);
    let trash = format!(
        "/api/workspaces/{}/pages/{}/trash",
        stage.world.a.id.0, page.0
    );
    let trashed = stage
        .app
        .call(Method::POST, &trash)
        .cookie(member)
        .send()
        .await?;
    assert!(trashed.status.is_success(), "{trashed:?}");
    let report = stage.download((page, stage.bodies.file), "", &[]).await?;
    assert_eq!(report.body, stage.bodies.file_content);
    let call = stage.call(member, Method::POST, page, "?name=a.txt");
    is_refused(
        &call.bytes("x").send().await?,
        409,
        ApiErrorCode::PageTrashed,
    )?;
    stage.db.close().await
}
