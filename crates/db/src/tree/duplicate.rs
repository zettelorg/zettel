//! Copying pages.
//!
//! **Nobody can read a copy who cannot read its source.** A copy goes next to the original and gets no
//! list of its own, so it is read by those who read what the two are in. Whoever else can read the
//! original, because it adds people to the list above, does not get the copy. That leaves the pages with a
//! list that stands alone, which may be read by fewer people than what they are in:
//!
//! - such a page below the original is left out, with everything below it;
//! - if the original is one, the copy gets a restricted list as well, with the caller alone on it.

use zettel_api::{
    AccessLevel, AccessListId, DuplicatedPage, Made, PageId, PageOrder, PageTitle, ParentRef,
    SharingMode, WorkspaceRole,
};

use super::announce::announce_new;
use super::copies::{CopiedText, CopyPlan};
use super::create::{Draft, insert};
use super::order::position_in;
use super::read::read_page;
use super::{Container, LivePage, relabel};
use crate::access::list_in;
use crate::body::Writer;
use crate::codec::decode;
use crate::editor::edited_by_caller;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Readers, Refusal, Scope, WorkspaceSignal};

const SUFFIX: &str = " (copy)";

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

/// Copies the pages below `source` to below its copy, where they get the list that applies there.
async fn copy_below(
    tx: &mut WorkspaceTx,
    source: &LivePage,
    plan: &CopyPlan,
) -> Result<(), DbError> {
    source.belongs_to(tx)?;
    let page_id = plan.copy_of_root()?;
    let place = tx.container(ParentRef::Page { page_id }, AccessLevel::Edit);
    let place = place.await?;
    let list = list_in(tx, &place).await?;
    let (sources, copies): (Vec<_>, Vec<_>) = plan
        .pages()
        .into_iter()
        .map(|(source, copy)| (source.0, copy.0))
        .unzip();
    let made = sqlx::query(
        "WITH copy AS (SELECT * FROM unnest($2::uuid[], $3::uuid[]) AS pair (source, id))
         INSERT INTO pages (workspace_id, id, space_id, parent_id, position, access_list_id, title,
                            icon, created_by)
         SELECT $1, copy.id, $4, above.id, p.position, $5, p.title, p.icon, $6
           FROM copy
           JOIN pages p ON p.workspace_id = $1 AND p.id = copy.source
           JOIN copy above ON above.source = p.parent_id
          WHERE copy.source <> $7",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(sources)
    .bind(copies)
    .bind(place.space_id().0)
    .bind(list.0)
    .bind(tx.scope().user_id().0)
    .bind(source.page_id().0)
    .execute(tx.conn())
    .await?;
    let copies: Vec<PageId> = plan.pages().into_values().collect();
    edited_by_caller(tx, &copies).await?;
    if usize::try_from(made.rows_affected()).ok() != Some(plan.below().len()) {
        let error = anyhow::anyhow!("a page to copy has a parent that is not copied");
        return Err(DbError::Internal(error));
    }
    Ok(())
}

impl Db {
    /// Copies a page next to itself, as it was planned, with what is on it. The copy starts anew: with the
    /// caller as its creator, now as its date, and nobody's favourite. `None`: other pages are below the
    /// original by now, or a file is gone, so that it has to be planned again.
    ///
    /// Only for pages without any text no `writer` is needed.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `view`. `forbidden` if they cannot edit
    /// what the page is in, or are a guest and the page is restricted, because nobody would have full
    /// access to the copy. `conflict` for more than 1,000 pages. Otherwise fails if a query fails.
    pub async fn duplicate_page(
        &self,
        scope: &Scope,
        plan: &CopyPlan,
        writer: Option<&Writer>,
        text: &CopiedText,
    ) -> Result<Option<DuplicatedPage>, DbError> {
        retry(|| self.duplicate_page_once(scope, plan, writer, text)).await
    }

    async fn duplicate_page_once(
        &self,
        scope: &Scope,
        plan: &CopyPlan,
        writer: Option<&Writer>,
        text: &CopiedText,
    ) -> Result<Option<DuplicatedPage>, DbError> {
        let page = plan.root();
        let mut tx = self.write_in(scope).await?;
        let source = tx.live_page(page, AccessLevel::View).await?;
        let place = beside(&mut tx, &source).await?;
        let before = tx.look_at_readers(page).await?;
        let is_restricted = source.list().mode() == SharingMode::Restricted;
        if is_restricted {
            tx.require(WorkspaceRole::Member)?;
        }
        let Some(below) = plan.still_holds(&mut tx, &source).await? else {
            return Ok(None);
        };
        let copy = plan.copy_of_root()?;
        let list = copy_root(&mut tx, (&source, copy), &place).await?;
        if !plan.below().is_empty() {
            copy_below(&mut tx, &source, plan).await?;
        }
        if !plan.fill(&mut tx, writer, text).await? {
            return Ok(None);
        }
        announce_new(&mut tx, plan.pages().into_values().map(|copy| (copy, list)));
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
        Ok(Some(duplicated))
    }
}

/// Makes the copy of the page itself, with the list that decides about it.
async fn copy_root(
    tx: &mut WorkspaceTx,
    (source, copy): (&LivePage, PageId),
    place: &Container,
) -> Result<AccessListId, DbError> {
    source.belongs_to(tx)?;
    let (page_id, scope) = (source.page_id(), tx.scope().clone());
    let original = read_page(tx.conn(), &scope, page_id).await?.node;
    let draft = Draft {
        id: copy,
        position: &position_in(tx, place, PageOrder::After { page_id }, None).await?,
        title: &title_of_copy(&original.title)?,
        icon: original.icon.as_ref(),
    };
    let list = insert(tx, place, draft).await?;
    if source.list().mode() == SharingMode::Restricted {
        return keep_to_the_caller(tx, copy).await;
    }
    Ok(list)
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
