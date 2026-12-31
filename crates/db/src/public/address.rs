//! The address of a public link, kept so that it can be shown again.
//!
//! A visitor is found by the hash of the secret in the address, and nothing else is needed for that. Beside it
//! the secret itself is stored for the moment when somebody with full access to the page asks for the address
//! again: sealed on a server that has a secret key, and as it is on one that has none.
//!
//! **Every statement that names the columns `address_sealed` and `address_plain` is in this file**, and what is
//! kept leaves the crate by two functions: [`Db::show_public_link_address`], for the one route that shows an
//! address again, and [`Db::inspect_link_addresses`], for `zettel verify`. `tests/db/public/sealed.rs` reads the
//! sources to keep it so. No list, no export and no search has it, and no `Debug` shows it.

use std::fmt;

use sqlx::FromRow;
use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    ApiErrorCode, PageId, PublicLinkId, PublicLinkSecret, PublicLinkSettings, WorkspaceId,
};

use super::manage::{MANAGING, good_links};
use super::switch::require_on;
use crate::inspect::Walk;
use crate::steps::statement;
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
    /// By a server with a secret key.
    Sealed(SealedAddress),
    /// By a server without one.
    Plain(PublicLinkSecret),
    /// Nothing. It was shown when it was made, by a version that kept none.
    ShownOnce,
}

impl KeptAddress {
    fn stored(sealed: Option<Vec<u8>>, plain: Option<String>) -> Result<Self, DbError> {
        match (sealed, plain) {
            (None, None) => Ok(Self::ShownOnce),
            (Some(sealed), None) => {
                let sealed = SealedAddress::new(sealed);
                sealed.map(Self::Sealed).ok_or_else(|| {
                    DbError::Internal(anyhow::anyhow!("a sealed address of another length"))
                })
            }
            (None, Some(plain)) => {
                let plain = PublicLinkSecret::try_from(plain);
                plain.map(Self::Plain).map_err(|error| {
                    DbError::Internal(anyhow::Error::new(error).context("the address of a link"))
                })
            }
            (Some(_), Some(_)) => Err(DbError::Internal(anyhow::anyhow!(
                "an address that is kept twice"
            ))),
        }
    }

    /// For `address_sealed` and `address_plain`.
    fn to_store(&self) -> (Option<Vec<u8>>, Option<String>) {
        match self {
            Self::Sealed(sealed) => (Some(sealed.as_bytes().to_vec()), None),
            Self::Plain(secret) => (None, Some(secret.expose().to_owned())),
            Self::ShownOnce => (None, None),
        }
    }
}

/// `is_kept` of a link `l`: whether anything is stored of its address to show it again.
macro_rules! is_kept {
    () => {
        "(l.address_sealed IS NOT NULL OR l.address_plain IS NOT NULL) AS is_kept"
    };
}
pub(super) use is_kept;

/// A new address for one link: the hash that its visitors are found by, and what is kept of it to show it again.
/// The server makes both from one secret, in one place, and what it seals is sealed for this link and no other.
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

impl StoredAddress {
    /// Whether it takes the secret key of the server to read it.
    #[must_use]
    pub fn is_sealed(&self) -> bool {
        matches!(self.kept, KeptAddress::Sealed(_))
    }
}

/// What came of asking for the address of a link again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskedAddress {
    /// It is given out, and the log of the workspace says so. Only [`Db::show_public_link_address`] makes one.
    Given(PublicLinkSecret),
    /// Nobody has got anything.
    Closed(ClosedAddress),
}

/// Why a server cannot show the address of a link.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClosedAddress {
    /// Nothing is kept of it.
    NotKept,
    /// It is sealed, and this server has no secret key.
    NoKey,
    /// It does not open with the secret key of this server. It was sealed with another one, or its bytes are
    /// damaged: the two look the same.
    AnotherKey,
    /// It opens with the secret key, and is not the address of the link: no other key helps.
    DamagedSealed,
    /// It is stored as it is, and is not the address of the link: it never had anything to do with a key.
    DamagedPlain,
}

