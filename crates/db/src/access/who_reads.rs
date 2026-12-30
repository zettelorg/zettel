//! Who can do what with a page or a space before a change and after it, for whoever made the change.

use std::collections::{BTreeMap, BTreeSet};

use uuid::Uuid;
use zettel_api::{
    AccessChanged, AccessLevel, AccessListId, ChangedLevel, GivenLevel, LevelsChange, PageId,
    Person, ReadersChange, UserId,
};

use super::{chain_cte, people_cte};
use crate::DbError;
use crate::codec::decode;
use crate::write::WorkspaceTx;

/// Everybody who can read something at one moment of a transaction, with what they may do: see `people_cte!`. Whoever
/// has the address of a public link is none of them.
#[derive(Debug)]
pub(crate) struct WhoReads(BTreeMap<Uuid, AccessLevel>);

impl WhoReads {
    pub(crate) async fn now(tx: &mut WorkspaceTx, page: PageId) -> Result<Self, DbError> {
        let sql = concat!(
            "WITH RECURSIVE ",
            chain_cte!("(SELECT access_list_id FROM pages WHERE workspace_id = $1 AND id = $2)"),
            ", ",
            people_cte!(),
            " SELECT user_id, level FROM people"
        );
        Self::found(tx, sql, page.0).await
    }

    /// The same for whatever `list` decides about.
    pub(super) async fn on(tx: &mut WorkspaceTx, list: AccessListId) -> Result<Self, DbError> {
        let sql = concat!(
            "WITH RECURSIVE ",
            chain_cte!("$2"),
            ", ",
            people_cte!(),
            " SELECT user_id, level FROM people"
        );
        Self::found(tx, sql, list.0).await
    }

    async fn found(tx: &mut WorkspaceTx, sql: &'static str, id: Uuid) -> Result<Self, DbError> {
        let people: Vec<(Uuid, i16)> = sqlx::query_as(sql)
            .bind(tx.scope().workspace_id().0)
            .bind(id)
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

    /// Whoever is among these and not among `others`.
    fn without(&self, others: &Self) -> Vec<Uuid> {
        let only_here = self.0.keys().filter(|one| !others.0.contains_key(*one));
        only_here.copied().collect()
    }

    /// Who has come and who has gone since then, now that `after` read the page, by name.
    ///
    /// It says who these people are, so it is only for somebody with full access to the page, who sees all of them in
    /// its list anyway. A change of who reads a page takes that.
    pub(crate) async fn until(
        &self,
        after: &Self,
        tx: &mut WorkspaceTx,
    ) -> Result<ReadersChange, DbError> {
        Ok(ReadersChange {
            before: self.count()?,
            after: after.count()?,
            gained: named(tx, after.without(self)).await?,
            lost: named(tx, self.without(after)).await?,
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
        let level_in = |who: &Self, person: Uuid| GivenLevel::from(who.0.get(&person).copied());
        let everybody: BTreeSet<Uuid> = self.0.keys().chain(after.0.keys()).copied().collect();
        let changed = everybody.into_iter();
        let changed = changed.filter(|one| level_in(self, *one) != level_in(after, *one));
        let people = named(tx, changed.collect()).await?;
        let changes = people.into_iter().map(|person| {
            let id = person.user_id.0;
            ChangedLevel {
                person,
                before: level_in(self, id),
                after: level_in(after, id),
            }
        });
        let (more, less): (Vec<_>, Vec<_>) =
            changes.partition(|change| change.after > change.before);
        let readers = LevelsChange {
            before: self.count()?,
            after: after.count()?,
            more: more.into(),
            less: less.into(),
        };
        Ok(AccessChanged {
            readers: Some(readers),
        })
    }
}

/// These people with their names, and in the order of those.
async fn named(tx: &mut WorkspaceTx, people: Vec<Uuid>) -> Result<Vec<Person>, DbError> {
    // Only the assistant is told no names, and it changes nothing.
    if !tx.scope().names_people() {
        return Err(tx.scope().authority().too_weak().into());
    }
    if people.is_empty() {
        return Ok(Vec::new());
    }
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
