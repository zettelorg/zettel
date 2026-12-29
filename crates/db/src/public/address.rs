//! The address of a public link, kept so that it can be shown again.
//!
//! A visitor is found by the hash of the secret in the address, and nothing else is needed for that. Beside it
//! the secret is stored sealed, with a key that is not in the database, for the one moment when somebody with
//! full access to the page asks for the address again.
//!
//! **Every statement that names the column `address_sealed` is in this file**, and a sealed address leaves the
//! crate by two functions: [`Db::show_public_link_address`], for the one route that shows an address again, and
//! [`Db::inspect_link_addresses`], for `zettel verify`. `tests/db/public/sealed.rs` reads the sources to keep it so.
//! No list, no export and no search has it, and its type has neither a `Serialize` nor a `Debug` that shows it.

use std::fmt;

use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    ApiErrorCode, PageId, PublicLinkAddress, PublicLinkId, PublicLinkSecret, PublicLinkSettings,
    WorkspaceId,
};

use super::manage::{MANAGING, good_links};
use super::switch::require_on;
use crate::inspect::Walk;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Refusal, Scope, SecretHash, WorkspaceAudit};

/// For a link that is not there, or is another page's. Ended, never made and somebody else's are the same.
pub(super) const NO_LINK: Refusal =
    Refusal::new(ApiErrorCode::NotFound, "this page has no such public link");

/// The secret of an address as the server has sealed it: a nonce, the ciphertext and its tag. Nothing here can
/// open one, and no open secret has this type.
#[derive(Clone, PartialEq, Eq)]
pub struct SealedAddress(Vec<u8>);

impl SealedAddress {
    /// How long every one is. The table refuses another length.
    pub const BYTES: usize = 92;

    /// For the vault of the server, which is where an address is sealed. `None` for what cannot be one.
    #[must_use]
    pub fn new(sealed: Vec<u8>) -> Option<Self> {
        (sealed.len() == Self::BYTES).then_some(Self(sealed))
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// Whoever has the secret key of the server can open it, so it is in no log either.
impl fmt::Debug for SealedAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SealedAddress(..)")
    }
}

/// What is stored of an address beside the hash of its secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeptAddress {
    Sealed(SealedAddress),
    /// Nothing. It was shown when it was made: by a version that kept none, or on a server without a secret key.
    ShownOnce,
}

impl KeptAddress {
    fn stored(sealed: Option<Vec<u8>>) -> Result<Self, DbError> {
        match sealed {
            None => Ok(Self::ShownOnce),
            Some(sealed) => SealedAddress::new(sealed).map(Self::Sealed).ok_or_else(|| {
                DbError::Internal(anyhow::anyhow!("a sealed address of another length"))
            }),
        }
    }

    fn to_store(&self) -> Option<&[u8]> {
        match self {
            Self::Sealed(sealed) => Some(sealed.as_bytes()),
            Self::ShownOnce => None,
        }
    }
}

/// Whether this server can show an address again. It can with a secret key, which seals each new one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressKeeping {
    Kept,
    /// It has no secret key. What an earlier one sealed stays where it is, and opens for nobody.
    ShownOnce,
}

impl AddressKeeping {
    /// **What a link has of its address to show**, for everybody who is told about a link. `is_sealed` is whether
    /// something is stored for it.
    pub(super) fn of(self, is_sealed: bool) -> PublicLinkAddress {
        match (self, is_sealed) {
            (Self::Kept, true) => PublicLinkAddress::Kept,
            (Self::Kept, false) | (Self::ShownOnce, _) => PublicLinkAddress::ShownOnce,
        }
    }
}

/// `is_sealed` of a link `l`, for [`AddressKeeping::of`].
macro_rules! is_sealed {
    () => {
        "l.address_sealed IS NOT NULL AS is_sealed"
    };
}
pub(super) use is_sealed;

/// A new address for one link: the hash that its visitors are found by, and what is kept of it to show it again.
/// The server makes both from one secret, in one place, and seals what it keeps for this link and no other.
#[derive(Debug, Clone)]
pub struct NewAddress {
    place: LinkPlace,
    hash: SecretHash<PublicLinkSecret>,
    kept: KeptAddress,
}

impl NewAddress {
    #[must_use]
    pub fn new(place: LinkPlace, hash: SecretHash<PublicLinkSecret>, kept: KeptAddress) -> Self {
        Self { place, hash, kept }
    }

    /// The link that it is the address of.
    #[must_use]
    pub fn link(&self) -> PublicLinkId {
        self.place.link
    }

    /// What visitors are found by.
    #[must_use]
    pub fn hash(&self) -> &SecretHash<PublicLinkSecret> {
        &self.hash
    }

