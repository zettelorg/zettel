//! Who can read and change which page.

mod among;
mod audience;
mod backfill;
mod changed;
mod entries;
mod forest;
mod grants;
mod matrix;
mod named;
mod nearest;
mod orphans;
mod page;
mod restrict;
mod space_access;
mod space_order;
mod spaces;
mod standing;
mod visits;

use anyhow::Result;
use uuid::Uuid;
use zettel_api::{
    AccessLevel, GrantChange, Grantee, NewSpace, PageId, SetGrant, SpaceEdit, SpaceName, SpaceOrder,
};
use zettel_db::{Db, Readers, Scope, WorkspaceSignal};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::Actor;

/// Everything in the workspace that somebody can open, and how far: `space General edit`, then
/// `Plan edit` for a page. Goes through every page there is, so nothing that opens is left out.
pub(crate) async fn sees(test_db: &TestDb, db: &Db, scope: &Scope) -> Result<Vec<String>> {
    let mut seen = Vec::new();
    for space in db.spaces(scope).await? {
        seen.push(format!(
            "space {} {}",
            space.name.as_str(),
            word(space.level)
        ));
    }
    let pages: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, title FROM pages WHERE workspace_id = $1 ORDER BY title, id")
            .bind(scope.workspace_id().0)
            .fetch_all(test_db.pool())
            .await?;
    for (id, title) in pages {
        let found = db.page_access(scope, PageId(id), AccessLevel::View).await;
        if let Ok(access) = found {
            seen.push(format!("{title} {}", word(access.level())));
        }
    }
    Ok(seen)
}

fn word(level: AccessLevel) -> &'static str {
    match level {
        AccessLevel::View => "view",
        AccessLevel::Comment => "comment",
        AccessLevel::Edit => "edit",
        AccessLevel::Full => "full",
    }
}

pub(crate) fn new_space(name: &str, everyone: Option<AccessLevel>) -> Result<NewSpace> {
    Ok(NewSpace {
        name: SpaceName::try_from(name.to_owned())?,
        icon: None,
        everyone,
    })
}

/// Another place among the team spaces, and nothing else.
pub(crate) fn reorder(order: SpaceOrder) -> SpaceEdit {
    SpaceEdit {
        order: Some(order),
        ..SpaceEdit::default()
    }
}

/// That these people may be able to open more or less now.
pub(crate) fn touches(people: &[&Actor]) -> WorkspaceSignal {
    let ids = people.iter().map(|actor| actor.id).collect();
    WorkspaceSignal::AccessChanged(Readers::People(ids))
}

pub(crate) fn person(actor: &Actor) -> Grantee {
    Grantee::User { user_id: actor.id }
}

pub(crate) fn set(grantee: Grantee, level: AccessLevel) -> SetGrant {
    let change = GrantChange::Set { level };
    SetGrant { grantee, change }
}

pub(crate) fn remove(grantee: Grantee) -> SetGrant {
    let change = GrantChange::Remove;
    SetGrant { grantee, change }
}
