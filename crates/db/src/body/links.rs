//! What pages and people are called for one reader: those that a page names, and the pages that name it.

use std::collections::{BTreeMap, BTreeSet};

use uuid::Uuid;
use zettel_api::{DisplayName, PageId, PageList, PageTitle, UserId};
use zettel_doc::markdown::Names;

use crate::access::{as_reader, readable_cte};
use crate::codec::decode;
use crate::tree::linking_part;
use crate::{Authority, Db, DbError, PageAccess, Scope};

impl Db {
    /// The live pages that link to a page and that its reader can see, by id: the first 100, or those that
    /// follow `after`. Nothing says whether there are others.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn backlinks(
        &self,
        page: &PageAccess,
        after: Option<PageId>,
    ) -> Result<PageList, DbError> {
        linking_part(&self.pool, page, after).await
    }

    /// The titles of those of `pages` that the caller can see, in the trash or not, and the names of those of
    /// `people` who are in the workspace. Whoever is missing in the answer is not to be named. The assistant is
    /// told the name of nobody: what it reads goes to a provider, and nobody was asked about that but its
    /// person.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn names(
        &self,
        scope: &Scope,
        pages: &BTreeSet<PageId>,
        people: &BTreeSet<UserId>,
    ) -> Result<Names, DbError> {
        let people = self.names_of_people(scope, people);
        let (pages, people) = tokio::try_join!(self.titles(scope, pages), people)?;
        Ok(Names { pages, people })
    }

    async fn titles(
        &self,
        scope: &Scope,
        pages: &BTreeSet<PageId>,
    ) -> Result<BTreeMap<PageId, PageTitle>, DbError> {
        if pages.is_empty() {
            return Ok(BTreeMap::new());
        }
        let sql = concat!(
            readable_cte!(),
            "SELECT id, title FROM pages WHERE workspace_id = $1 AND id = ANY($5)
                AND access_list_id IN (SELECT id FROM readable)"
        );
        let ids: Vec<Uuid> = pages.iter().map(|page| page.0).collect();
        let rows = as_reader::<(Uuid, String)>(sql, scope).bind(ids);
        let rows = rows.fetch_all(&self.pool).await?.into_iter();
        rows.map(|(id, title)| Ok((PageId(id), decode(title)?)))
            .collect()
    }

    async fn names_of_people(
        &self,
        scope: &Scope,
        people: &BTreeSet<UserId>,
    ) -> Result<BTreeMap<UserId, DisplayName>, DbError> {
        if people.is_empty() || !names_people(scope.authority()) {
            return Ok(BTreeMap::new());
        }
        let ids: Vec<Uuid> = people.iter().map(|person| person.0).collect();
        let rows: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT u.id, u.display_name FROM memberships m JOIN users u ON u.id = m.user_id
              WHERE m.workspace_id = $1 AND m.user_id = ANY($2)",
        )
        .bind(scope.workspace_id().0)
        .bind(ids)
        .fetch_all(&self.pool)
        .await?;
        let rows = rows.into_iter();
        rows.map(|(id, name)| Ok((UserId(id), decode(name)?)))
            .collect()
    }
}

/// Whether somebody with this credential is told what the people of the workspace are called.
fn names_people(authority: Authority) -> bool {
    match authority {
        Authority::Session | Authority::Token(_) => true,
        Authority::Assistant => false,
    }
}
