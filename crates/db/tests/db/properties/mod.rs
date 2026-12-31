//! Properties, their options and what pages have of them.

mod manage;
mod many_writers;
mod names;
mod options;
mod undo;
mod values;

use anyhow::Result;
use serde_json::{Value, json};
use zettel_api::{ChangeValues, PageId, ValueEdit};
use zettel_db::{Db, PageAccess, Scope};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{DatabaseWorld, PageWorld, World};

use crate::support::{scope, world};

/// Workspace `a` with its databases, and people at a browser.
pub(crate) struct Stage {
    pub(crate) test_db: TestDb,
    pub(crate) world: World,
    pub(crate) db: Db,
    pub(crate) pages: PageWorld,
    pub(crate) made: DatabaseWorld,
    pub(crate) owner: Scope,
    pub(crate) admin: Scope,
    pub(crate) member: Scope,
    pub(crate) guest: Scope,
}

impl Stage {
    pub(crate) async fn new() -> Result<Self> {
        let (test_db, world, db) = world().await?;
        let a = &world.a;
        let pages = PageWorld::create(&test_db, a).await?;
        let made = DatabaseWorld::create(&test_db, a, &pages).await?;
        Ok(Self {
            owner: scope(&db, &a.owner, a.id).await?,
            admin: scope(&db, &a.admin, a.id).await?,
            member: scope(&db, &a.member, a.id).await?,
            guest: scope(&db, &a.guest, a.id).await?,
            test_db,
            world,
            db,
            pages,
            made,
        })
    }

    pub(crate) async fn end(self) -> Result<()> {
        self.db.close().await;
        self.test_db.close().await
    }

    /// Whether somebody can view a page, with the proof of it.
    pub(crate) async fn access(&self, reader: &Scope, page: PageId) -> Result<PageAccess> {
        let access = self
            .db
            .page_access(reader, page, zettel_api::AccessLevel::View);
        Ok(access.await?)
    }

    /// What a page has of its properties for this reader, by name, as an answer says it. `null` for none.
    pub(crate) async fn values(&self, reader: &Scope, page: PageId) -> Result<Value> {
        let access = self.access(reader, page).await?;
        let all = self.db.page_properties(&access).await?.items;
        let all = all.into_iter().map(|property| {
            let value = serde_json::to_value(property.value)?;
            anyhow::Ok((String::from(property.name), value))
        });
        Ok(Value::Object(all.collect::<Result<_>>()?))
    }

    /// The rows of a table as text, each on a line of its own.
    pub(crate) async fn stored(&self, sql: &'static str) -> Result<Vec<String>> {
        let rows = self.test_db.texts(sql, &[]).await?;
        Ok(rows.into_iter().flatten().collect())
    }
}

/// The changes that a request says.
pub(crate) fn edits(body: Value) -> Result<Vec<ValueEdit>> {
    let change: ChangeValues = serde_json::from_value(body)?;
    Ok(change.read()?)
}

/// These are the values from then on.
pub(crate) fn set(values: Value) -> Result<Vec<ValueEdit>> {
    edits(json!({ "values": values }))
}