/// How a server opens what is stored of an address.
pub type OpenAddress<'a> =
    &'a (dyn Fn(&StoredAddress) -> Result<PublicLinkSecret, ClosedAddress> + Sync);

/// What was looked at in one part of the way through all links.
#[derive(Debug, Clone, Default)]
pub struct InspectedAddresses {
    /// How many links there were.
    pub looked_at: u64,
    /// Those whose address is kept.
    pub kept: Vec<StoredAddress>,
}

#[derive(FromRow)]
struct StoredRow {
    workspace_id: Uuid,
    id: Uuid,
    page_id: Uuid,
    secret_sha256: Vec<u8>,
    address_sealed: Option<Vec<u8>>,
    address_plain: Option<String>,
}

impl StoredRow {
    fn read(self) -> Result<StoredAddress, DbError> {
        let hash = SecretHash::stored(&self.secret_sha256);
        Ok(StoredAddress {
            place: LinkPlace {
                workspace: WorkspaceId(self.workspace_id),
                link: PublicLinkId(self.id),
            },
            page: PageId(self.page_id),
            hash: hash
                .ok_or_else(|| DbError::Internal(anyhow::anyhow!("a hash of another length")))?,
            kept: KeptAddress::stored(self.address_sealed, self.address_plain)?,
        })
    }
}

