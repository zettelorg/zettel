//! Who reads a page before a change and after it, for whoever made the change.

use std::collections::{BTreeMap, BTreeSet};

use uuid::Uuid;
use zettel_api::{PageId, Person, ReadersChange, ReadersOfPages, UserId};

use super::{PageList, chain_cte, people_cte};
use crate::DbError;
use crate::codec::{decode, uuids};
use crate::write::WorkspaceTx;

/// Everybody who can read a page at one moment of a transaction: see `people_cte!`. Whoever has the address of a
/// public link is none of them.
#[derive(Debug)]
pub(crate) struct WhoReads(BTreeSet<Uuid>);

impl WhoReads {
    /// Of each of these pages, in their order.
    async fn now(tx: &mut WorkspaceTx, pages: &[PageId]) -> Result<Vec<Self>, DbError> {
        if pages.is_empty() {
            return Ok(Vec::new());
        }
        let people: Vec<(Uuid, Uuid)> = sqlx::query_as(concat!(
            "SELECT asked.id, readers.user_id
               FROM pages asked CROSS JOIN LATERAL (WITH RECURSIVE ",
            chain_cte!("asked.access_list_id"),
            ", ",
            people_cte!(),
            " SELECT user_id FROM people) readers
              WHERE asked.workspace_id = $1 AND asked.id = ANY($2)"
        ))
        .bind(tx.scope().workspace_id().0)
        .bind(uuids(pages))
        .fetch_all(tx.conn())
        .await?;
        let mut by_page: BTreeMap<Uuid, BTreeSet<Uuid>> = BTreeMap::new();
        for (page, person) in people {
            by_page.entry(page).or_default().insert(person);
        }
        let of = |page: &PageId| Self(by_page.remove(&page.0).unwrap_or_default());
        Ok(pages.iter().map(of).collect())
    }

    /// Who has come and who has gone since then, now that `after` read the page. `names` has all of them.
    fn until(&self, after: &Self, names: &Names) -> Result<ReadersChange, DbError> {
        let number = |people: &BTreeSet<Uuid>| {
            u32::try_from(people.len()).map_err(|error| DbError::Internal(error.into()))
        };
        Ok(ReadersChange {
            before: number(&self.0)?,
            after: number(&after.0)?,
            gained: names.of(&(&after.0 - &self.0)),
            lost: names.of(&(&self.0 - &after.0)),
        })
    }
}

/// Who read some pages before they all went to one place. Pages with the same list have the same readers, before and after
/// that, so one page of each list is asked about.
#[derive(Debug)]
pub(crate) struct ReadBefore(Vec<Alike>);

/// Pages that had the same list, and who read them then.
#[derive(Debug)]
struct Alike {
    /// The page that is asked about.
    first: PageId,
    pages: Vec<PageId>,
    readers: WhoReads,
}

impl ReadBefore {
    /// Remembers who reads `pages`, each of which has this list and has not gone yet.
    pub(crate) async fn note(
        tx: &mut WorkspaceTx,
        pages: &[(PageId, PageList)],
    ) -> Result<Self, DbError> {
        let mut by_list: Vec<(PageId, PageList, Vec<PageId>)> = Vec::new();
        for (page, list) in pages {
            match by_list.iter_mut().find(|(_, other, _)| other == list) {
                Some((_, _, alike)) => alike.push(*page),
                None => by_list.push((*page, *list, vec![*page])),
            }
        }
        let firsts: Vec<PageId> = by_list.iter().map(|(first, ..)| *first).collect();
        let readers = WhoReads::now(tx, &firsts).await?;
        let alike = by_list.into_iter().zip(readers);
        let alike = alike.map(|((first, _, pages), readers)| Alike {
            first,
            pages,
            readers,
        });
        Ok(Self(alike.collect()))
    }

    /// Who has come and who has gone since then, by name, once for each list.
    ///
    /// It says who these people are, so it is only for somebody with full access to the pages, who sees all of them in
    /// their lists anyway. A change of who reads a page takes that.
    pub(crate) async fn until_now(
        self,
        tx: &mut WorkspaceTx,
    ) -> Result<Vec<ReadersOfPages>, DbError> {
        if self.0.is_empty() {
            return Ok(Vec::new());
        }
        // Only the assistant is told no names, and it changes nothing.
        if !tx.scope().names_people() {
            return Err(tx.scope().authority().too_weak().into());
        }
        let firsts: Vec<PageId> = self.0.iter().map(|alike| alike.first).collect();
        let now = WhoReads::now(tx, &firsts).await?;
        let both = || self.0.iter().map(|alike| &alike.readers.0).zip(&now);
        let others = both().flat_map(|(before, now)| before ^ &now.0);
        let names = Names::new(tx, others.collect()).await?;
        let all = self.0.iter().zip(&now).map(|(alike, now)| {
            Ok(ReadersOfPages {
                change: alike.readers.until(now, &names)?,
                page_ids: alike.pages.clone(),
            })
        });
        all.collect()
    }
}

/// People in the order of their names.
struct Names(Vec<Person>);

impl Names {
    async fn new(tx: &mut WorkspaceTx, people: BTreeSet<Uuid>) -> Result<Self, DbError> {
        if people.is_empty() {
            return Ok(Self(Vec::new()));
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
        Ok(Self(named.collect::<Result<_, DbError>>()?))
    }

    fn of(&self, people: &BTreeSet<Uuid>) -> Vec<Person> {
        let named = self.0.iter();
        let named = named.filter(|person| people.contains(&person.user_id.0));
        named.cloned().collect()
    }
}
