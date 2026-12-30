//! What a program says in one request, and what the answer tells it: where a text went, how often a piece was changed,
//! and the way back.

use anyhow::{Context as _, Result, ensure};
use axum::http::Method;
use serde_json::{Value, json};
use zettel_api::{
    ApiErrorCode, CreatedPage, ExchangedPiece, MarkdownVersion, PageId, RestoredVersion,
    WrittenBody, WrittenMarkdown,
};
use zettel_test_support::fixtures::paragraph;

use super::support::{Stage, append, refused, replace};
use crate::tenancy::{send, uri};

impl Stage {
    async fn written(&self, page: PageId, body: Value) -> Result<WrittenMarkdown> {
        self.write(page, body).await?.json()
    }

    async fn text(&self, page: PageId) -> Result<String> {
        Ok(self.markdown(page).await?.markdown)
    }

    /// A page of its own, with this text.
    async fn page_with(&self, title: &str, markdown: &str) -> Result<PageId> {
        let new = json!({ "space_id": self.pages.team.id, "title": title, "markdown": markdown });
        let at = uri(&self.world.a, "/pages");
        let made = send(&self.app, self.member(), Method::POST, &at, new).await?;
        Ok(made.json::<CreatedPage>()?.node.id)
    }

    async fn undo(&self, page: PageId, written: &WrittenMarkdown) -> Result<()> {
        let version = written.undo_version_id.context("there is no way back")?;
        let rest = format!("/versions/{}/restore", version.0);
        let restored = self.ask(self.member(), Method::POST, (page, &rest), Value::Null);
        restored.await?.json::<RestoredVersion>()?;
        Ok(())
    }
}

/// Assistants write the title at the top of the text as well, and a page shows it already.
#[tokio::test]
async fn a_new_page_does_not_say_its_title_twice() -> Result<()> {
    let stage = Stage::new().await?;
    for (markdown, text) in [
        ("# Soup\n\nBeets\n", "Beets\n"),
        ("# Soup\n", ""),
        // Another heading is a text of its own.
        ("# Soups\n\nBeets\n", "# Soups\n\nBeets\n"),
        ("Beets\n\n# Soup\n", "Beets\n\n# Soup\n"),
    ] {
        let page = stage.page_with("Soup", markdown).await?;
        assert_eq!(stage.text(page).await?, text, "{markdown}");
    }
    stage.close().await
}

#[tokio::test]
async fn a_text_goes_under_the_heading_that_is_named() -> Result<()> {
    let stage = Stage::new().await?;
    // A heading can name another page, which is called what the reader reads there.
    let link = format!("## Ask in [Budget](zettel:page/{})", stage.pages.child.0);
    let text = format!("# Shop\n\n- Milk\n\n{link}\n\nWhen?\n\n# Home\n\nPaint\n");
    let page = stage.page_with("Lists", &text).await?;
    let under = |heading: &str, markdown: &str| json!({ "mode": "append", "heading": heading, "markdown": markdown });
    let added = stage.written(page, under("Ask in Budget", "Now")).await?;
    assert_eq!((added.undo_version_id, added.pieces), (None, vec![]));
    stage.written(page, under("# Home", "Doors")).await?;
    let blocks = json!({ "mode": "append", "heading": "Home", "blocks": [paragraph("Windows")] });
    let added = stage.write_blocks(page, blocks).await?;
    assert_eq!(added.json::<WrittenBody>()?.undo_version_id, None);
    let expected = format!(
        "# Shop\n\n- Milk\n\n{link}\n\nWhen?\n\nNow\n\n# Home\n\nPaint\n\nDoors\n\nWindows\n"
    );
    assert_eq!(stage.text(page).await?, expected);

    // Only `append` puts a text under a heading, so nobody has to say it.
    let bare = json!({ "heading": "Home", "markdown": "Roof" });
    stage.written(page, bare).await?;
    let expected = format!("{expected}\nRoof\n");
    assert_eq!(stage.text(page).await?, expected);

    // It goes nowhere if the page is not the one that was read any more, and there if it is.
    let read = stage.markdown(page).await?.version;
    let mut late = under("Shop", "Tea");
    late["expected"] = json!(read);
    let added = stage.written(page, late.clone()).await?;
    let expected = expected.replacen("When?\n\nNow", "When?\n\nNow\n\nTea", 1);
    assert_eq!(stage.text(page).await?, expected);
    assert_ne!(added.version.body(), read.body());
    let refusal = stage.write(page, late).await?;
    refused(&refusal, ApiErrorCode::BodyChanged, "read it again")?;
    assert_eq!(stage.text(page).await?, expected);

    // Whoever gets it wrong is told what there is.
    let nowhere = stage.write(page, under("Garden", "Roses")).await?;
    refused(&nowhere, ApiErrorCode::BadRequest, "# Home")?;
    assert_eq!(nowhere.error()?.field.as_deref(), Some("heading"));
    assert_eq!(stage.text(page).await?, expected);
    stage.close().await
}

