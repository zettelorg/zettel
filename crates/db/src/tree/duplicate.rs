//! Copying pages.
//!
//! **Nobody can read a copy who cannot read its source.** A copy goes next to the original and gets no
//! list of its own, so it is read by those who read what the two are in. Whoever else can read the
//! original, because it adds people to the list above, does not get the copy. That leaves the pages with a
//! list that stands alone, which may be read by fewer people than what they are in:
//!
//! - such a page below the original is left out, with everything below it;
//! - if the original is one, the copy gets a restricted list as well, with the caller alone on it.

use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{
    AccessLevel, AccessListId, ApiErrorCode, DuplicatedPage, Made, PageId, PageOrder, PageTitle,
    ParentRef, SharingMode, SubpageCopy, WorkspaceRole,
};

use super::announce::announce_new;
use super::create::{Draft, insert};
use super::order::position_in;
use super::read::read_page;
use super::{Container, LivePage, relabel};
use crate::access::{as_reader, list_in, readable_cte};
use crate::codec::decode;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Readers, Refusal, Scope, WorkspaceSignal};

/// How many pages one call copies.
const MOST: usize = 1000;

const SUFFIX: &str = " (copy)";

impl Refusal {
    pub(crate) const TOO_MANY_PAGES: Self = Self::new(
        ApiErrorCode::Conflict,
        "this is more than 1,000 pages: copy a part of them",
    );
}

/// The live pages below `$5` that the caller can read: those to copy, and those with a list that stands
/// alone, which are left out. Of what is below one that is left out, only such pages are returned, so that
/// the caller learns how many are missing.
const BELOW: &str = concat!(
    readable_cte!(),
    ", sub AS (
       SELECT $5::uuid AS id, NULL::uuid AS access_list_id, FALSE AS is_restricted, FALSE AS is_left_out
       UNION ALL
       SELECT c.id, c.access_list_id, l.id IS NOT NULL, s.is_left_out OR l.id IS NOT NULL
         FROM sub s
         JOIN pages c ON c.workspace_id = $1 AND c.parent_id = s.id AND c.trashed_at IS NULL
         LEFT JOIN access_lists l
           ON l.workspace_id = $1 AND l.page_id = c.id AND l.inherits_from IS NULL
     )
     SELECT sub.id, sub.is_left_out FROM sub
      WHERE sub.access_list_id IN (SELECT id FROM readable)
        AND (sub.is_restricted OR NOT sub.is_left_out)"
);

#[derive(FromRow)]
struct BelowRow {
    id: Uuid,
    is_left_out: bool,
}

/// What a copy takes along from below the original.
#[derive(Debug, Default)]
struct Below {
    copied: Vec<PageId>,
    skipped_restricted: usize,
}

async fn below(tx: &mut WorkspaceTx, source: &LivePage) -> Result<Below, DbError> {
    let rows = as_reader::<BelowRow>(BELOW, tx.scope()).bind(source.page_id().0);
    let rows = rows.fetch_all(tx.conn()).await?;
    let (left_out, copied): (Vec<_>, Vec<_>) = rows.into_iter().partition(|row| row.is_left_out);
    if copied.len() >= MOST {
        return Err(Refusal::TOO_MANY_PAGES.into());
    }
    Ok(Below {
        copied: copied.into_iter().map(|row| PageId(row.id)).collect(),
        skipped_restricted: left_out.len(),
    })
}

/// `title` with " (copy)" after it, cut so that the two fit.
fn title_of_copy(title: &PageTitle) -> Result<PageTitle, DbError> {
    let room = PageTitle::MAX_CHARS - SUFFIX.len();
    let kept: String = title.as_str().chars().take(room).collect();
    decode(format!("{}{SUFFIX}", kept.trim_end()))
}

/// What the original is in, for somebody who may edit it. The caller named the original only, so the
/// answer is `forbidden` also when they cannot see what it is in.
async fn beside(tx: &mut WorkspaceTx, source: &LivePage) -> Result<Container, DbError> {
    let parent = match source.parent_id() {
        Some(page_id) => ParentRef::Page { page_id },
        None => ParentRef::Space {
            space_id: source.space_id(),
        },
    };
    match tx.container(parent, AccessLevel::Edit).await {
        Err(DbError::Refused(Refusal::NO_PAGE | Refusal::NO_SPACE)) => {
            Err(Refusal::LEVEL_TOO_LOW.into())
        }
        found => found,
    }
}

/// Makes the page `copy` one that the caller alone can open.
async fn keep_to_the_caller(tx: &mut WorkspaceTx, copy: PageId) -> Result<AccessListId, DbError> {
    let mut copy = tx.live_page(copy, AccessLevel::Edit).await?;
    relabel(tx, &mut copy, SharingMode::Restricted).await?;
    let list = copy.list().effective();
    let scope = tx.scope().clone();
    sqlx::query(
        "INSERT INTO access_grants (workspace_id, access_list_id, user_id, level, granted_by)
         VALUES ($1, $2, $3, $4, $3)",
    )
    .bind(scope.workspace_id().0)
    .bind(list.0)
    .bind(scope.user_id().0)
    .bind(AccessLevel::Full.as_i16())
    .execute(tx.conn())
    .await?;
    tx.signal(WorkspaceSignal::AccessChanged(Readers::People(vec![
        scope.user_id(),
    ])));
    Ok(list)
}

