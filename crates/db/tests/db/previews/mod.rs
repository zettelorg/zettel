//! Previews of links: who may ask for one, whose turn it is, and what is stored for whom.

mod asking;
mod storing;
mod turns;
mod visitors;

use std::convert::Infallible;

use anyhow::{Context as _, Result};
use bytes::Bytes;
use futures_util::stream;
use sha2::{Digest as _, Sha256};
use zettel_api::{
    AccessLevel, FileId, LinkHref, LinkPreview, PageId, PartOf, PreviewHost, PreviewTitle, WebLink,
};
use zettel_db::files::{Incoming, Sha256Hash, Stored};
use zettel_db::previews::{
    AskedPreview, BusyWith, FoundPreview, LedTo, PreviewCost, PreviewJob, PreviewOutcome,
};
use zettel_db::{Db, DbError, Scope};
use zettel_doc::media::sniff;
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{PageWorld, World};

use crate::support::{scope, world};

struct Stage {
    test_db: TestDb,
    world: World,
    db: Db,
    pages: PageWorld,
    owner: Scope,
    member: Scope,
    guest: Scope,
}

const PICTURE: &[u8] = b"\x89PNG\r\n\x1a\nand so on";

fn href(address: &str) -> WebLink {
    LinkHref::parse(address).unwrap().web().unwrap()
}

fn picture_of(preview: &LinkPreview) -> FileId {
    let shown = preview.shown.as_ref().and_then(|shown| shown.picture);
    shown.unwrap()
}

impl Stage {
    async fn new() -> Result<Self> {
        let (test_db, world, db) = world().await?;
        let a = &world.a;
        Ok(Self {
            pages: PageWorld::create(&test_db, a).await?,
            owner: scope(&db, &a.owner, a.id).await?,
            member: scope(&db, &a.member, a.id).await?,
            guest: scope(&db, &a.guest, a.id).await?,
            test_db,
            world,
            db,
        })
    }

    async fn ask(&self, who: &Scope, page: PageId, address: &str) -> Result<LinkPreview, DbError> {
        match self.db.ask_for_preview(who, page, &href(address)).await? {
            AskedPreview::Waits(preview) => Ok(preview),
            AskedPreview::TooMany => panic!("too many wait"),
        }
    }

    async fn claim(&self) -> Result<PreviewJob> {
        let job = self.db.claim_preview(&BusyWith::default()).await?;
        job.context("nothing waits")
    }

    /// All bytes of a picture, on their way to the preview of a job.
    async fn picture(&self, job: &PreviewJob, bytes: &[u8]) -> Result<Option<(Incoming, Stored)>> {
        let room = self.db.take_picture_room(job, bytes.len() as u64).await?;
        let Some(incoming) = room else {
            return Ok(None);
        };
        let piece = Ok::<_, Infallible>(Bytes::copy_from_slice(bytes));
        let blob = incoming.blob();
        blob.store().put(blob, stream::iter([piece])).await?;
        let stored = Stored {
            size: bytes.len() as u64,
            sha256: Sha256Hash(Sha256::digest(bytes).into()),
            media: sniff(bytes),
        };
        Ok(Some((incoming, stored)))
    }

    async fn finish(
        &self,
        job: &PreviewJob,
        title: &str,
        picture: Option<&(Incoming, Stored)>,
    ) -> Result<(), DbError> {
        let (host, title) = (PreviewHost::of("example.org"), PreviewTitle::of(title));
        let found = FoundPreview {
            host: &host.context("no host").map_err(DbError::Internal)?,
            title: title.as_ref(),
            description: None,
            picture: picture.map(|(incoming, stored)| (incoming, stored)),
        };
        let cost = PreviewCost {
            bytes: 2000,
            led: LedTo::Allowed,
        };
        self.db
            .finish_preview(job, PreviewOutcome::Found(found), cost)
            .await
    }

    async fn fail(&self, job: &PreviewJob) -> Result<(), DbError> {
        let cost = PreviewCost {
            bytes: 0,
            led: LedTo::NotAllowed,
        };
        self.db
            .finish_preview(job, PreviewOutcome::Failed, cost)
            .await
    }

    /// One with a picture, from the beginning to the end.
    async fn fetched(&self, page: PageId, address: &str, title: &str) -> Result<LinkPreview> {
        self.ask(&self.member, page, address).await?;
        let job = self.claim().await?;
        let picture = self.picture(&job, PICTURE).await?;
        self.finish(&job, title, picture.as_ref()).await?;
        drop(picture);
        let previews = self.seen(&self.member, page).await?;
        let found = previews.into_iter().find(|it| it.href.as_str() == address);
        found.context("it is not there")
    }

    async fn seen(&self, who: &Scope, page: PageId) -> Result<Vec<LinkPreview>, DbError> {
        let page = self.db.page_access(who, page, AccessLevel::View).await?;
        Ok(self.db.page_previews(&page, PartOf::default()).await?.items)
    }

    async fn number(&self, sql: &'static str) -> Result<i64> {
        Ok(sqlx::query_scalar(sql)
            .fetch_one(self.test_db.pool())
            .await?)
    }

    async fn close(self) -> Result<()> {
        self.db.close().await;
        self.test_db.close().await
    }
}
