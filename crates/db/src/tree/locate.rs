//! Finding a page for somebody, with what they may do with it. [`PageAccess`] is for reading; to change
//! something, see `locked.rs`.

use std::collections::BTreeMap;

use anyhow::anyhow;
use sqlx::postgres::PgRow;
use sqlx::{FromRow, PgExecutor, Row as _};
use uuid::Uuid;
use zettel_api::{AccessLevel, AccessListId, ApiErrorCode, PageId, ParentRef, Placement, SpaceId};

use crate::access::{PageList, as_reader, lists_around, readable_cte};
use crate::codec::{decode, uuids};
use crate::scope::is_let_in;
use crate::{Db, DbError, NamedChange, Refusal, Scope};

impl Refusal {
    /// For a page that does not exist, one in another workspace and one the caller cannot see: they must
    /// not be told apart.
    pub const NO_PAGE: Self = Self::new(ApiErrorCode::NotFound, "no such page");

    /// The same for a space.
    pub const NO_SPACE: Self = Self::new(ApiErrorCode::NotFound, "no such space");

    /// For someone who can see a page or a space, but may not do this with it.
    pub const LEVEL_TOO_LOW: Self =
        Self::new(ApiErrorCode::Forbidden, "your access does not allow this");

    pub const PAGE_TRASHED: Self =
        Self::new(ApiErrorCode::PageTrashed, "this page is in the trash");

    pub const NOT_IN_TRASH: Self =
        Self::new(ApiErrorCode::Conflict, "this page is not in the trash");
}

/// The pages `$which` as their reader finds them, if they do: what follows [`readable_cte`].
macro_rules! found_pages {
    ($which:literal) => {
        concat!(
            "SELECT p.id, p.space_id, p.parent_id, p.access_list_id, own.id AS own_list, own.inherits_from,
                p.trash_root_id, r.level, space_list.id IS NOT NULL AS space_is_readable,
                above_list.id IS NOT NULL AS parent_is_readable
           FROM pages p JOIN readable r ON r.id = p.access_list_id
           LEFT JOIN access_lists own ON own.workspace_id = $1 AND own.page_id = p.id
           LEFT JOIN access_lists dl
             ON dl.workspace_id = $1 AND dl.space_id = p.space_id AND dl.page_id IS NULL
           LEFT JOIN readable space_list ON space_list.id = dl.id
           LEFT JOIN pages above ON above.workspace_id = $1 AND above.id = p.parent_id
           LEFT JOIN readable above_list ON above_list.id = above.access_list_id
          WHERE p.workspace_id = $1 AND p.id = ",
            $which
        )
    };
}

/// The page `$5` as its reader finds it, if they do.
const PAGE: &str = concat!(readable_cte!(among lists_around!("$5")), found_pages!("$5"));

/// Each of the pages `$5` as its reader finds it, if they do.
const PAGES: &str = concat!(
    readable_cte!(among lists_around!("ANY($5)")),
    found_pages!("ANY($5)")
);

/// The same, and with it whether what the reader came in with is good still, and their role now. It has one
/// row whatever there is: the page is in it if they can read it. `$6` and `$7` are what they came in with.
const PAGE_AGAIN: &str = concat!(
    readable_cte!(among lists_around!("$5")),
    ", found AS (",
    found_pages!("$5"),
    ") SELECT ",
    is_let_in!("$6", "$7"),
    " AS is_let_in, (SELECT role FROM me) AS role, found.*
        FROM (SELECT 1) one LEFT JOIN found ON TRUE"
);

/// The one row of [`PAGE_AGAIN`].
struct AgainRow {
    is_let_in: bool,
    role: Option<String>,
    /// `None` if the reader cannot see such a page.
    page: Option<PageRow>,
}

impl FromRow<'_, PgRow> for AgainRow {
    fn from_row(row: &PgRow) -> Result<Self, sqlx::Error> {
        // No page has no space, so this is `NULL` only where the page is not there.
        let space: Option<Uuid> = row.try_get("space_id")?;
        Ok(Self {
            is_let_in: row.try_get("is_let_in")?,
            role: row.try_get("role")?,
            page: space.map(|_| PageRow::from_row(row)).transpose()?,
        })
    }
}

#[derive(FromRow)]
pub(super) struct PageRow {
    id: Uuid,
    pub(super) space_id: Uuid,
    pub(super) parent_id: Option<Uuid>,
    access_list_id: Uuid,
    own_list: Option<Uuid>,
    inherits_from: Option<Uuid>,
    trash_root_id: Option<Uuid>,
    level: i16,
    space_is_readable: bool,
    parent_is_readable: bool,
}

