//! Looking up many visits at once. That it follows the same rules as everything else is compared in `forest.rs`.

use anyhow::Result;
use zettel_api::{AccessLevel, PageId, TokenScope};
use zettel_db::{PagePlace, Standing, Visit};
use zettel_test_support::fixtures::PageWorld;

use crate::support::{principal, run, token_holder, world};

#[tokio::test]
async fn each_visit_is_answered_in_its_place() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let a = &world.a;
    let mut callers = Vec::new();
    for actor in [&a.owner, &a.member, &a.guest, &a.admin, &world.outsider] {
        callers.push(principal(&db, actor).await?);
    }
    let read = a.api_token(&test_db, &a.member, TokenScope::Read).await?;
    callers.push(token_holder(&db, read).await?);
    let ended = "UPDATE sessions SET expires_at = now() WHERE user_id = $1";
    run(test_db.pool(), ended, &a.admin).await?;
    let [owner, member, guest, admin, outsider, program] = &callers[..] else {
        anyhow::bail!("six of them");
    };
    let may = |level| Standing::May {
        level,
        place: PagePlace::Live,
    };
    let cases = [
        (owner, pages.root, may(AccessLevel::Full)),
        (member, pages.root, may(AccessLevel::Edit)),
        (owner, pages.restricted, Standing::NoPage),
        (admin, pages.root, Standing::SignedOut),
        (guest, pages.root, Standing::NoPage),
        (guest, pages.extended, may(AccessLevel::Comment)),
        (outsider, pages.root, Standing::NoPage),
        (program, pages.root, may(AccessLevel::View)),
        (member, PageId::generate(), Standing::NoPage),
        // Twice the same, in another tab.
        (member, pages.root, may(AccessLevel::Edit)),
        (
            owner,
            pages.trashed,
            Standing::May {
                level: AccessLevel::Full,
                place: PagePlace::InTrash,
            },
        ),
    ];
    let visits: Vec<_> = cases
        .iter()
        .map(|(caller, page, _)| Visit {
            caller,
            page: *page,
        })
        .collect();
    let expected: Vec<_> = cases.iter().map(|(_, _, standing)| *standing).collect();
    assert_eq!(db.standings(a.id, &visits).await?, expected);
    assert_eq!(db.standings(a.id, &[]).await?, []);
    // The same people in another workspace, where most of them are nobody.
    let there = db.standings(world.b.id, &visits).await?;
    let is_page = |standing: &Standing| matches!(standing, Standing::May { .. });
    assert!(!there.iter().any(is_page), "{there:?}");
    test_db.close().await
}