/// Copies `pages`, which are below `source`, to below its `copy`, where they get the list that applies
/// there.
async fn copy_below(
    tx: &mut WorkspaceTx,
    source: &LivePage,
    copy: PageId,
    pages: &[PageId],
) -> Result<Vec<PageId>, DbError> {
    source.belongs_to(tx)?;
    let copies: Vec<PageId> = pages.iter().map(|_| PageId::generate()).collect();
    let page_id = copy;
    let place = tx.container(ParentRef::Page { page_id }, AccessLevel::Edit);
    let place = place.await?;
    let list = list_in(tx, &place).await?;
    let sources = [source.page_id()];
    let sources = sources.iter().chain(pages).map(|page| page.0);
    let targets = [copy];
    let targets = targets.iter().chain(&copies).map(|page| page.0);
    let made = sqlx::query(
        "WITH copy AS (SELECT * FROM unnest($2::uuid[], $3::uuid[]) AS pair (source, id))
         INSERT INTO pages (workspace_id, id, space_id, parent_id, position, access_list_id, title,
                            icon, created_by)
         SELECT $1, copy.id, $4, above.id, p.position, $5, p.title, p.icon, $6
           FROM copy
           JOIN pages p ON p.workspace_id = $1 AND p.id = copy.source
           JOIN copy above ON above.source = p.parent_id",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(sources.collect::<Vec<_>>())
    .bind(targets.collect::<Vec<_>>())
    .bind(place.space_id().0)
    .bind(list.0)
    .bind(tx.scope().user_id().0)
    .execute(tx.conn())
    .await?;
    if usize::try_from(made.rows_affected()).ok() != Some(copies.len()) {
        let error = anyhow::anyhow!("a page to copy has a parent that is not copied");
        return Err(DbError::Internal(error));
    }
    Ok(copies)
}

impl Db {
    /// Copies a page next to itself, alone or with the pages below it. The copy starts anew: with the
    /// caller as its creator, now as its date, and nobody's favourite.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `view`. `forbidden` if they cannot edit
    /// what the page is in, or are a guest and the page is restricted, because nobody would have full
    /// access to the copy. `conflict` for more than 1,000 pages. Otherwise fails if a query fails.
    pub async fn duplicate_page(
        &self,
        scope: &Scope,
        page: PageId,
        subpages: SubpageCopy,
    ) -> Result<DuplicatedPage, DbError> {
        retry(|| self.duplicate_page_once(scope, page, subpages)).await
    }

    async fn duplicate_page_once(
        &self,
        scope: &Scope,
        page: PageId,
        subpages: SubpageCopy,
    ) -> Result<DuplicatedPage, DbError> {
        let mut tx = self.write_in(scope).await?;
        let source = tx.live_page(page, AccessLevel::View).await?;
        let place = beside(&mut tx, &source).await?;
        let before = tx.look_at_readers(page).await?;
        let is_restricted = source.list().mode() == SharingMode::Restricted;
        if is_restricted {
            tx.require(WorkspaceRole::Member)?;
        }
        let below = match subpages {
            SubpageCopy::None => Below::default(),
            SubpageCopy::All => below(&mut tx, &source).await?,
        };
        let original = read_page(tx.conn(), scope, page).await?.node;
        let order = PageOrder::After { page_id: page };
        let draft = Draft {
            position: &position_in(&mut tx, &place, order, None).await?,
            title: &title_of_copy(&original.title)?,
            icon: original.icon.as_ref(),
        };
        let (copy, mut list) = insert(&mut tx, &place, draft).await?;
        if is_restricted {
            list = keep_to_the_caller(&mut tx, copy).await?;
        }
        let mut copies = vec![copy];
        if !below.copied.is_empty() {
            copies.extend(copy_below(&mut tx, &source, copy, &below.copied).await?);
        }
        announce_new(&mut tx, copies.into_iter().map(|copy| (copy, list)));
        let skipped = u32::try_from(below.skipped_restricted);
        let duplicated = DuplicatedPage {
            page: read_page(tx.conn(), scope, copy).await?,
            skipped_restricted: skipped.map_err(|error| DbError::Internal(error.into()))?,
        };
        tx.tell_made(Made::Copy {
            page_id: copy,
            skipped_restricted: duplicated.skipped_restricted,
        });
        let counts = (below.copied.len(), below.skipped_restricted);
        tx.tell_copy(copy, before, counts).await?;
        tx.commit().await?;
        Ok(duplicated)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copy_of(title: &str) -> String {
        let title = PageTitle::try_from(title.to_owned()).unwrap();
        title_of_copy(&title).unwrap().into()
    }

    #[test]
    fn the_title_of_a_copy_says_so_and_is_short_enough() {
        assert_eq!(copy_of("Plan"), "Plan (copy)");
        assert_eq!(copy_of("Plan (copy)"), "Plan (copy) (copy)");
        assert_eq!(copy_of(""), "(copy)");
        // Characters of four bytes each, up to and over what fits.
        for (length, kept) in [(493, 493), (494, 493), (500, 493)] {
            let copy = copy_of(&"\u{1f41f}".repeat(length));
            assert_eq!(copy, "\u{1f41f}".repeat(kept) + SUFFIX);
            assert!(copy.chars().count() <= PageTitle::MAX_CHARS);
        }
        // The cut leaves no white space in front of the suffix.
        let spaced = format!("{} b", "a".repeat(492));
        assert_eq!(copy_of(&spaced), "a".repeat(492) + SUFFIX);
    }
}
