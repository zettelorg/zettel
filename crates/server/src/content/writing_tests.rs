use anyhow::Result;
use zettel_api::BlockContent;
use zettel_db::body::Projection;
use zettel_test_support::fixtures::paragraph;

use super::*;
use crate::content::testing::Stage;

const MIB: usize = 1 << 20;

/// One line, whatever was there.
struct OneLine;

/// These blocks.
struct Becomes(Vec<Block>);

/// One line, but each time somebody has typed before it is there.
struct TooSlow<'a>(&'a Writing<'a>);

impl Change for Becomes {
    type Note = ();

    fn takes(&self) -> usize {
        0
    }

    async fn make(&self, _: &Arc<Content>, _: &Claim) -> Result<(Wanted, ()), AppError> {
        let blocks = self.0.clone();
        let new_bytes = held(&blocks);
        Ok((Wanted { blocks, new_bytes }, ()))
    }
}

impl Change for TooSlow<'_> {
    type Note = ();

    fn takes(&self) -> usize {
        0
    }

    async fn make(&self, there: &Arc<Content>, claim: &Claim) -> Result<(Wanted, ()), AppError> {
        self.0.append(vec![paragraph("typed")]).await?;
        OneLine.make(there, claim).await
    }
}

impl Change for OneLine {
    type Note = ();

    fn takes(&self) -> usize {
        0
    }

    async fn make(&self, _: &Arc<Content>, _: &Claim) -> Result<(Wanted, ()), AppError> {
        let blocks = vec![paragraph("short")];
        let new_bytes = held(&blocks);
        Ok((Wanted { blocks, new_bytes }, ()))
    }
}

fn two_mib() -> Vec<Block> {
    vec![paragraph(&"many words ".repeat(MIB / 11 / 8)); 16]
}

/// Why versions of the page are kept, but for those that a room keeps from time to time.
async fn causes(stage: &Stage) -> Result<Vec<Option<String>>> {
    let causes = "SELECT cause FROM page_revision WHERE page_id = $1::uuid AND cause <> 'auto'";
    let page = stage.pages.root.0.to_string();
    stage.test_db.texts(causes, &[&page]).await
}

/// Whoever restores a large page while others type gets nowhere, and must not lose the right to write anything.
#[tokio::test]
async fn a_change_that_others_were_faster_than_costs_nothing() -> Result<()> {
    let stage = Stage::new().await?;
    let page = Writing::begin(&stage.state, &stage.scope, stage.pages.root).await?;
    page.append(two_mib()).await?;
    // Enough for one try, and not for two.
    page.room.spend(251 * MIB).unwrap();
    let replaced = page.replace(Expected::Any, &TooSlow(&page)).await;
    assert!(matches!(replaced, Err(AppError::PageBusy)), "{replaced:?}");
    assert_eq!(causes(&stage).await?, []);
    page.replace(Expected::Any, &OneLine).await?;
    assert_eq!(causes(&stage).await?, [Some("before_replace".to_owned())]);

    drop(page);
    stage.close().await
}

/// Nothing shows beforehand that the room will refuse this: the blocks that are stored have something that the document
/// has not.
#[tokio::test]
async fn a_change_that_the_room_refuses_leaves_no_version() -> Result<()> {
    let stage = Stage::new().await?;
    let page = Writing::begin(&stage.state, &stage.scope, stage.pages.root).await?;
    let at = page.append(vec![paragraph("a line")]).await?.into();
    let poll = Block::new(BlockContent::Unsupported {
        name: "poll".into(),
        text: "Which day?".into(),
    });
    let content = PageContent::new(vec![paragraph("a line"), poll.clone()]);
    let stored = Projection {
        at,
        content: content.clone(),
    };
    let body = page.page.body();
    assert!(page.store.store_projection(body, stored).await?);
    let refused = async || {
        let wanted = Becomes(vec![paragraph("another"), poll.clone()]);
        let replaced = page.replace(Expected::Any, &wanted).await;
        assert!(
            matches!(replaced, Err(AppError::BadRequest { .. })),
            "{replaced:?}"
        );
    };
    refused().await;
    assert_eq!(causes(&stage).await?, []);

    let cause = VersionCause::Auto;
    let auto = NewRevision { at, cause, content };
    page.store.capture_revision(body, auto.clone()).await?;
    refused().await;
    let there = page.store.capture_revision(body, auto).await?;
    assert_eq!(there.and_then(|kept| kept.was), Some(cause));

    drop(page);
    stage.close().await
}

/// It may be the way back.
#[test]
fn only_a_change_that_was_certainly_not_made_is_taken_for_none() {
    let lost = DbError::OutcomeUnknown(anyhow::anyhow!("no answer"));
    assert!(!has_changed_nothing::<()>(&Err(lost.into())));
    assert!(!has_changed_nothing(&Ok(Some(()))));
    assert!(has_changed_nothing::<()>(&Ok(None)));
    assert!(has_changed_nothing::<()>(&Err(AppError::PageBusy)));
}

/// Somebody could fill the disk with versions of a large page that each get a short line instead.
#[tokio::test]
async fn what_is_added_and_what_is_kept_counts_before_it_is_stored() -> Result<()> {
    let stage = Stage::new().await?;
    let (state, page) = (&stage.state, stage.pages.root);
    let page = Writing::begin(state, &stage.scope, page).await?;
    let at = page.append(two_mib()).await?;
    // One MiB is left, and some KiB more with every second.
    page.room.spend(253 * MIB).unwrap();
    let added = page.append(two_mib()).await;
    assert!(
        matches!(added, Err(AppError::RateLimited { .. })),
        "{added:?}"
    );
    let replaced = page.replace(Expected::Any, &OneLine).await;
    assert!(
        matches!(replaced, Err(AppError::RateLimited { .. })),
        "{replaced:?}"
    );
    let (now, _) = stored::read(state, &page.page).await?;
    assert_eq!(now.at, at);
    let kept = "SELECT count(*)::text FROM page_revision
                 WHERE page_id = $1::uuid AND cause = 'before_replace'";
    let kept = stage
        .test_db
        .texts(kept, &[&stage.pages.root.0.to_string()])
        .await?;
    assert_eq!(kept, [Some("0".to_owned())]);
    page.append(vec![paragraph("a line")]).await?;

    drop(page);
    stage.close().await
}
