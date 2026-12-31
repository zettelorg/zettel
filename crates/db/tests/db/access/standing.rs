//! The share dialog explains access, and `readable_cte!` decides it. They have to say the same, about now
//! and about what is left when a line is taken off.

use anyhow::{Context as _, Result};
use sqlx::PgPool;
use zettel_api::{AccessEntry, AccessLevel, AccessListId, AccessSource, Grantee, PageId, UserId};
use zettel_db::{Db, Scope};

use super::forest::Forest;
use crate::support::{scope, world};

/// What somebody can do with a page, or `None`.
async fn level(db: &Db, who: &Scope, page: PageId) -> Option<AccessLevel> {
    let found = db.page_access(who, page, AccessLevel::View).await;
    found.ok().map(|access| access.level())
}

/// The most that somebody in a group can do because of the group or of everyone: a walk over the lists.
fn through_the_group(
    forest: &Forest,
    list: AccessListId,
    group: Grantee,
    members: &[UserId],
) -> Option<AccessLevel> {
    let (mut best, mut next) = (None, Some(list));
    while let Some(list) = next.and_then(|list| forest.lists.get(&list)) {
        for member in members {
            let is_guest = forest.is_guest(*member);
            for (to, level) in &list.grants {
                if *to == group || (*to == Grantee::Everyone && !is_guest) {
                    let highest = if is_guest {
                        AccessLevel::Edit
                    } else {
                        AccessLevel::Full
                    };
                    best = best.max(Some((*level).min(highest)));
                }
            }
        }
        next = list.above;
    }
    best
}

/// Takes a grant off a list for as long as `then` takes.
async fn without<T>(
    pool: &PgPool,
    list: AccessListId,
    grantee: Grantee,
    then: impl Future<Output = T>,
) -> Result<T> {
    let (user, group) = match grantee {
        Grantee::Everyone => (None, None),
        Grantee::User { user_id } => (Some(user_id.0), None),
        Grantee::Group { group_id } => (None, Some(group_id.0)),
    };
    let level: i16 = sqlx::query_scalar(
        "DELETE FROM access_grants WHERE access_list_id = $1
            AND user_id IS NOT DISTINCT FROM $2 AND group_id IS NOT DISTINCT FROM $3
         RETURNING level",
    )
    .bind(list.0)
    .bind(user)
    .bind(group)
    .fetch_one(pool)
    .await?;
    let seen = then.await;
    sqlx::query(
        "INSERT INTO access_grants (workspace_id, access_list_id, user_id, group_id, level)
         SELECT workspace_id, id, $2, $3, $4 FROM access_lists WHERE id = $1",
    )
    .bind(list.0)
    .bind(user)
    .bind(group)
    .bind(level)
    .execute(pool)
    .await?;
    Ok(seen)
}

fn level_of(entry: &AccessEntry) -> Option<AccessLevel> {
    Some(entry.level)
}

#[tokio::test]
async fn every_line_says_what_is_so_and_what_would_be_left_without_it() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let forest = Forest::grow(&test_db, a, &world.both).await?;
    let mut people = Vec::new();
    for actor in [&a.owner, &a.admin, &a.member, &a.guest, &world.both] {
        people.push((actor.id, scope(&db, actor, a.id).await?));
    }
    let scope_of = |user: UserId| {
        let found = people.iter().find(|(id, _)| *id == user);
        found.map(|(_, scope)| scope).context("not one of them")
    };
    let (mut removed, mut through, mut kept) = (0, 0, 0);
    for (index, (page, list)) in forest.pages.iter().enumerate() {
        // Each of them reads some of the pages.
        let (_, reader) = &people[index % people.len()];
        let Ok(access) = db.page_access(reader, *page, AccessLevel::View).await else {
            continue;
        };
        let sharing = db.page_sharing(&access).await?;
        assert_eq!(sharing.mine.level, access.level());
        for entry in &sharing.entries {
            match entry.grantee {
                Grantee::User { user_id } => {
                    let real = level(&db, scope_of(user_id)?, *page).await;
                    assert_eq!(level_of(entry), real, "{entry:?}");
                }
                Grantee::Group { group_id } => {
                    let members = &forest.members[&group_id];
                    let real = through_the_group(&forest, *list, entry.grantee, members);
                    assert_eq!(level_of(entry), real, "{entry:?}");
                }
                Grantee::Everyone => {}
            }
            let is_through = matches!(
                entry.source,
                AccessSource::Group { .. } | AccessSource::Everyone
            );
            through += usize::from(is_through);
            let Some(direct) = &entry.direct else {
                assert_ne!(entry.source, AccessSource::Here);
                continue;
            };
            let left = async {
                let theirs = match entry.grantee {
                    Grantee::User { user_id } => match scope_of(user_id) {
                        Ok(scope) => level(&db, scope, *page).await,
                        Err(_) => None,
                    },
                    Grantee::Group { .. } | Grantee::Everyone => None,
                };
                (theirs, level(&db, reader, *page).await)
            };
            let (theirs, mine) = without(test_db.pool(), *list, entry.grantee, left).await?;
            assert_eq!(direct.mine_without, mine, "{entry:?}");
            if let Grantee::User { .. } = entry.grantee {
                let without = direct.without.as_ref().map(|left| left.level);
                assert_eq!(without, theirs, "{entry:?}");
                kept += usize::from(theirs.is_some());
            }
            removed += 1;
        }
    }
    assert!(
        removed > 30 && through > 10 && kept > 3,
        "{removed}, {through} and {kept} prove little"
    );
    test_db.close().await
}
