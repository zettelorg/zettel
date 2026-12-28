//! What was found, its picture, and when both go. How a preview goes with its link, and what a copy has, is tested
//! with a server that reads the text of pages: `crates/server/tests/http/previews/life.rs`.

use zettel_api::{ApiErrorCode, FileId, LinkPreviewContent, LinkPreviewState, PreviewDescription};
use zettel_db::files::ByteRange;

use super::*;
use crate::support::{eventually, refused_as};

const LINK: &str = "https://example.org/a";

fn picture_of(preview: &LinkPreview) -> FileId {
    let shown = preview.shown.as_ref().and_then(|shown| shown.picture);
    shown.unwrap()
}

impl Stage {
    async fn pictures(&self) -> Result<i64> {
        self.number("SELECT count(*) FROM blobs WHERE state = 'picture'")
            .await
    }

    /// What is written down about the room that is taken, less what all blobs take.
    async fn off_by(&self) -> Result<i64> {
        self.number(
            "SELECT coalesce((SELECT sum(charged_bytes) FROM workspace_storage), 0)::bigint
                    - coalesce((SELECT sum(charged_bytes) FROM blobs), 0)::bigint",
        )
        .await
    }
}

#[tokio::test]
async fn what_was_found_is_shown_with_its_picture() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.extended;
    let preview = stage.fetched(page, LINK, "A title").await?;
    assert_eq!(preview.state, LinkPreviewState::Ready);
    let picture = picture_of(&preview);
    let LinkPreviewContent {
        title,
        description,
        host,
        ..
    } = preview.shown.unwrap();
    let title = title.as_ref().map(PreviewTitle::as_str);
    assert_eq!(
        (title, description, host.as_str()),
        (Some("A title"), None, "example.org")
    );

    // Whoever reads the page gets it like a file, by this page alone, and it is in no list of files.
    let reader = stage
        .db
        .page_access(&stage.guest, page, AccessLevel::View)
        .await?;
    let file = stage.db.file_on_page(&reader, picture).await?;
    assert_eq!(
        (file.media.mime(), file.size),
        ("image/png", PICTURE.len() as u64)
    );
    let range = ByteRange {
        start: 0,
        end: file.size,
    };
    let bytes: Vec<Bytes> =
        futures_util::TryStreamExt::try_collect(file.blob.store().read(&file.blob, range)).await?;
    assert_eq!(bytes.concat(), PICTURE);
    assert_eq!(stage.db.page_files(&reader, None).await?.files.len(), 0);
    stage.db.is_still_readable(&reader, picture).await?;
    let other = stage
        .db
        .page_access(&stage.member, stage.pages.root, AccessLevel::View)
        .await?;
    let refused = stage.db.file_on_page(&other, picture).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::NotFound));
    // Nor can it be put on a page as a file.
    let copied = stage
        .db
        .copy_files(&reader, &[picture], stage.pages.root)
        .await;
    assert!(copied.is_err());
    assert_eq!(stage.off_by().await?, 0);
    stage.close().await
}

#[tokio::test]
async fn a_picture_goes_with_the_next_one_and_with_the_page() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    let first = picture_of(&stage.fetched(page, LINK, "First").await?);
    let second = picture_of(&stage.fetched(page, LINK, "Second").await?);
    assert_ne!(first, second);
    assert_eq!((stage.pictures().await?, stage.off_by().await?), (1, 0));
    // What did not work leaves the one before.
    stage.ask(&stage.member, page, LINK).await?;
    stage.fail(&stage.claim().await?).await?;
    let seen = stage.seen(&stage.member, page).await?.remove(0);
    assert_eq!(
        (seen.state, picture_of(&seen)),
        (LinkPreviewState::Failed, second)
    );

    let scope = &stage.owner;
    stage.db.trash_page(scope, page).await?;
    stage.db.delete_page(scope, page).await?;
    stage.db.clean_up_dropped().await;
    assert_eq!((stage.pictures().await?, stage.off_by().await?), (0, 0));
    let chunks = "SELECT count(*) FROM blob_chunks";
    assert_eq!(stage.number(chunks).await?, 0);
    stage.close().await
}

/// The longest text of each kind that the types make is stored, and the table takes not one letter more.
#[tokio::test]
async fn the_table_takes_texts_as_long_as_the_types_make_them() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.root;
    stage.ask(&stage.member, page, LINK).await?;
    let job = stage.claim().await?;
    let long = "é".repeat(1000);
    // The longest name that an address can have.
    let host = format!("{}.example", "a".repeat(PreviewHost::MAX_CHARS - 8));
    let host = PreviewHost::of(&host).context("no host")?;
    let title = PreviewTitle::of(&long).context("no title")?;
    let description = PreviewDescription::of(&long).context("no description")?;
    let lengths = [host.as_str(), title.as_str(), description.as_str()];
    assert_eq!(
        lengths.map(|text| text.chars().count()),
        [
            PreviewHost::MAX_CHARS,
            PreviewTitle::MAX_CHARS,
            PreviewDescription::MAX_CHARS
        ]
    );
    let found = FoundPreview {
        host: &host,
        title: Some(&title),
        description: Some(&description),
        picture: None,
    };
    let outcome = PreviewOutcome::Found(found);
    stage
        .db
        .finish_preview(&job, outcome, PreviewCost::default())
        .await?;
    let seen = stage.seen(&stage.member, page).await?.remove(0);
    let shown = seen.shown.context("nothing is shown")?;
    assert_eq!(
        (shown.host, shown.title, shown.description),
        (host, Some(title), Some(description))
    );
    for longer in [
        "UPDATE link_previews SET host = host || 'x'",
        // Nor a host that is none: what a page calls itself, a name in capital letters, one with a path.
        "UPDATE link_previews SET host = 'The Example'",
        "UPDATE link_previews SET host = 'Example.org'",
        "UPDATE link_previews SET host = 'example.org/login'",
        "UPDATE link_previews SET title = title || 'x'",
        "UPDATE link_previews SET description = description || 'x'",
    ] {
        let refused = stage.test_db.run(longer, &[]).await;
        assert!(refused.is_err(), "{longer}");
    }
    stage.close().await
}

