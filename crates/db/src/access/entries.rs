//! Who can open a page or a space, for whoever can open it themselves.

use std::cmp::Reverse;

use uuid::Uuid;
use zettel_api::{
    AccessEntry, AccessLevel, AccessListId, AccessSource, AccessStanding, DirectGrant, Grantee,
    GroupId, PageId, PageSharing, SpaceId, SpaceSharing, UserId,
};

use super::standing::{Given, Subject};
use super::{as_reader, chain_cte, readable_cte};
use crate::codec::decode;
use crate::{Db, DbError, PageAccess, Refusal, Scope};

/// Every grant on the list `$5` and on those that it adds to, with what has to be known about whoever it is
/// for, and about the reader. Empty for a reader who cannot open what has the list.
///
/// Where a grant is has no id and no name here if the reader cannot open it, so nothing further on can
/// give them away.
const GRANTS: &str = concat!(
    readable_cte!(),
    ", ",
    chain_cte!("$5"),
    " SELECT g.user_id, g.group_id, coalesce(u.display_name, gr.name, w.name) AS name, g.level,
            c.distance, c.page_id IS NOT NULL AS is_page,
            CASE WHEN r.id IS NOT NULL THEN c.page_id END AS page_id,
            CASE WHEN r.id IS NOT NULL THEN p.title END AS page_title,
            CASE WHEN r.id IS NOT NULL THEN c.space_id END AS space_id,
            CASE WHEN r.id IS NOT NULL THEN s.name END AS space_name,
            coalesce(m.role <> 'guest', inside.has_members, FALSE) AS is_everyone,
            coalesce(m.role = 'guest', inside.has_guests AND NOT inside.has_members, FALSE) AS is_guest,
            ARRAY(SELECT gm.group_id FROM group_members gm
                   WHERE gm.workspace_id = $1 AND gm.user_id = g.user_id) AS groups,
            me.role = 'guest' AS reader_is_guest,
            ARRAY(SELECT gm.group_id FROM group_members gm
                   WHERE gm.workspace_id = $1 AND gm.user_id = $2) AS reader_groups
       FROM chain c
       JOIN access_grants g ON g.workspace_id = $1 AND g.access_list_id = c.id
       CROSS JOIN me
       JOIN workspaces w ON w.id = $1
       JOIN spaces s ON s.workspace_id = $1 AND s.id = c.space_id
       LEFT JOIN pages p ON p.workspace_id = $1 AND p.id = c.page_id
       LEFT JOIN users u ON u.id = g.user_id
       LEFT JOIN memberships m ON m.workspace_id = $1 AND m.user_id = g.user_id
       LEFT JOIN groups gr ON gr.workspace_id = $1 AND gr.id = g.group_id
       LEFT JOIN LATERAL (
         SELECT bool_or(im.role <> 'guest') AS has_members, bool_or(im.role = 'guest') AS has_guests
           FROM group_members gm
           JOIN memberships im ON im.workspace_id = $1 AND im.user_id = gm.user_id
          WHERE gm.workspace_id = $1 AND gm.group_id = g.group_id) inside ON TRUE
       LEFT JOIN readable r ON r.id = c.id
      WHERE EXISTS (SELECT 1 FROM readable WHERE id = $5)"
);

#[derive(sqlx::FromRow)]
struct GrantRow {
    user_id: Option<Uuid>,
    group_id: Option<Uuid>,
    name: String,
    level: i16,
    distance: i32,
    is_page: bool,
    page_id: Option<Uuid>,
    page_title: Option<String>,
    space_id: Option<Uuid>,
    space_name: Option<String>,
    is_everyone: bool,
    is_guest: bool,
    groups: Vec<Uuid>,
    reader_is_guest: bool,
    reader_groups: Vec<Uuid>,
}

fn highest(is_guest: bool) -> AccessLevel {
    if is_guest {
        AccessLevel::Edit
    } else {
        AccessLevel::Full
    }
}

impl GrantRow {
    fn grantee(&self) -> Grantee {
        match (self.user_id, self.group_id) {
            (Some(user), _) => Grantee::User {
                user_id: UserId(user),
            },
            (None, Some(group)) => Grantee::Group {
                group_id: GroupId(group),
            },
            (None, None) => Grantee::Everyone,
        }
    }

    fn subject(&self) -> Subject {
        Subject {
            who: self.grantee(),
            groups: self.groups.clone(),
            is_everyone: self.is_everyone,
            highest: highest(self.is_guest),
        }
    }

    fn reader(&self, scope: &Scope) -> Subject {
        Subject {
            who: Grantee::User {
                user_id: scope.user_id(),
            },
            groups: self.reader_groups.clone(),
            is_everyone: !self.reader_is_guest,
            highest: highest(self.reader_is_guest).min(scope.ceiling()),
        }
    }

    fn place(&self, own: Own) -> Result<AccessSource, DbError> {
        if own.is_at(self.distance) {
            return Ok(AccessSource::Here);
        }
        if self.is_page {
            return match (self.page_id, &self.page_title) {
                (Some(page), Some(title)) => Ok(AccessSource::Page {
                    page_id: PageId(page),
                    title: decode(title.clone())?,
                }),
                _ => Ok(AccessSource::HiddenPage),
            };
        }
        match (self.space_id, &self.space_name) {
            (Some(space), Some(name)) => Ok(AccessSource::Space {
                space_id: SpaceId(space),
                name: decode(name.clone())?,
            }),
            _ => Ok(AccessSource::HiddenSpace),
        }
    }

