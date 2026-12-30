//! Who can do what with a page or a space before a change and after it, for whoever made the change.

use std::collections::{BTreeMap, BTreeSet};

use uuid::Uuid;
use zettel_api::{
    AccessChanged, AccessLevel, AccessListId, ChangedLevel, ChangedPeople, GivenLevel,
    LevelsChange, PageId, Person, ReadersChange, ReadersOfPages, UserId,
};

use super::{PageList, chain_cte, people_cte};
use crate::DbError;
use crate::codec::{decode, uuids};
use crate::write::WorkspaceTx;

/// Everybody who can read something at one moment of a transaction, with what they may do: see `people_cte!`. Whoever
/// has the address of a public link is none of them.
#[derive(Debug, Default)]
pub(crate) struct WhoReads(BTreeMap<Uuid, AccessLevel>);

impl WhoReads {
    /// Of each of these pages, in their order.
    async fn now(tx: &mut WorkspaceTx, pages: &[PageId]) -> Result<Vec<Self>, DbError> {
        if pages.is_empty() {
            return Ok(Vec::new());
        }
        let people: Vec<(Uuid, Uuid, i16)> = sqlx::query_as(concat!(
            "SELECT asked.id, readers.user_id, readers.level
               FROM pages asked CROSS JOIN LATERAL (WITH RECURSIVE ",
            chain_cte!("asked.access_list_id"),
            ", ",
            people_cte!(),
            " SELECT user_id, level FROM people) readers
              WHERE asked.workspace_id = $1 AND asked.id = ANY($2)"
        ))
        .bind(tx.scope().workspace_id().0)
        .bind(uuids(pages))
        .fetch_all(tx.conn())
        .await?;
        let mut by_page: BTreeMap<Uuid, Self> = BTreeMap::new();
        for (page, person, level) in people {
            let readers = by_page.entry(page).or_default();
            readers.0.insert(person, decode(level)?);
        }
        let of = |page: &PageId| by_page.remove(&page.0).unwrap_or_default();
        Ok(pages.iter().map(of).collect())
    }

    /// The same for whatever `list` decides about.
    pub(super) async fn on(tx: &mut WorkspaceTx, list: AccessListId) -> Result<Self, DbError> {
        let people: Vec<(Uuid, i16)> = sqlx::query_as(concat!(
            "WITH RECURSIVE ",
            chain_cte!("$2"),
            ", ",
            people_cte!(),
            " SELECT user_id, level FROM people"
        ))
        .bind(tx.scope().workspace_id().0)
        .bind(list.0)
        .fetch_all(tx.conn())
        .await?;
        let people = people
            .into_iter()
            .map(|(person, level)| Ok((person, decode(level)?)));
        Ok(Self(people.collect::<Result<_, DbError>>()?))
    }

    fn count(&self) -> Result<u32, DbError> {
        u32::try_from(self.0.len()).map_err(|error| DbError::Internal(error.into()))
    }

    fn level_of(&self, person: Uuid) -> GivenLevel {
        self.0.get(&person).copied().into()
    }

    /// Everybody who can do more or less now that `after` is so.
    fn changed_by(&self, after: &Self) -> BTreeSet<Uuid> {
        let everybody = self.0.keys().chain(after.0.keys()).copied();
        let changed = everybody.filter(|one| self.level_of(*one) != after.level_of(*one));
        changed.collect()
    }

    /// Those of `names` for whom `is_meant`, by what they could do and what they can do now that `after` is so.
    fn those(
        &self,
        after: &Self,
        names: &Names,
        is_meant: fn(GivenLevel, GivenLevel) -> bool,
    ) -> ChangedPeople {
        let people = names.0.iter().filter_map(|person| {
            let id = person.user_id.0;
            let (before, after) = (self.level_of(id), after.level_of(id));
            is_meant(before, after).then(|| ChangedLevel {
                person: person.clone(),
                before,
                after,
            })
        });
        people.collect::<Vec<_>>().into()
    }

    /// Who has come and who has gone since then, now that `after` read the page. `names` has all of them.
    fn until(&self, after: &Self, names: &Names) -> Result<ReadersChange, DbError> {
        const NONE: GivenLevel = GivenLevel::None;
        Ok(ReadersChange {
            before: self.count()?,
            after: after.count()?,
            gained: self.those(after, names, |before, after| {
                before == NONE && after != NONE
            }),
            lost: self.those(after, names, |before, after| {
                before != NONE && after == NONE
            }),
        })
    }

    /// What the caller has done to who can do what, now that `after` can. Whoever has taken away their own access is
    /// told only that it is done: they could not read the list any more. Anybody else sees everybody in it who is named
    /// here.
    pub(super) async fn changed_to(
        &self,
        after: &Self,
        tx: &mut WorkspaceTx,
    ) -> Result<AccessChanged, DbError> {
        if !after.0.contains_key(&tx.scope().user_id().0) {
            return Ok(AccessChanged { readers: None });
        }
        let names = Names::new(tx, self.changed_by(after)).await?;
        Ok(AccessChanged {
            readers: Some(LevelsChange {
                before: self.count()?,
                after: after.count()?,
                more: self.those(after, &names, |before, after| after > before),
                less: self.those(after, &names, |before, after| after < before),
            }),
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
        let firsts: Vec<PageId> = self.0.iter().map(|alike| alike.first).collect();
        let now = WhoReads::now(tx, &firsts).await?;
        let both = self.0.iter().zip(&now);
        let others = both.flat_map(|(alike, now)| alike.readers.changed_by(now));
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
        // Only the assistant is told no names, and it changes nothing.
        if !tx.scope().names_people() {
            return Err(tx.scope().authority().too_weak().into());
        }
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
}
