//! Who reads a page before a change and after it, for whoever made the change.

use std::collections::BTreeSet;

use uuid::Uuid;
use zettel_api::{PageId, Person, ReadersChange, ReadersOfPages, UserId};

use super::{PageList, chain_cte, people_cte};
use crate::DbError;
use crate::codec::decode;
use crate::write::WorkspaceTx;

/// Everybody who can read a page at one moment of a transaction: see `people_cte!`. Whoever has the address of a
/// public link is none of them.
#[derive(Debug)]
pub(crate) struct WhoReads(BTreeSet<Uuid>);

impl WhoReads {
    async fn now(tx: &mut WorkspaceTx, page: PageId) -> Result<Self, DbError> {
        let people: Vec<Uuid> = sqlx::query_scalar(concat!(
            "WITH RECURSIVE ",
            chain_cte!("(SELECT access_list_id FROM pages WHERE workspace_id = $1 AND id = $2)"),
            ", ",
            people_cte!(),
            " SELECT user_id FROM people"
        ))
        .bind(tx.scope().workspace_id().0)
        .bind(page.0)
        .fetch_all(tx.conn())
        .await?;
        Ok(Self(people.into_iter().collect()))
    }

    /// Who has come and who has gone since then, now that `after` read the page, by name.
    ///
    /// It says who these people are, so it is only for somebody with full access to the page, who sees all of them in
    /// its list anyway. A change of who reads a page takes that.
    async fn until(&self, after: &Self, tx: &mut WorkspaceTx) -> Result<ReadersChange, DbError> {
        // Only the assistant is told no names, and it changes nothing.
        if !tx.scope().names_people() {
            return Err(tx.scope().authority().too_weak().into());
        }
        let number = |people: &BTreeSet<Uuid>| {
            u32::try_from(people.len()).map_err(|error| DbError::Internal(error.into()))
        };
        Ok(ReadersChange {
            before: number(&self.0)?,
            after: number(&after.0)?,
            gained: named(tx, &after.0 - &self.0).await?,
            lost: named(tx, &self.0 - &after.0).await?,
        })
    }
}

/// Who read some pages before they all went to one place. Pages with the same list have the same readers, before and after
/// that, so each list is asked about once.
#[derive(Debug, Default)]
pub(crate) struct ReadBefore(Vec<Alike>);

/// Pages that had this list, and who read them then.
#[derive(Debug)]
struct Alike {
    list: PageList,
    pages: Vec<PageId>,
    readers: WhoReads,
}

impl ReadBefore {
    /// Remembers who reads `page`, which has the list `list` and has not gone yet.
    pub(crate) async fn note(
        &mut self,
        tx: &mut WorkspaceTx,
        page: PageId,
        list: PageList,
    ) -> Result<(), DbError> {
        if let Some(alike) = self.0.iter_mut().find(|it| it.list == list) {
            alike.pages.push(page);
            return Ok(());
        }
        self.0.push(Alike {
            list,
            pages: vec![page],
            readers: WhoReads::now(tx, page).await?,
        });
        Ok(())
    }

    /// Who has come and who has gone since then, once for each list. See [`WhoReads::until`] for whom that is for.
    pub(crate) async fn until_now(
        self,
        tx: &mut WorkspaceTx,
    ) -> Result<Vec<ReadersOfPages>, DbError> {
        let mut all = Vec::with_capacity(self.0.len());
        for Alike { pages, readers, .. } in self.0 {
            let Some(page) = pages.first() else {
                continue;
            };
            let now = WhoReads::now(tx, *page).await?;
            all.push(ReadersOfPages {
                change: readers.until(&now, tx).await?,
                page_ids: pages,
            });
        }
        Ok(all)
    }
}

/// These people with their names, and in the order of those.
async fn named(tx: &mut WorkspaceTx, people: BTreeSet<Uuid>) -> Result<Vec<Person>, DbError> {
    if people.is_empty() {
        return Ok(Vec::new());
    }
    let people: Vec<Uuid> = people.into_iter().collect();
    let found: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, display_name FROM users WHERE id = ANY($1) ORDER BY lower(display_name), id",
    )
    .bind(people)
    .fetch_all(tx.conn())
    .await?;
    let named = found.into_iter().map(|(id, name)| {
        Ok(Person {
            user_id: UserId(id),
            display_name: decode(name)?,
        })
    });
    named.collect()
}