    /// What the server has kept of it, as it gave it.
    #[must_use]
    pub fn kept(&self) -> &KeptAddress {
        &self.kept
    }

    /// The link, for a transaction in the workspace that the address was made for. What is sealed opens only
    /// in the row that it was sealed for, so it is stored in no other.
    fn link_in(&self, tx: &WorkspaceTx) -> Result<PublicLinkId, DbError> {
        if self.place.workspace == tx.scope().workspace_id() {
            Ok(self.place.link)
        } else {
            Err(DbError::Internal(anyhow::anyhow!(
                "an address of a link in another workspace"
            )))
        }
    }
}

/// Which link an address is of. An address is sealed for one, and opens for no other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkPlace {
    pub workspace: WorkspaceId,
    pub link: PublicLinkId,
}

/// What is stored of the address of one link: all that it takes to open it, and to know that it is the address
/// that visitors are found by.
#[derive(Debug, Clone)]
pub struct StoredAddress {
    pub place: LinkPlace,
    /// The page that the link is of.
    pub page: PageId,
    pub hash: SecretHash<PublicLinkSecret>,
    pub kept: KeptAddress,
}

/// What was looked at in one part of the way through all links.
#[derive(Debug, Clone, Default)]
pub struct InspectedAddresses {
    /// How many links there were.
    pub looked_at: u64,
    /// Those that have something sealed.
    pub sealed: Vec<StoredAddress>,
}

type StoredRow = (Uuid, Uuid, Uuid, Vec<u8>, Option<Vec<u8>>);

fn stored((workspace, link, page, hash, sealed): StoredRow) -> Result<StoredAddress, DbError> {
    let hash = SecretHash::stored(&hash);
    Ok(StoredAddress {
        place: LinkPlace {
            workspace: WorkspaceId(workspace),
            link: PublicLinkId(link),
        },
        page: PageId(page),
        hash: hash.ok_or_else(|| DbError::Internal(anyhow::anyhow!("a hash of another length")))?,
        kept: KeptAddress::stored(sealed)?,
    })
}

