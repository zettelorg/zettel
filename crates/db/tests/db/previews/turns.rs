//! Whose turn it is, and in whose name.

use zettel_api::LinkPreviewState;
use zettel_db::previews::MOST_TRIES;

use super::*;

#[tokio::test]
async fn they_come_in_their_order_but_for_what_the_server_is_busy_with() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.root;
    let first = stage
        .ask(&stage.member, page, "https://example.org/1")
        .await?;
    let second = stage
        .ask(&stage.member, page, "https://example.org/2")
        .await?;
    let third = stage
        .ask(&stage.owner, page, "https://example.org/3")
        .await?;
    let claim = async |busy: BusyWith| {
        let job = stage.db.claim_preview(&busy).await?;
        anyhow::Ok(job.map(|job| job.id()))
    };
    let job = stage.claim().await?;
    assert_eq!(
        (job.id(), job.asked_by()),
        (first.id, stage.member.user_id())
    );
    let previews = vec![first.id];
    let busy = BusyWith {
        previews: previews.clone(),
        ..BusyWith::default()
    };
    assert_eq!(claim(busy).await?, Some(second.id));
    let people = vec![stage.member.user_id()];
    let busy = BusyWith {
        previews: previews.clone(),
        people,
        ..BusyWith::default()
    };
    assert_eq!(claim(busy).await?, Some(third.id));
    let workspaces = vec![stage.world.a.id];
    let busy = BusyWith {
        previews,
        workspaces,
        ..BusyWith::default()
    };
    assert_eq!(claim(busy).await?, None);
    stage.close().await
}

/// As if it had stopped the server each time.
#[tokio::test]
async fn one_that_never_ends_is_given_up() -> Result<()> {
    let stage = Stage::new().await?;
    let page = stage.pages.root;
    stage
        .ask(&stage.member, page, "https://example.org/")
        .await?;
    for _ in 0..MOST_TRIES {
        stage.claim().await?;
    }
    assert!(
        stage
            .db
            .claim_preview(&BusyWith::default())
            .await?
            .is_none()
    );
    let seen = stage.seen(&stage.member, page).await?;
    assert_eq!(seen[0].state, LinkPreviewState::Failed);
    // Whoever asks again begins anew.
    stage
        .ask(&stage.member, page, "https://example.org/")
        .await?;
    // A start that the database ended says nothing about the link: given back, it is no try.
    for _ in 0..3 * MOST_TRIES {
        let job = stage.claim().await?;
        stage.db.give_back_preview(&job).await?;
    }
    let seen = stage.seen(&stage.member, page).await?;
    assert_eq!(seen[0].state, LinkPreviewState::Waiting);
    stage.close().await
}

/// Each of these takes away what the member needs, after they have asked.
const LOST: [(&str, &str); 6] = [
    (
        "signed out for good",
        "UPDATE users SET disabled_at = now() WHERE id = $1::uuid",
    ),
    (
        "has left",
        "DELETE FROM memberships WHERE user_id = $1::uuid",
    ),
    (
        "may only read",
        "UPDATE access_grants SET level = 10 WHERE user_id IS NULL AND group_id IS NULL AND $1::uuid IS NOT NULL",
    ),
    (
        "cannot see it",
        "DELETE FROM access_grants WHERE user_id IS NULL AND group_id IS NULL AND $1::uuid IS NOT NULL",
    ),
    (
        "in the trash",
        "UPDATE pages SET trashed_at = now(), trash_root_id = id, trashed_by = $1::uuid WHERE title = 'Budget'",
    ),
    (
        "account gone",
        "UPDATE link_previews SET asked_by = NULL WHERE asked_by = $1::uuid",
    ),
];

#[tokio::test]
async fn nothing_is_fetched_or_stored_for_somebody_who_may_not_edit_any_more() -> Result<()> {
    for (why, sql) in LOST {
        let stage = Stage::new().await?;
        let page = stage.pages.child;
        // Somebody else, whose access does not change.
        stage
            .fetched(page, "https://example.org/", "Before")
            .await?;
        stage
            .ask(&stage.member, page, "https://example.org/")
            .await?;
        let job = stage.claim().await?;
        assert!(stage.db.may_fetch_preview(&job).await?, "{why}");
        let picture = stage.picture(&job, PICTURE).await?;
        let member = stage.world.a.member.id.0.to_string();
        assert!(stage.test_db.run(sql, &[&member]).await? > 0, "{why}");

        assert!(!stage.db.may_fetch_preview(&job).await?, "{why}");
        assert!(stage.picture(&job, PICTURE).await?.is_none(), "{why}");
        stage.finish(&job, "After", picture.as_ref()).await?;
        let after =
            "SELECT count(*) FROM link_previews WHERE state = 'failed' AND title = 'Before'";
        assert_eq!(stage.number(after).await?, 1, "{why}");
        stage.close().await?;
    }
    Ok(())
}