/// A text that was stored when the rule for such texts took more than it does now is shown as the rule of today
/// leaves it. It does not fail the list of its page.
#[tokio::test]
async fn a_stored_text_is_cleaned_again_when_it_is_read() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.root;
    stage.fetched(page, LINK, "A title").await?;
    stage
        .fetched(page, "https://example.org/b", "Another")
        .await?;
    // A zero width space, a mark of direction, a tag character and a line break: what `of` takes out today.
    let older = "UPDATE link_previews
                    SET title = 'A' || chr(8203) || ' title' || chr(8238) || chr(917601) || chr(10) || 'of old',
                        description = chr(8203) || chr(8238)
                  WHERE href = $1";
    assert_eq!(stage.test_db.run(older, &[LINK]).await?, 1);
    let of_link = |seen: Vec<LinkPreview>| seen.into_iter().find(|it| it.href.as_str() == LINK);
    let seen = stage.seen(&stage.member, page).await?;
    assert_eq!(seen.len(), 2);
    let shown = of_link(seen).and_then(|it| it.shown);
    let shown = shown.context("nothing is shown")?;
    assert_eq!(
        (
            shown.title.as_ref().map(PreviewTitle::as_str),
            shown.description,
            shown.host.as_str()
        ),
        (Some("A title of old"), None, "example.org")
    );
    // A host that the table takes and that is none by the rule of the type: the preview is there, with nothing to
    // show.
    let no_host = "UPDATE link_previews SET host = '...' WHERE href = $1";
    stage.test_db.run(no_host, &[LINK]).await?;
    let seen = stage.seen(&stage.member, page).await?;
    assert_eq!(seen.len(), 2);
    let preview = of_link(seen).context("it is not there")?;
    assert_eq!(
        (preview.state, preview.shown),
        (LinkPreviewState::Ready, None)
    );
    stage.close().await
}

/// The picture that comes is dropped like any upload that breaks off.
#[tokio::test]
async fn a_picture_that_is_not_kept_leaves_nothing() -> Result<()> {
    let stage = Stage::new().await?;
    stage.ask(&stage.member, stage.pages.root, LINK).await?;
    let job = stage.claim().await?;
    drop(stage.picture(&job, PICTURE).await?);
    eventually(async || Ok(stage.number("SELECT count(*) FROM blobs").await? == 0)).await?;
    let less = Stored {
        size: 5,
        ..stage.picture(&job, PICTURE).await?.unwrap().1
    };
    let (incoming, _) = stage.picture(&job, PICTURE).await?.unwrap();
    assert!(
        stage
            .finish(&job, "x", Some(&(incoming, less)))
            .await
            .is_err()
    );

    stage
        .test_db
        .run(
            "UPDATE instance_settings SET workspace_quota_bytes = 0",
            &[],
        )
        .await?;
    assert!(
        stage.picture(&job, PICTURE).await?.is_none(),
        "there is no room"
    );
    stage.finish(&job, "Without", None).await?;
    let seen = stage.seen(&stage.member, stage.pages.root).await?.remove(0);
    assert_eq!(seen.shown.unwrap().picture, None);
    stage.close().await
}

#[tokio::test]
async fn an_admin_of_the_server_sees_how_much_and_for_whom() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.root;
    stage.fetched(page, LINK, "One").await?;
    stage.ask(&stage.member, page, LINK).await?;
    stage.fail(&stage.claim().await?).await?;
    stage
        .ask(&stage.owner, page, "https://example.org/secret")
        .await?;
    let session = crate::support::session(&stage.db, &stage.world.instance_admin).await?;
    let admin = session
        .and_then(|it| it.instance_admin())
        .context("no admin")?;
    let found = stage.db.preview_use(&admin).await?;
    assert_eq!((found.waiting, found.lines.len()), (1, 1));
    let line = &found.lines[0];
    assert_eq!(line.user_id, stage.world.a.member.id);
    assert_eq!(
        (line.made, line.failed, line.not_allowed, line.kib),
        (1, 1, 1, 2)
    );
    assert!(!serde_json::to_string(&found)?.contains("example.org"));

    let old = "UPDATE link_preview_use SET day = day - 90";
    stage.test_db.run(old, &[]).await?;
    stage.db.clean_up().await;
    assert_eq!(stage.db.preview_use(&admin).await?.lines, []);
    stage.close().await
}