/// Stores a new link of `page` with its address. The caller keeps it.
pub(super) async fn insert(
    tx: &mut WorkspaceTx,
    page: PageId,
    settings: &PublicLinkSettings,
    address: &NewAddress,
) -> Result<(), DbError> {
    let link = address.link_in(tx)?;
    let (sealed, plain) = address.kept.to_store();
    sqlx::query(
        "INSERT INTO public_links (workspace_id, id, page_id, secret_sha256, address_sealed, address_plain, name, shows,
                                   ends_at, made_by, kept_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $10)",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(link.0)
    .bind(page.0)
    .bind(address.hash.as_bytes().to_vec())
    .bind(sealed)
    .bind(plain)
    .bind(settings.name.as_ref().map(|name| name.as_str().to_owned()))
    .bind(settings.shows.as_str())
    .bind(settings.ends_at.map(OffsetDateTime::from))
    .bind(tx.scope().user_id().0)
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// Gives a link of `page` another address. What was kept of the old
/// one goes with its hash: the two are never of different secrets.
pub(super) async fn replace(
    tx: &mut WorkspaceTx,
    page: PageId,
    address: &NewAddress,
) -> Result<(), DbError> {
    let link = address.link_in(tx)?;
    let (sealed, plain) = address.kept.to_store();
    sqlx::query(
        "UPDATE public_links SET secret_sha256 = $4, address_sealed = $5, address_plain = $6
          WHERE workspace_id = $1 AND page_id = $2 AND id = $3",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(page.0)
    .bind(link.0)
    .bind(address.hash.as_bytes().to_vec())
    .bind(sealed)
    .bind(plain)
    .execute(tx.conn())
    .await?;
    Ok(())
}

impl Db {
    /// The address of a link, for somebody with full access to its page who asks to see it again. **The only way by
    /// which a kept address leaves for a request.** It decides under the lock of the workspace, and has the server
    /// `open` what is stored there: so an address that is given out always has its line in the log, in the same
    /// transaction, and one that does not open has none.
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
        open: OpenAddress<'_>,
    ) -> Result<AskedAddress, DbError> {
        // A link that has ended goes for good first, in a transaction of its own: asking for its address is
        // refused, and what a refused transaction took away would come back with it.
        self.end_dead_links_of(scope.workspace_id()).await;
        retry(|| self.show_public_link_address_once(scope, page, link, open)).await
    }

    async fn show_public_link_address_once(
        &self,
        scope: &Scope,
        page: PageId,
        link: PublicLinkId,
        open: OpenAddress<'_>,
    ) -> Result<AskedAddress, DbError> {
        scope.require_person()?;
        let mut tx = self.write_in(scope).await?;
        tx.live_page(page, MANAGING).await?;
        require_on(&mut tx).await?;
        // One that has ended since then is not found here either.
        good_links(&mut tx, page).await?;
        let row: Option<StoredRow> = sqlx::query_as(
            "SELECT workspace_id, id, page_id, secret_sha256, address_sealed, address_plain FROM public_links
              WHERE workspace_id = $1 AND page_id = $2 AND id = $3",
        )
        .bind(scope.workspace_id().0)
        .bind(page.0)
        .bind(link.0)
        .fetch_optional(tx.conn())
        .await?;
        let stored = row.ok_or(NO_LINK)?.read()?;
        let asked = match open(&stored) {
            Ok(secret) => {
                tx.audit(&WorkspaceAudit::PublicLinkAddressShown { page, link })
                    .await?;
                AskedAddress::Given(secret)
            }
            Err(why) => AskedAddress::Closed(why),
        };
        tx.commit().await?;
        Ok(asked)
    }

    /// The next links on this way, up to `limit` of them, with what is kept of their addresses. `None` at the
    /// end of the way. For `zettel verify`, which asks whether each is still the address of its link, and has
    /// nobody signed in. Links that have ended and are not taken away yet are among them.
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
            "SELECT workspace_id, id, page_id, secret_sha256, address_sealed, address_plain FROM public_links
              WHERE (workspace_id, id) > ($1, $2) AND workspace_id <= $3
              ORDER BY workspace_id, id LIMIT $4",
        )
        .bind(walk.after.0)
        .bind(walk.after.1)
        .bind(walk.last_workspace)
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await?;
        let Some(last) = rows.last() else {
            return Ok(None);
        };
        walk.after = (last.workspace_id, last.id);
        let looked_at = rows.len() as u64;
        let all = rows.into_iter().map(StoredRow::read);
        let mut kept = all.collect::<Result<Vec<_>, _>>()?;
        kept.retain(|address| address.kept != KeptAddress::ShownOnce);
        Ok(Some(InspectedAddresses { looked_at, kept }))
    }

    /// Stores the same address once more, sealed with another key of the server, where `was` still is and still of the same
    /// secret. Says whether it was there: the link may have a new address, or have ended. The hash by which visitors are found
    /// stays, so whoever has the address notices nothing. One that is stored as it is stays so.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn store_link_address_again(
        &self,
        was: &StoredAddress,
        now: &SealedAddress,
    ) -> Result<bool, DbError> {
        let KeptAddress::Sealed(sealed) = &was.kept else {
            return Ok(false);
        };
        let stored = sqlx::query(
            "UPDATE public_links SET address_sealed = $5
              WHERE workspace_id = $1 AND id = $2 AND secret_sha256 = $3 AND address_sealed = $4",
        )
        .bind(was.place.workspace.0)
        .bind(was.place.link.0)
        .bind(was.hash.as_bytes().to_vec())
        .bind(sealed.as_bytes())
        .bind(now.as_bytes());
        let stored = statement(stored.execute(&self.pool)).await?;
        Ok(stored.rows_affected() == 1)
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
            assert!(KeptAddress::stored(Some(vec![7; other]), None).is_err());
        }
        assert_eq!(
            KeptAddress::stored(None, None).unwrap(),
            KeptAddress::ShownOnce
        );
    }

    #[test]
    fn a_plain_address_is_not_shown_either_and_is_never_kept_beside_a_sealed_one() {
        let secret = PublicLinkSecret::from_bytes(&[7; 32]);
        let plain = || Some(secret.expose().to_owned());
        let kept = KeptAddress::stored(None, plain()).unwrap();
        assert_eq!(kept, KeptAddress::Plain(secret.clone()));
        assert!(!format!("{kept:?}").contains(secret.expose()));
        assert_eq!(kept.to_store(), (None, plain()));
        assert!(KeptAddress::stored(None, Some("ab".to_owned())).is_err());
        let sealed = Some(vec![7; SealedAddress::BYTES]);
        assert!(KeptAddress::stored(sealed, plain()).is_err());
    }
}