impl PageRow {
    pub(super) fn list(&self) -> Result<PageList, DbError> {
        let effective = AccessListId(self.access_list_id);
        let list = match (self.own_list.map(AccessListId), self.inherits_from) {
            (None, _) => PageList::Inherited(effective),
            (Some(own), Some(parent)) => PageList::Extended {
                own,
                parent: AccessListId(parent),
            },
            (Some(own), None) => PageList::Restricted(own),
        };
        if list.effective() == effective {
            Ok(list)
        } else {
            // The level is the one on the other list, so it says nothing about this page.
            Err(DbError::Internal(anyhow!(
                "a page does not use its own access list"
            )))
        }
    }

    /// The page that was put in the trash, and took this one along unless it is this one. `None` for a
    /// page that is not in the trash. The reader may not be allowed to see it.
    pub(super) fn trash_root(&self) -> Option<PageId> {
        self.trash_root_id.map(PageId)
    }

    /// What the page is in. `None` if its reader cannot see that.
    pub(super) fn parent(&self) -> Option<ParentRef> {
        match self.parent_id {
            Some(parent) => self.parent_is_readable.then_some(ParentRef::Page {
                page_id: PageId(parent),
            }),
            None => self.space_is_readable.then_some(ParentRef::Space {
                space_id: SpaceId(self.space_id),
            }),
        }
    }

    fn place(&self) -> PagePlace {
        match self.trash_root() {
            None => PagePlace::Live,
            Some(_) => PagePlace::InTrash,
        }
    }
}

/// Where a page is, without naming a parent that its reader may not see.
pub(super) fn placement(parent: Option<Uuid>, parent_is_readable: bool) -> Placement {
    match parent {
        None => Placement::Root,
        Some(parent) if parent_is_readable => Placement::Child {
            parent_id: PageId(parent),
        },
        Some(_) => Placement::Detached,
    }
}

/// The row of `page`, and the caller's level on it, if that is `need` or more.
pub(super) async fn locate(
    conn: impl PgExecutor<'_>,
    scope: &Scope,
    page: PageId,
    need: AccessLevel,
) -> Result<(PageRow, AccessLevel), DbError> {
    let found = as_reader::<PageRow>(PAGE, scope).bind(page.0);
    judged(scope, found.fetch_optional(conn).await?, need)
}

/// The rows of several pages, for [`judged`]. Those that the caller cannot see are not among them.
pub(super) async fn locate_all(
    conn: impl PgExecutor<'_>,
    scope: &Scope,
    pages: &[PageId],
) -> Result<BTreeMap<PageId, PageRow>, DbError> {
    let found = as_reader::<PageRow>(PAGES, scope).bind(uuids(pages));
    let rows = found.fetch_all(conn).await?.into_iter();
    Ok(rows.map(|row| (PageId(row.id), row)).collect())
}

/// What `scope` found of a page, and their level on it, if that is `need` or more.
pub(super) fn judged(
    scope: &Scope,
    found: Option<PageRow>,
    need: AccessLevel,
) -> Result<(PageRow, AccessLevel), DbError> {
    let row = found.ok_or(Refusal::NO_PAGE)?;
    let level = at_least(scope, need, row.level)?;
    Ok((row, level))
}

/// The level that a reader has, if it is `need` or more. Whoever is held back by their token is told so: sharing the page
/// with them would not help. The level that is `stored` was cut to what the token allows, so it does not say whether
/// another token would.
pub(super) fn at_least(
    scope: &Scope,
    need: AccessLevel,
    stored: i16,
) -> Result<AccessLevel, DbError> {
    let level: AccessLevel = decode(stored)?;
    if level < need {
        scope.authority().reaches_there(need)?;
        return Err(Refusal::LEVEL_TOO_LOW.into());
    }
    Ok(level)
}

/// Whether a page is in the trash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PagePlace {
    Live,
    InTrash,
}