    fn given(&self, own: Own) -> Result<Given, DbError> {
        Ok(Given {
            to: self.grantee(),
            name: self.name.clone(),
            level: decode(self.level)?,
            place: self.place(own)?,
            distance: self.distance,
        })
    }
}

/// Whether the list that decides belongs to what is looked at, or to something above it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Own {
    List,
    None,
}

impl Own {
    fn is_at(self, distance: i32) -> bool {
        self == Self::List && distance == 0
    }
}

/// The line of one grantee, among all grants that count here.
fn line(
    subject: &Subject,
    name: &str,
    reader: &Subject,
    grants: &[Given],
) -> Result<Option<AccessEntry>, DbError> {
    let is_direct = |grant: &&Given| grant.to == subject.who && grant.place == AccessSource::Here;
    let Some(AccessStanding { level, source }) = subject.standing(grants)? else {
        return Ok(None);
    };
    let direct = match grants.iter().find(is_direct) {
        None => None,
        Some(direct) => {
            let others = || grants.iter().filter(|grant| !is_direct(grant));
            let mine = reader.standing(others())?;
            Some(DirectGrant {
                level: match subject.who {
                    Grantee::User { .. } => direct.level.min(subject.highest),
                    // It counts for whoever comes into the group later, who may be no guest.
                    Grantee::Group { .. } | Grantee::Everyone => direct.level,
                },
                without: subject.standing(others())?,
                mine_without: mine.map(|mine| mine.level),
            })
        }
    };
    Ok(Some(AccessEntry {
        grantee: subject.who,
        name: name.to_owned(),
        level,
        source,
        is_capped: subject.is_capped(grants),
        direct,
    }))
}

/// Everyone, then groups, then people, for lines with the same level.
fn kind(grantee: Grantee) -> u8 {
    match grantee {
        Grantee::Everyone => 0,
        Grantee::Group { .. } => 1,
        Grantee::User { .. } => 2,
    }
}

/// One line for each grantee, highest level first, and what the reader can do. `None` for a reader who can
/// do nothing.
fn lines(
    rows: &[GrantRow],
    scope: &Scope,
    own: Own,
) -> Result<Option<(AccessStanding, Vec<AccessEntry>)>, DbError> {
    let Some(first) = rows.first() else {
        return Ok(None);
    };
    let reader = first.reader(scope);
    let grants = rows.iter().map(|row| row.given(own));
    let grants: Vec<Given> = grants.collect::<Result<_, _>>()?;
    let Some(mine) = reader.standing(&grants)? else {
        return Ok(None);
    };
    let mut entries: Vec<AccessEntry> = Vec::new();
    for row in rows {
        let subject = row.subject();
        if entries.iter().any(|entry| entry.grantee == subject.who) {
            continue;
        }
        entries.extend(line(&subject, &row.name, &reader, &grants)?);
    }
    entries.sort_by_cached_key(|entry| {
        let name = entry.name.to_lowercase();
        (Reverse(entry.level), kind(entry.grantee), name)
    });
    Ok(Some((mine, entries)))
}

impl Db {
    /// Who can open a page, and why. A page or a space above it that the reader cannot open is not named.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_PAGE`] if the reader has lost access since. Otherwise fails if the query fails.
    pub async fn page_sharing(&self, access: &PageAccess) -> Result<PageSharing, DbError> {
        let own = match access.list().own() {
            Some(_) => Own::List,
            None => Own::None,
        };
        let rows = self.grants_on(access.scope(), access.list().effective());
        let found = lines(&rows.await?, access.scope(), own)?;
        let (mine, entries) = found.ok_or(Refusal::NO_PAGE)?;
        Ok(PageSharing {
            mode: access.list().mode(),
            mine,
            entries,
        })
    }

    /// Who can open a space, and with it every page in it that has no access list of its own.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_SPACE`] if there is no such space or the caller cannot open it. Otherwise fails if a
    /// query fails.
    pub async fn space_sharing(
        &self,
        scope: &Scope,
        space: SpaceId,
    ) -> Result<SpaceSharing, DbError> {
        let list: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM access_lists
              WHERE workspace_id = $1 AND space_id = $2 AND page_id IS NULL",
        )
        .bind(scope.workspace_id().0)
        .bind(space.0)
        .fetch_optional(&self.pool)
        .await?;
        let list = AccessListId(list.ok_or(Refusal::NO_SPACE)?);
        let rows = self.grants_on(scope, list).await?;
        let (mine, entries) = lines(&rows, scope, Own::List)?.ok_or(Refusal::NO_SPACE)?;
        Ok(SpaceSharing { mine, entries })
    }

    /// See [`GRANTS`].
    async fn grants_on(
        &self,
        reader: &Scope,
        list: AccessListId,
    ) -> Result<Vec<GrantRow>, DbError> {
        let rows = as_reader(GRANTS, reader).bind(list.0);
        Ok(rows.fetch_all(&self.pool).await?)
    }
}