/// Stores a new link of `page` with its address. The caller keeps it.
pub(super) async fn insert(
    tx: &mut WorkspaceTx,
    page: PageId,
    settings: &PublicLinkSettings,
    address: &NewAddress,
) -> Result<(), DbError> {
    let link = address.link_in(tx)?;
    sqlx::query(
        "INSERT INTO public_links (workspace_id, id, page_id, secret_sha256, address_sealed, name, shows, ends_at,
                                   made_by, kept_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $9)",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(link.0)
    .bind(page.0)
    .bind(address.hash.as_bytes().to_vec())
    .bind(address.kept.to_store().map(<[u8]>::to_vec))
    .bind(settings.name.as_ref().map(|name| name.as_str().to_owned()))
    .bind(settings.shows.as_str())
    .bind(settings.ends_at.map(OffsetDateTime::from))
    .bind(tx.scope().user_id().0)
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// Gives a link of `page` another address, and puts it into the hands of the caller. What was kept of the old
/// one goes with its hash: the two are never of different secrets.
pub(super) async fn replace(
    tx: &mut WorkspaceTx,
    page: PageId,
    address: &NewAddress,
) -> Result<(), DbError> {
    let link = address.link_in(tx)?;
    sqlx::query(
        "UPDATE public_links SET secret_sha256 = $4, address_sealed = $5, kept_by = $6
          WHERE workspace_id = $1 AND page_id = $2 AND id = $3",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(page.0)
    .bind(link.0)
    .bind(address.hash.as_bytes().to_vec())
    .bind(address.kept.to_store().map(<[u8]>::to_vec))
    .bind(tx.scope().user_id().0)
    .execute(tx.conn())
    .await?;
    Ok(())
}

impl Db {
    /// The same handle for a server that can show the address of a link again, or cannot.
    #[must_use]
    pub fn with_link_addresses(self, addresses: AddressKeeping) -> Self {
        Self { addresses, ..self }
    }

    /// What is stored of the address of a link, for somebody with full access to its page who asks to see it
    /// again. **The only way by which a sealed address leaves for a request.** It decides under the lock of the
    /// workspace, and writes down that the address was shown, because that hands out a secret: a line for each
    /// time that something sealed is given to a server that can open it.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_PAGE`], [`Refusal::LEVEL_TOO_LOW`] below full access, [`Refusal::PAGE_TRASHED`], and
    /// `not_found` for a link that the page does not have, or that has ended. [`Refusal::PUBLIC_LINKS_OFF`] if
    /// there are none here. Refuses whoever is no person at a browser. Otherwise fails if a query fails.
    pub async fn show_public_link_address(
        &self,
        scope: &Scope,
        page: PageId,
        link: PublicLinkId,
    ) -> Result<StoredAddress, DbError> {
        // A link that has ended goes for good first, in a transaction of its own: asking for its address is
        // refused, and what a refused transaction took away would come back with it.
        self.end_dead_links_of(scope.workspace_id()).await;
        retry(|| self.show_public_link_address_once(scope, page, link)).await
    }

    async fn show_public_link_address_once(
        &self,
        scope: &Scope,
        page: PageId,
        link: PublicLinkId,
    ) -> Result<StoredAddress, DbError> {
        scope.require_person()?;
        let mut tx = self.write_in(scope).await?;
        tx.live_page(page, MANAGING).await?;
        require_on(&mut tx).await?;
        // One that has ended since then is not found here either.
        good_links(&mut tx, page, self.addresses).await?;
        let row: Option<StoredRow> = sqlx::query_as(
            "SELECT workspace_id, id, page_id, secret_sha256, address_sealed FROM public_links
              WHERE workspace_id = $1 AND page_id = $2 AND id = $3",
        )
        .bind(scope.workspace_id().0)
        .bind(page.0)
        .bind(link.0)
        .fetch_optional(tx.conn())
        .await?;
        let address = stored(row.ok_or(NO_LINK)?)?;
        let is_sealed = matches!(address.kept, KeptAddress::Sealed(_));
        let shown = match self.addresses.of(is_sealed) {
            PublicLinkAddress::Kept => {
                tx.audit(&WorkspaceAudit::PublicLinkAddressShown { page, link })
                    .await?;
                address
            }
            // Nothing sealed leaves for a server that cannot open it.
            PublicLinkAddress::ShownOnce => StoredAddress {
                kept: KeptAddress::ShownOnce,
                ..address
            },
        };
        tx.commit().await?;
        Ok(shown)
    }

    /// The next links on this way, up to `limit` of them, with what is sealed of their addresses. `None` at the
    /// end of the way. For `zettel verify`, which asks whether the secret key of the server still opens each,
    /// and has nobody signed in. Links that have ended and are not taken away yet are among them.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn inspect_link_addresses(
        &self,
        walk: &mut Walk,
        limit: u32,
    ) -> Result<Option<InspectedAddresses>, DbError> {
        let rows: Vec<StoredRow> = sqlx::query_as(
            "SELECT workspace_id, id, page_id, secret_sha256, address_sealed FROM public_links
              WHERE (workspace_id, id) > ($1, $2) AND workspace_id <= $3
              ORDER BY workspace_id, id LIMIT $4",
        )
        .bind(walk.after.0)
        .bind(walk.after.1)
        .bind(walk.last_workspace)
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await?;
        let Some((workspace, link, ..)) = rows.last() else {
            return Ok(None);
        };
        walk.after = (*workspace, *link);
        let looked_at = rows.len() as u64;
        let all = rows.into_iter().map(stored);
        let all = all.collect::<Result<Vec<_>, _>>()?;
        let sealed = all.into_iter();
        let sealed = sealed.filter(|address| matches!(address.kept, KeptAddress::Sealed(_)));
        Ok(Some(InspectedAddresses {
            looked_at,
            sealed: sealed.collect(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sealed_address_is_not_shown_and_has_one_length() {
        let sealed = SealedAddress::new(vec![7; SealedAddress::BYTES]).unwrap();
        assert_eq!(format!("{sealed:?}"), "SealedAddress(..)");
        let kept = KeptAddress::Sealed(sealed);
        assert_eq!(format!("{kept:?}"), "Sealed(SealedAddress(..))");
        for other in [0, SealedAddress::BYTES - 1, SealedAddress::BYTES + 1] {
            assert_eq!(SealedAddress::new(vec![7; other]), None, "{other}");
            assert!(KeptAddress::stored(Some(vec![7; other])).is_err());
        }
        assert_eq!(KeptAddress::stored(None).unwrap(), KeptAddress::ShownOnce);
    }

    /// Without a secret key nothing can be shown, whatever is stored.
    #[test]
    fn only_what_is_sealed_on_a_server_with_a_key_can_be_shown_again() {
        use PublicLinkAddress::{Kept, ShownOnce};
        assert_eq!(AddressKeeping::Kept.of(true), Kept);
        assert_eq!(AddressKeeping::Kept.of(false), ShownOnce);
        assert_eq!(AddressKeeping::ShownOnce.of(true), ShownOnce);
        assert_eq!(AddressKeeping::ShownOnce.of(false), ShownOnce);
    }
}
