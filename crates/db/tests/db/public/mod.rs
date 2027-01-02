//! Public links: how they end, who answers for them, and what the people of a workspace see of them. What a
//! visitor reads is tested where they ask for it, in `crates/server/tests/http/public`.

mod beside;
mod consent;
mod ends;
mod kept;
mod lost;
mod read;
mod rests;
mod sealed;
mod several;
mod told;
mod values;

use anyhow::{Context as _, Result};
use zettel_api::{
    ApiErrorCode, PageId, PublicLink, PublicLinkEdit, PublicLinkId, PublicLinkSecret,
    PublicLinkSettings, PublicReach,
};
use zettel_db::public::{
    ClosedAddress, KeptAddress, LinkPlace, LinksOfPage, NewAddress, StoredAddress, Visitor,
};
use zettel_db::{Db, DbError, Scope, SecretHash};
use zettel_test_support::TestDb;

use crate::support::refused_as;

pub(super) type Hash = SecretHash<PublicLinkSecret>;

/// With the pages below, without a name and without an end.
pub(super) const FOR_EVER: PublicLinkSettings = PublicLinkSettings {
    name: None,
    shows: PublicReach::PageAndBelow,
    ends_at: None,
};

/// For the page alone.
pub(super) const ALONE: PublicLinkSettings = PublicLinkSettings {
    shows: PublicReach::Page,
    ..FOR_EVER
};

/// An address that nobody else has for the link `link` of the workspace of `scope`, with `kept` of it, and what
/// its visitors are found by.
pub(super) fn address_with(
    scope: &Scope,
    link: PublicLinkId,
    kept: KeptAddress,
) -> (NewAddress, Hash) {
    let mut bytes = [0; 32];
    bytes[..16].copy_from_slice(PublicLinkId::generate().0.as_bytes());
    let hash = SecretHash::of(&PublicLinkSecret::from_bytes(&bytes));
    let workspace = scope.workspace_id();
    let place = LinkPlace { workspace, link };
    (NewAddress::new(place, hash, kept), hash)
}

/// Opens what is kept as a server would: the secret of a sealed one has the byte that the tests seal it as.
pub(super) fn opened(stored: &StoredAddress) -> Result<PublicLinkSecret, ClosedAddress> {
    match &stored.kept {
        KeptAddress::Sealed(sealed) => {
            let byte = sealed.as_bytes().first();
            let byte = byte.ok_or(ClosedAddress::DamagedSealed)?;
            Ok(PublicLinkSecret::from_bytes(&[*byte; 32]))
        }
        KeptAddress::Plain(secret) => Ok(secret.clone()),
        KeptAddress::ShownOnce => Err(ClosedAddress::NotKept),
    }
}

/// The change that makes a link so, whatever is there.
pub(super) fn to(settings: &PublicLinkSettings) -> PublicLinkEdit {
    settings.clone().into()
}

/// The same with nothing kept, as a version made it that kept none.
pub(super) fn address(scope: &Scope, link: PublicLinkId) -> (NewAddress, Hash) {
    address_with(scope, link, KeptAddress::ShownOnce)
}

/// An address for a link that is not there yet.
pub(super) fn new_address(scope: &Scope) -> NewAddress {
    address(scope, PublicLinkId::generate()).0
}

pub(super) async fn publish_as(
    db: &Db,
    scope: &Scope,
    page: PageId,
    settings: &PublicLinkSettings,
) -> Result<(PublicLink, Hash)> {
    let (address, hash) = address(scope, PublicLinkId::generate());
    let link = db
        .create_public_link(scope, page, settings, &address)
        .await?;
    Ok((link, hash))
}

pub(super) async fn publish(db: &Db, scope: &Scope, page: PageId) -> Result<(PublicLink, Hash)> {
    publish_as(db, scope, page, &FOR_EVER).await
}

/// Ends every link of a page.
pub(super) async fn end_all(db: &Db, scope: &Scope, page: PageId) -> Result<(), DbError> {
    db.revoke_public_links(scope, page, LinksOfPage::All).await
}

/// Ends one.
pub(super) async fn end(
    db: &Db,
    scope: &Scope,
    page: PageId,
    link: &PublicLink,
) -> Result<(), DbError> {
    db.revoke_public_links(scope, page, LinksOfPage::One(link.id))
        .await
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
