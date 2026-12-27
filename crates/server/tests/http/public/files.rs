//! The files of a page, by its link.

use anyhow::{Context as _, Result};
use axum::http::{HeaderName, Method, StatusCode, header};
use zettel_api::{
    ApiErrorCode, FileId, PageId, PublicContent, PublicInline, PublicMark, PublicPage,
};
use zettel_test_support::fixtures::{Bodies, PublicWorld};

use super::{Stage, page};
use crate::support::Answer;
use crate::tenancy::uri;

fn file(on: PageId, file: FileId) -> String {
    format!("{}/files/{}", page(on), file.0)
}

fn said<'a>(answer: &'a Answer, name: &str) -> Option<&'a str> {
    answer.headers.get(name)?.to_str().ok()
}

impl Stage {
    async fn ask(
        &self,
        method: Method,
        rest: &str,
        name: HeaderName,
        value: &str,
    ) -> Result<Answer> {
        let uri = format!("/api/shared/{}{rest}", self.public.secret);
        self.app.call(method, &uri).header(name, value).send().await
    }
}

/// The picture of the text, and the file behind a word.
fn in_the_text(page: &PublicPage) -> Result<(FileId, FileId)> {
    let mut picture = None;
    let mut behind_a_word = None;
    for block in &page.blocks {
        match &block.content {
            PublicContent::Image { file_id, .. } => picture = *file_id,
            PublicContent::Paragraph { text } => {
                for piece in text {
                    if let PublicInline::Text { marks, .. } = piece
                        && let Some(PublicMark::File { file_id }) = marks.first()
                    {
                        behind_a_word = Some(*file_id);
                    }
                }
            }
            _ => {}
        }
    }
    Ok((
        picture.context("no picture")?,
        behind_a_word.context("no file behind a word")?,
    ))
}

#[tokio::test]
async fn a_file_is_given_out_by_the_link_and_only_by_it() -> Result<()> {
    let stage = Stage::new().await?;
    let open = stage.public.open;
    let read: PublicPage = stage.visit("").await?.json()?;
    let (picture, report) = in_the_text(&read)?;
    let named: Vec<_> = read.files.iter().map(|file| file.id).collect();
    assert_eq!(named, [picture, report]);

    // With the headers that a member gets, and those that every address with a secret has.
    let shown = stage
        .visit(&format!("{}?disposition=inline", file(open, picture)))
        .await?;
    assert_eq!(
        (shown.status, &shown.body[..]),
        (StatusCode::OK, PublicWorld::PICTURE)
    );
    let saved = stage
        .visit(&format!("{}?disposition=inline", file(open, report)))
        .await?;
    assert_eq!(saved.status, StatusCode::OK);
    for (answer, media, what) in [
        (
            &shown,
            "image/gif",
            "inline; filename=\"house.gif\"; filename*=UTF-8''house.gif",
        ),
        // Never shown, whatever somebody asks for.
        (
            &saved,
            "application/pdf",
            "attachment; filename=\"plan.pdf\"; filename*=UTF-8''plan.pdf",
        ),
    ] {
        for (name, value) in [
            ("content-type", media),
            ("content-disposition", what),
            (
                "content-security-policy",
                "default-src 'none'; frame-ancestors 'none'; sandbox",
            ),
            ("cross-origin-resource-policy", "same-origin"),
            ("cache-control", "private, no-cache"),
            ("x-content-type-options", "nosniff"),
            ("accept-ranges", "bytes"),
            ("referrer-policy", "no-referrer"),
            ("x-robots-tag", "noindex, nofollow"),
        ] {
            assert_eq!(said(answer, name), Some(value));
        }
    }

    let at = file(open, picture);
    let part = stage
        .ask(Method::GET, &at, header::RANGE, "bytes=1-3")
        .await?;
    assert_eq!(
        (part.status, &part.body[..]),
        (StatusCode::PARTIAL_CONTENT, b"IF8".as_slice())
    );
    let beyond = stage
        .ask(Method::GET, &at, header::RANGE, "bytes=9999-")
        .await?;
    assert_eq!(beyond.status, StatusCode::RANGE_NOT_SATISFIABLE);
    let tag = said(&shown, "etag").context("no tag")?;
    let again = stage
        .ask(Method::GET, &at, header::IF_NONE_MATCH, tag)
        .await?;
    assert_eq!(
        (again.status, again.body.len()),
        (StatusCode::NOT_MODIFIED, 0)
    );
    let head = stage
        .ask(Method::HEAD, &at, header::RANGE, "bytes=1-3")
        .await?;
    assert_eq!((head.status, head.body.len()), (StatusCode::OK, 0));

    // The secret is of no use at the address that members have.
    let members = uri(&stage.world.a, &at);
    let without = stage.app.get(&members).await?;
    assert_eq!(without.refused_as()?, (401, ApiErrorCode::Unauthenticated));

    // Whoever has it in their browser asks whether they may still see it, and is told that they may not.
    let end = "DELETE FROM public_links WHERE page_id = $1::uuid";
    stage.db.run(end, &[&open.0.to_string()]).await?;
    let gone = stage
        .ask(Method::GET, &at, header::IF_NONE_MATCH, tag)
        .await?;
    assert_eq!(gone.refused_as()?, (410, ApiErrorCode::LinkInvalid));
    stage.db.close().await
}

/// Files that are there and are not for visitors: each answers like one that is not.
#[tokio::test]
async fn a_file_that_the_text_does_not_have_is_not_there() -> Result<()> {
    let stage = Stage::new().await?;
    let (a, open, picture) = (&stage.world.a, stage.public.open, stage.public.picture);
    let bodies = Bodies::new(&stage.db, a).await?;
    let text = |content: &'static [u8]| ("text/plain", content);
    let unused = bodies.file(open, "draft.txt", text(b"a draft")).await?;
    let hidden = stage.pages.restricted;
    let secret = bodies.file(hidden, "salaries.txt", text(b"a lot")).await?;
    let nothing = stage.visit(&file(open, FileId::generate())).await?;
    assert_eq!(nothing.refused_as()?, (404, ApiErrorCode::NotFound));
    let is_nothing = async |on: PageId, id: FileId| -> Result<()> {
        let answer = stage.visit(&file(on, id)).await?;
        assert_eq!(
            (answer.status, &answer.body),
            (nothing.status, &nothing.body)
        );
        anyhow::Ok(())
    };
    // Uploaded and never used, on a page that is not shown, and by the address of a page that is.
    is_nothing(open, unused).await?;
    is_nothing(hidden, secret).await?;
    is_nothing(open, secret).await?;
    is_nothing(stage.public.inside, picture).await?;
    assert_eq!(
        stage.visit(&file(open, picture)).await?.status,
        StatusCode::OK
    );
    // Somebody takes the picture out of the text. It is still on the page, for whoever undoes that.
    let settled = "UPDATE page_projection SET blocks = '[]' WHERE page_id = $1::uuid";
    stage.db.run(settled, &[&open.0.to_string()]).await?;
    is_nothing(open, picture).await?;
    stage.db.close().await
}
