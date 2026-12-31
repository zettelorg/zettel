use anyhow::Result;
use zettel_api::UserId;
use zettel_test_support::fixtures::paragraph;

use super::*;
use crate::content::testing::Stage;

const MIB: usize = 1 << 20;

/// One line. It says only of the page itself that it takes `more` for that.
struct OneLine {
    more: usize,
}

impl Change for OneLine {
    type Note = ();

    fn takes(&self) -> usize {
        0
    }

    async fn takes_on(&self, _: &Arc<Content>, _: &Claim) -> Result<usize, AppError> {
        Ok(self.more)
    }

    async fn make(
        &self,
        _: &Arc<Content>,
        _: &KnownThreads,
        _: &Claim,
    ) -> Result<(Wanted, ()), AppError> {
        let blocks = vec![paragraph("short")];
        let new_bytes = held(&blocks);
        Ok((Wanted { blocks, new_bytes }, ()))
    }
}

fn long() -> Vec<Block> {
    vec![paragraph(&"many words ".repeat(MIB / 88)); 16]
}

/// The page is larger than expected once somebody has it alone, or the change is, and others have all the memory that there
/// is. Whoever holds that may be waiting for the page: so it is given back at once, and not after a wait for more.
#[tokio::test]
async fn whoever_has_the_page_alone_waits_for_no_memory() -> Result<()> {
    let stage = Stage::new().await?;
    let state = &stage.state;
    let page = Writing::begin(state, &stage.scope, stage.pages.root).await?;
    let enough = Needs {
        page: 40 * MIB,
        ..Needs::default()
    };
    page.append(long()).await?;
    for (needs, change) in [
        (Needs::default(), OneLine { more: 0 }),
        (enough, OneLine { more: MIB }),
    ] {
        let time = TimeAlone::default();
        let stock = page.stock(needs).await?;
        let quiet = page.quiet(stock, &time).await?.unwrap();
        // A waiting claim gets nothing any more, and would end as `page_busy`.
        let all = state.collab().room_for_content().unwrap().all;
        let others = (stage.scope.workspace_id(), UserId::generate());
        let rest = claim(
            state,
            others,
            all - needs.with_some_to_spare().page - 2 * MIB,
        )
        .await?;
        let tried = page.try_alone(&change, quiet, needs.more).await?;
        let Tried::Needs(more) = tried else {
            anyhow::bail!("it had enough");
        };
        assert!(more.page > needs.page || more.more == MIB, "{more:?}");
        // Others have the page again, and the memory is still gone.
        page.append(vec![paragraph("typed")]).await?;
        drop(rest);
    }
    // From too little it comes to enough by itself, whatever was too little.
    let change = OneLine { more: MIB };
    let replaced = page.replace_alone(&change, Needs::default()).await?;
    assert!(replaced.kept.is_some());
    drop(page);
    stage.close().await
}