/// Proof that one reader can see a page. For reading only: it was made without the lock, so the
/// access it stands for may be gone.
///
/// It holds the reader's [`Scope`], so what takes one takes no `Scope` beside it, which could be
/// somebody else's. Where the page is, it tells only as far as the reader may know.
///
/// Only [`Db::page_access`] and [`Db::enter_again_at`] make one. The first of these two compiles, so nothing but the private
/// fields can be what is wrong with the second.
///
/// ```
/// # use zettel_api::PageId;
/// # use zettel_db::PageAccess;
/// fn which(mine: &PageAccess) -> PageId {
///     mine.page_id()
/// }
/// ```
///
/// ```compile_fail,E0451
/// # use zettel_api::PageId;
/// # use zettel_db::PageAccess;
/// fn forge(mine: PageAccess, other: PageId) -> PageAccess {
///     PageAccess { page_id: other, ..mine }
/// }
/// ```
#[derive(Debug, Clone)]
pub struct PageAccess {
    scope: Scope,
    page_id: PageId,
    space_id: Option<SpaceId>,
    placement: Placement,
    list: PageList,
    level: AccessLevel,
    place: PagePlace,
}

impl PageAccess {
    /// What a reader found, with the level that they have on it.
    fn found(
        scope: &Scope,
        page: PageId,
        row: &PageRow,
        level: AccessLevel,
    ) -> Result<Self, DbError> {
        Ok(Self {
            scope: scope.clone(),
            page_id: page,
            space_id: row.space_is_readable.then_some(SpaceId(row.space_id)),
            placement: placement(row.parent_id, row.parent_is_readable),
            list: row.list()?,
            level,
            place: row.place(),
        })
    }

    /// The reader.
    #[must_use]
    pub fn scope(&self) -> &Scope {
        &self.scope
    }

    /// The same for what goes by this name, whatever the reader calls the change that they ask for: several of their
    /// requests can be about one.
    #[must_use]
    pub fn naming(self, change: NamedChange) -> Self {
        Self {
            scope: self.scope.naming(Some(change)),
            ..self
        }
    }

    #[must_use]
    pub fn page_id(&self) -> PageId {
        self.page_id
    }

    /// `None` if the reader may not open the space.
    #[must_use]
    pub fn space_id(&self) -> Option<SpaceId> {
        self.space_id
    }

    /// Where the page is. Does not name a parent that the reader may not see.
    #[must_use]
    pub fn placement(&self) -> Placement {
        self.placement
    }

    /// Not to be sent: the list above may belong to something that the reader may not see.
    #[must_use]
    pub fn list(&self) -> PageList {
        self.list
    }

    #[must_use]
    pub fn level(&self) -> AccessLevel {
        self.level
    }

    #[must_use]
    pub fn place(&self) -> PagePlace {
        self.place
    }
}

impl Db {
    /// Lets a caller at a page, live or in the trash, if they have `need` or more on it.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_PAGE`] if there is no such page or the caller cannot see it, and
    /// [`Refusal::LEVEL_TOO_LOW`]. Otherwise fails if the query fails.
    pub async fn page_access(
        &self,
        scope: &Scope,
        page: PageId,
        need: AccessLevel,
    ) -> Result<PageAccess, DbError> {
        let (row, level) = locate(&self.pool, scope, page, need).await?;
        PageAccess::found(scope, page, &row, level)
    }

    /// The caller as they are now, and a page if they can still view it, in one question. For what has been
    /// going on for a while and comes to its next page, such as an export: what they came in with is asked
    /// about with every page, and nothing is given to somebody whose session or token has ended meanwhile.
    ///
    /// # Errors
    ///
    /// As [`Db::enter_again`]: [`Refusal::SIGN_IN_FIRST`] for a session or a token that is not valid any more,
    /// and [`Refusal::NO_WORKSPACE`] for someone who has left. A page that is not theirs to read is no error.
    /// The assistant of the server is refused like a session that has ended: this asks about a session or a
    /// token alone, and the assistant rests on more than the session of its person.
    pub async fn enter_again_at(
        &self,
        scope: &Scope,
        page: PageId,
    ) -> Result<(Scope, Option<PageAccess>), DbError> {
        let asked = as_reader::<AgainRow>(PAGE_AGAIN, scope).bind(page.0);
        let row = scope.bind_entry(asked).fetch_one(&self.pool).await?;
        if !row.is_let_in {
            return Err(Refusal::SIGN_IN_FIRST.into());
        }
        let role = row.role.as_deref().map(decode).transpose()?;
        let scope = scope.as_now(role)?;
        let access = match row.page {
            Some(row) => Some(PageAccess::found(&scope, page, &row, decode(row.level)?)?),
            None => None,
        };
        Ok((scope, access))
    }
}
