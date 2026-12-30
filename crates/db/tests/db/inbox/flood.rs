//! What one writer can do to the inbox of somebody else.

use anyhow::Result;
use zettel_api::{
    AccessLevel, CommentId, GrantChange, Grantee, PageId, SetGrant, ThreadId, UserId,
};
use zettel_db::Scope;
use zettel_db::inbox::{KEPT, KEPT_OF_ONE};

use super::{ids, stored, thread_for, told_by_many};
use crate::tree::support::Stage;

fn grant(user_id: UserId, level: Option<AccessLevel>) -> SetGrant {
    let change = match level {
        Some(level) => GrantChange::Set { level },
        None => GrantChange::Remove,
    };
    SetGrant {
        grantee: Grantee::User { user_id },
        change,
    }
}

/// How many notifications by one writer the inbox of a person holds, seen or not.
async fn of_one(stage: &Stage, person: UserId, writer: UserId) -> Result<i64> {
    let count = "SELECT count(*) FROM notifications WHERE user_id = $1 AND actor_id = $2";
    Ok(sqlx::query_scalar(count)
        .bind(person.0)
        .bind(writer.0)
        .fetch_one(stage.test_db.pool())
        .await?)
}

/// Somebody begins more threads on a page than one writer may have in an inbox, each with a mention of one
/// person, who then holds no more of them than that. Returns what was written.
async fn flood(
    stage: &Stage,
    writer: &Scope,
    page: PageId,
    person: UserId,
) -> Result<Vec<(PageId, ThreadId, CommentId)>> {
    let mut written = Vec::new();
    for _ in 0..KEPT_OF_ONE + 5 {
        let new = thread_for("Look: ", &[person])?;
        let thread = stage.db.create_thread(writer, page, &new).await?;
        written.push((page, thread.id, thread.first.id));
    }
    let held = of_one(stage, person, writer.user_id()).await?;
    assert_eq!(held, i64::from(KEPT_OF_ONE), "at every commit");
    Ok(written)
}

/// **What one writer does can push out no more than [`KEPT_OF_ONE`] notifications of others, and only from an
/// inbox that is full.** Three people have a full inbox of what many others told them. Somebody floods each
/// of them with mentions, the hourly thinning runs, and the writers delete what they wrote: a guest who may
/// comment on one page against the owner, a full member against the admin, and the member against the guest
/// on a page that is closed to the guest again before the thinning, so that the guest never sees a row of it.
/// Each of the three has all the others' notifications left but those that the writer's share took.
#[tokio::test]
async fn one_writer_pushes_out_no_more_than_their_share_of_a_full_inbox() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a, pages) = (&stage.db, &stage.world.a, &stage.pages);
    let (owner, admin, guest) = (a.owner.id, a.admin.id, a.guest.id);
    let full = usize::try_from(KEPT)?;
    for person in [owner, admin, guest] {
        told_by_many(&stage, pages.extended, person, i32::try_from(KEPT)?).await?;
    }
    let victims = [&stage.owner, &stage.admin, &stage.guest];
    for reader in victims {
        assert_eq!(ids(&stage, reader).await?.len(), full);
    }

    // The owner made `extended`, and is mentioned there. Nobody else reads `shared` or `restricted`.
    let by_guest = flood(&stage, &stage.guest, pages.extended, owner).await?;
    let mut by_member = flood(&stage, &stage.member, pages.shared, admin).await?;
    let closed = pages.restricted;
    db.set_page_grant(&stage.member, closed, grant(guest, Some(AccessLevel::View)))
        .await?;
    by_member.extend(flood(&stage, &stage.member, closed, guest).await?);
    db.set_page_grant(&stage.member, closed, grant(guest, None))
        .await?;
    assert_eq!(ids(&stage, &stage.guest).await?.len(), full, "none is seen");

    let share = u64::from(KEPT_OF_ONE);
    assert_eq!(db.thin_inboxes().await?, 3 * share);
    assert_eq!(db.thin_inboxes().await?, 0);
    for at in by_guest {
        let _ = db.delete_comment(&stage.guest, at).await?;
    }
    for at in by_member {
        let _ = db.delete_comment(&stage.member, at).await?;
    }
    let left = full - usize::try_from(KEPT_OF_ONE)?;
    for reader in victims {
        assert_eq!(ids(&stage, reader).await?.len(), left);
    }
    assert_eq!(stored(&stage).await?, 3 * i64::try_from(left)?);
    stage.close().await
}
