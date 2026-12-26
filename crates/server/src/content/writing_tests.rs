use anyhow::Result;
use zettel_test_support::fixtures::paragraph;

use super::*;
use crate::content::testing::Stage;

const MIB: usize = 1 << 20;

/// One line, whatever was there.
struct OneLine;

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