#[tokio::test]
async fn a_piece_is_changed_wherever_it_is_and_the_answer_counts() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage
        .page_with("Names", "Anna, Anna and Bob\n\nAnna\n")
        .await?;
    let pieces = json!([
        { "old": "Anna", "new": "**Ana**", "all": true },
        { "old": "Bob", "new": "Rob" },
    ]);
    // `pieces` say by themselves what to do.
    let written = stage.written(page, json!({ "pieces": pieces })).await?;
    let counts = [3, 1].map(|changed| ExchangedPiece { changed, alike: 0 });
    assert_eq!(written.pieces, counts);
    let now = "**Ana**, **Ana** and Rob\n\n**Ana**\n";
    assert_eq!(stage.text(page).await?, now);
    stage.undo(page, &written).await?;
    assert_eq!(stage.text(page).await?, "Anna, Anna and Bob\n\nAnna\n");

    // What it is refused for says how to do it right, and where to look.
    for (piece, words) in [
        (json!({ "old": "Anna", "new": "" }), "occurs 3 times"),
        (json!({ "old": "Anna", "new": "Ana" }), "say `all`"),
        (json!({ "old": "and Rob", "new": "" }), "Anna, Anna and Bob"),
    ] {
        let answer = stage.write(page, json!({ "pieces": [piece] })).await?;
        refused(&answer, ApiErrorCode::BadRequest, words)?;
        assert_eq!(answer.error()?.field.as_deref(), Some("pieces"));
    }
    // Whoever takes back what they have added is not told to take away what was there before.
    let taken = json!({ "pieces": [{ "old": "Anna", "new": "" }] });
    let taken = stage.write(page, taken).await?.error()?.message;
    ensure!(!taken.contains("say `all`"), "{taken}");
    ensure!(taken.contains("write more of what is around it"), "{taken}");
    stage.close().await
}

/// Whoever says nothing about what they have read can write all the same. What was there is kept, and the version that
/// comes back does not let them take away more that they do not know.
#[tokio::test]
async fn without_a_version_nothing_is_lost_and_nothing_is_taken_for_read() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    let before = stage.text(page).await?;
    let blind = json!({ "mode": "replace", "markdown": "Mine" });
    let replaced = stage.written(page, blind).await?;
    assert_eq!(stage.text(page).await?, "Mine\n");
    let exchanged = json!({ "pieces": [{ "old": "Mine", "new": "Ours" }] });
    let exchanged = stage.written(page, exchanged).await?;
    let of = |version: MarkdownVersion| json!(version);
    for version in [replaced.version, exchanged.version] {
        let again = stage.write(page, replace("x", of(version))).await?;
        refused(&again, ApiErrorCode::BodyChanged, "leave `expected` out")?;
    }
    // It does for a piece, and for a text that is added.
    let piece = json!([{ "old": "Ours", "new": "All ours" }]);
    let piece = json!({ "pieces": piece, "expected": exchanged.version });
    let next = stage.written(page, piece).await?;
    let mut more = append("More");
    more["expected"] = of(next.version);
    stage.written(page, more.clone()).await?;
    assert_eq!(stage.text(page).await?, "All ours\n\nMore\n");
    // Not once more: the page is another version now.
    let late = stage.write(page, more).await?;
    refused(&late, ApiErrorCode::BodyChanged, "read it again")?;

    stage.undo(page, &replaced).await?;
    assert_eq!(stage.text(page).await?, before);
    stage.close().await
}

#[tokio::test]
async fn whoever_has_read_the_page_can_go_on_from_the_answer() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.child;
    let read = stage.markdown(page).await?;
    let first = stage.written(page, replace("One", json!(read.version)));
    let first = first.await?;
    let second = stage.written(page, replace("Two", json!(first.version)));
    let second = second.await?;
    ensure!(first.undo_version_id != second.undo_version_id);
    // The same text again: nothing was replaced.
    let same = stage.written(page, replace("Two", json!(second.version)));
    assert_eq!(same.await?.undo_version_id, None);
    stage.undo(page, &second).await?;
    assert_eq!(stage.text(page).await?, "One\n");
    let body = stage.blocks(page).await?;
    let all = json!({ "mode": "replace", "blocks": [], "expected": body.version });
    let emptied: WrittenBody = stage.write_blocks(page, all).await?.json()?;
    ensure!(emptied.undo_version_id.is_some(), "{emptied:?}");
    assert_eq!(emptied.version, stage.blocks(page).await?.version);
    stage.close().await
}
