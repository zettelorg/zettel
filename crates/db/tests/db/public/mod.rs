//! Public links: how they end, who answers for them, and what the people of a workspace see of them. What a
//! visitor reads is tested where they ask for it, in `crates/server/tests/http/public`.

mod consent;
mod ends;
mod kept;
mod lost;
mod told;

use anyhow::{Context as _, Result};
use zettel_api::{
    ApiErrorCode, PageId, PublicLink, PublicLinkId, PublicLinkSecret, PublicLinkSettings,
    PublicReach,
};
use zettel_db::public::Visitor;
use zettel_db::{Db, DbError, Scope, SecretHash};
use zettel_test_support::TestDb;

use crate::support::refused_as;

pub(super) type Hash = SecretHash<PublicLinkSecret>;

/// With the pages below, and without an end.
pub(super) const FOR_EVER: PublicLinkSettings = PublicLinkSettings {
    shows: PublicReach::PageAndBelow,
    ends_at: None,
};

/// A secret that nobody else has.
pub(super) fn secret() -> Hash {
    let mut bytes = [0; 32];
    bytes[..16].copy_from_slice(PublicLinkId::generate().0.as_bytes());
    SecretHash::of(&PublicLinkSecret::from_bytes(&bytes))
}

pub(super) async fn publish(db: &Db, scope: &Scope, page: PageId) -> Result<(PublicLink, Hash)> {
    let secret = secret();
    let link = db
        .create_public_link(scope, page, FOR_EVER, &secret)
        .await?;
    Ok((link, secret))
}

/// Whoever opens a link; `None` if they are told that it is not valid.
pub(super) async fn visitor(db: &Db, secret: &Hash) -> Result<Option<Visitor>> {
    match db.visitor(secret).await {
        Ok(visitor) => Ok(Some(visitor)),
        Err(refused) => {
            let code = refused_as::<()>(Err(refused));
            anyhow::ensure!(code == Some(ApiErrorCode::LinkInvalid), "{code:?}");
            Ok(None)
        }
    }
}

/// The lines of the log about public links, `actor action detail`, with `-` for nobody.
pub(super) async fn log(db: &TestDb) -> Result<Vec<String>> {
    let lines =
        "SELECT concat_ws(' ', coalesce(u.display_name, '-'), l.action, l.detail) FROM audit_log l
                   LEFT JOIN users u ON u.id = l.actor_id
                  WHERE l.action LIKE 'public\\_link%' ORDER BY l.id";
    Ok(db.texts(lines, &[]).await?.into_iter().flatten().collect())
}

/// What a query for a visitor answers after its link has gone.
pub(super) fn is_no_page<T>(result: Result<T, DbError>) -> bool {
    refused_as(result) == Some(ApiErrorCode::NotFound)
}

/// The title of the first page that a link shows.
pub(super) async fn title(db: &Db, secret: &Hash) -> Result<String> {
    let visitor = visitor(db, secret).await?.context("it does not work")?;
    let first = db.visited_page(&visitor, visitor.page_id()).await?;
    Ok(first.page.title.as_str().to_owned())
}
