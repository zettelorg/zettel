//! What the tests of changes to the tree have in common.

use std::sync::Arc;

use anyhow::{Context as _, Result, bail};
use tokio::sync::broadcast::Receiver;
use zettel_api::{
    AccessLevel, AccessListId, ApiTokenSecret, NewPlace, Page, PageDraft, PageId, PageTitle,
    ParentRef, SpaceId, TokenScope,
};
use zettel_db::{
    Channel, Committed, Db, DbError, PageSet, Readers, Refusal, Scope, SecretHash, WorkspaceSignal,
};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{PageWorld, World};

use crate::support::{scope, world};

pub(crate) const VIEW: AccessLevel = AccessLevel::View;
pub(crate) const EDIT: AccessLevel = AccessLevel::Edit;
pub(crate) const FULL: AccessLevel = AccessLevel::Full;

/// Two workspaces with pages in the first, and the people in that one.
pub(crate) struct Stage {
    pub(crate) test_db: TestDb,
    pub(crate) world: World,
    pub(crate) db: Db,
    pub(crate) pages: PageWorld,
    pub(crate) owner: Scope,
    pub(crate) admin: Scope,
    pub(crate) member: Scope,
    pub(crate) guest: Scope,
}

impl Stage {
    pub(crate) async fn new() -> Result<Self> {
        let (test_db, world, db) = world().await?;
        let pages = PageWorld::create(&test_db, &world.a).await?;
        let a = &world.a;
        Ok(Self {
            owner: scope(&db, &a.owner, a.id).await?,
            admin: scope(&db, &a.admin, a.id).await?,
            member: scope(&db, &a.member, a.id).await?,
            guest: scope(&db, &a.guest, a.id).await?,
            test_db,
            world,
            db,
            pages,
        })
    }

    /// A program of the member's that writes, and only goes into `space`.
    pub(crate) async fn program_for(&self, space: SpaceId) -> Result<Scope> {
        let (a, write) = (&self.world.a, TokenScope::Write);
        let secret = a
            .space_token(&self.test_db, &a.member, write, space)
            .await?;
        let secret = SecretHash::of(&ApiTokenSecret::try_from(secret)?);
        let token = self.db.principal_by_token(&secret, Channel::Rest).await?;
        Ok(self.db.enter(&token.context("no token")?, a.id).await?)
    }

    /// The page as `reader` sees it, or `None` if they do not.
    pub(crate) async fn read(&self, reader: &Scope, page: PageId) -> Option<Page> {
        let access = self.db.page_access(reader, page, VIEW).await.ok()?;
        self.db.page(&access).await.ok()
    }

    pub(crate) async fn create(
        &self,
        who: &Scope,
        place: NewPlace,
        title: &str,
    ) -> Result<Page, DbError> {
        self.db.create_page(who, &new(place, title)?).await
    }

    /// The titles of all pages in `place`, in order, whether or not they are in the trash.
    pub(crate) async fn titles(&self, place: ParentRef) -> Result<Vec<String>> {
        let (space, page) = match place {
            ParentRef::Space { space_id } => (Some(space_id.0), None),
            ParentRef::Page { page_id } => (None, Some(page_id.0)),
        };
        let titles = sqlx::query_scalar(
            "SELECT title FROM pages
              WHERE parent_id = $2 OR ($2 IS NULL AND parent_id IS NULL AND space_id = $1)
              ORDER BY position",
        );
        let titles = titles.bind(space).bind(page);
        Ok(titles.fetch_all(self.test_db.pool()).await?)
    }

    pub(crate) async fn close(self) -> Result<()> {
        self.test_db.close().await
    }
}

pub(crate) fn new(place: NewPlace, title: &str) -> Result<PageDraft, DbError> {
    let title = PageTitle::try_from(title.to_owned());
    Ok(PageDraft {
        place,
        title: title.map_err(|error| DbError::Internal(error.into()))?,
        icon: None,
        markdown: None,
        tags: Vec::new(),
    })
}

pub(crate) fn below(page_id: PageId) -> ParentRef {
    ParentRef::Page { page_id }
}

/// All that a client is told, to see whether two refusals can be told apart. Of several pages it is also told which one it
/// is about, by the id that it has sent.
pub(crate) fn refusal<T>(result: Result<T, DbError>) -> Option<Refusal> {
    if let Err(DbError::Refused(refusal) | DbError::RefusedNamed { refusal, .. }) = result {
        Some(refusal)
    } else {
        None
    }
}

/// What the last commit announced, with the ids of pages in order. Fails if there was none.
pub(crate) fn announced(signals: &mut Receiver<Arc<Committed>>) -> Result<Vec<WorkspaceSignal>> {
    let mut last = None;
    while let Ok(committed) = signals.try_recv() {
        last = Some(committed);
    }
    let last = last.context("nothing was announced")?;
    let Committed::Workspace { signals, .. } = last.as_ref() else {
        bail!("not about a workspace: {last:?}");
    };
    let mut signals = signals.clone();
    for signal in &mut signals {
        if let WorkspaceSignal::Pages(
            PageSet::Appeared { page_ids, .. }
            | PageSet::Disappeared { page_ids, .. }
            | PageSet::Changed { page_ids, .. },
        ) = signal
        {
            page_ids.sort();
        }
    }
    Ok(signals)
}

/// Pages that keep their list and are to be read again.
pub(crate) fn same_list(list: AccessListId, page_ids: &[PageId]) -> WorkspaceSignal {
    changed(list, list, page_ids)
}

pub(crate) fn changed(
    before: AccessListId,
    after: AccessListId,
    page_ids: &[PageId],
) -> WorkspaceSignal {
    let mut page_ids = page_ids.to_vec();
    page_ids.sort();
    WorkspaceSignal::Pages(PageSet::Changed {
        before,
        after,
        page_ids,
    })
}

/// Whoever reads one of the two may read more or less than before.
pub(crate) fn access_moved(from: AccessListId, to: AccessListId) -> WorkspaceSignal {
    WorkspaceSignal::AccessChanged(Readers::Of(vec![from, to]))
}

/// Pages that went to the trash, or for good.
pub(crate) fn gone(before: AccessListId, page_ids: &[PageId]) -> WorkspaceSignal {
    let mut page_ids = page_ids.to_vec();
    page_ids.sort();
    WorkspaceSignal::Pages(PageSet::Disappeared { before, page_ids })
}
