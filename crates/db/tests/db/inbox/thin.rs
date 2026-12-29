//! Thinning old notifications.

use anyhow::Result;
use zettel_db::inbox::{KEPT, KEPT_FOR, KEPT_OF_ONE};
use zettel_test_support::fixtures::PageWorld;

use super::{ids, stored, thread_for, told_by_many};
use crate::support::scope;
use crate::tree::support::Stage;

/// A person keeps the newest [`KEPT`] of a workspace, and none that is older than [`KEPT_FOR`], read or not.
/// What one person has too many of is no reason to take from another, or from the same person in another
/// workspace. Thinning again finds nothing more.
#[tokio::test]
async fn thinning_keeps_the_newest_and_nothing_too_old() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, world, pages) = (&stage.db, &stage.world, &stage.pages);
    let (a, b, both) = (&world.a, &world.b, &world.both);
    let (kept, more) = (usize::try_from(KEPT)?, 7);
    // The owner and whoever is in both workspaces have seven more than a person keeps, and the admin has one.
    for person in [a.owner.id, both.id] {
        told_by_many(&stage, pages.root, person, i32::try_from(KEPT)? + more).await?;
    }
    let new = thread_for("And you: ", &[a.admin.id])?;
    db.create_thread(&stage.member, pages.child, &new).await?;
    // Four in the other workspace, of which the owner there, who made that page, is told as well.
    let elsewhere = PageWorld::create(&stage.test_db, b).await?;
    let member_of_b = scope(db, &b.member, b.id).await?;
    for _ in 0..4 {
        let new = thread_for("There: ", &[both.id])?;
        db.create_thread(&member_of_b, elsewhere.root, &new).await?;
    }
    let (in_a, in_b) = (scope(db, both, a.id).await?, scope(db, both, b.id).await?);
    let before = ids(&stage, &stage.owner).await?;
    let (here, there) = (ids(&stage, &in_a).await?, ids(&stage, &in_b).await?);
    // The owner made `child`, too.
    assert_eq!(before.len(), kept + 8);
    assert_eq!((here.len(), there.len()), (kept + 7, 4));

    // The two newest of the admin and of the owner were written a day longer ago than anybody keeps one,
    // and one of them is read.
    let newest = ids(&stage, &stage.admin).await?;
    db.set_notification_state(&stage.owner, before[0], zettel_api::NotificationState::Read)
        .await?;
    let old =
        "UPDATE notifications SET created_at = now() - make_interval(secs => $3::double precision)
                WHERE id = ANY(ARRAY[$1::uuid, $2::uuid])";
    let (first, second) = (before[0].0.to_string(), newest[0].0.to_string());
    let age = (KEPT_FOR.as_secs() + 24 * 60 * 60).to_string();
    stage.test_db.run(old, &[&first, &second, &age]).await?;

    // Two are too old. Then the owner has seven too many, and whoever is in both has, in one workspace.
    assert_eq!(db.thin_inboxes().await?, 2 + 7 + 7);
    assert_eq!(ids(&stage, &stage.owner).await?, before[1..=kept]);
    assert_eq!(ids(&stage, &in_a).await?, here[..kept]);
    assert_eq!(ids(&stage, &in_b).await?, there, "four in each workspace");
    assert_eq!(ids(&stage, &stage.admin).await?, []);
    assert_eq!(stored(&stage).await?, 2 * i64::from(KEPT) + 4 + 4);
    assert_eq!(db.thin_inboxes().await?, 0);
    stage.close().await
}

/// `docs/limits.md` tells whoever runs a server how much an inbox holds.
#[test]
fn the_docs_have_the_numbers_of_an_inbox() {
    let written = include_str!("../../../../../docs/limits.md");
    let days = KEPT_FOR.as_secs() / (24 * 60 * 60);
    for says in [
        format!("the newest {KEPT} notifications"),
        format!("longer than {days} days"),
        format!("the newest {KEPT_OF_ONE} and never more"),
        format!("at most {KEPT_OF_ONE} of those go"),
    ] {
        assert!(written.contains(&says), "{says}");
    }
}
