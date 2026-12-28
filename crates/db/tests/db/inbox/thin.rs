//! Thinning old notifications.

use std::time::Duration;

use anyhow::Result;
use zettel_test_support::fixtures::PageWorld;

use super::{ids, stored, thread_for};
use crate::support::scope;
use crate::tree::support::Stage;

const WEEK: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// A person keeps the newest ones of a workspace up to a number, and none that is older than an age, read or
/// not. What one person has too many of is no reason to take from another, or from the same person in
/// another workspace. Thinning again finds nothing more.
#[tokio::test]
async fn thinning_keeps_the_newest_and_nothing_too_old() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, world, pages) = (&stage.db, &stage.world, &stage.pages);
    let (a, b, both) = (&world.a, &world.b, &world.both);
    // Seven for the owner of the first workspace, who made the page, and for whoever is in both.
    for _ in 0..7 {
        let new = thread_for("One more: ", &[both.id])?;
        db.create_thread(&stage.member, pages.root, &new).await?;
    }
    // One for the admin, and four in the other workspace.
    let new = thread_for("And you: ", &[a.admin.id])?;
    db.create_thread(&stage.owner, pages.root, &new).await?;
    let elsewhere = PageWorld::create(&stage.test_db, b).await?;
    let member_of_b = scope(db, &b.member, b.id).await?;
    for _ in 0..4 {
        let new = thread_for("There: ", &[both.id])?;
        db.create_thread(&member_of_b, elsewhere.root, &new).await?;
    }
    let (in_a, in_b) = (scope(db, both, a.id).await?, scope(db, both, b.id).await?);
    let before = ids(&stage, &stage.owner).await?;
    let (here, there) = (ids(&stage, &in_a).await?, ids(&stage, &in_b).await?);
    // The owner of the other workspace made that page.
    assert_eq!(stored(&stage).await?, 7 + 7 + 1 + 4 + 4);

    assert_eq!(db.thin_inboxes().await?, 0, "nothing is old, or much");
    // The two oldest of the owner, of which one is read, were written ten days ago.
    db.set_notification_state(&stage.owner, before[6], zettel_api::NotificationState::Read)
        .await?;
    let old = "UPDATE notifications SET created_at = now() - interval '10 days'
                WHERE id = ANY(ARRAY[$1::uuid, $2::uuid])";
    let oldest = [before[5].0.to_string(), before[6].0.to_string()];
    stage.test_db.run(old, &[&oldest[0], &oldest[1]]).await?;

    // Two are too old, and then nobody has more than five but the one in both, of the first workspace.
    assert_eq!(db.thin_inboxes_to(5, WEEK).await?, 2 + 2);
    assert_eq!(ids(&stage, &stage.owner).await?, before[..5]);
    assert_eq!(ids(&stage, &in_a).await?, here[..5]);
    assert_eq!(
        ids(&stage, &in_b).await?,
        there,
        "four in each workspace are four"
    );
    assert_eq!(ids(&stage, &stage.admin).await?.len(), 1);
    assert_eq!(db.thin_inboxes_to(5, WEEK).await?, 0);

    assert_eq!(db.thin_inboxes_to(3, WEEK).await?, 2 + 2 + 1 + 1);
    assert_eq!(ids(&stage, &stage.owner).await?, before[..3]);
    assert_eq!(ids(&stage, &in_b).await?, there[..3]);
    assert_eq!(db.thin_inboxes_to(3, WEEK).await?, 0);
    stage.close().await
}
