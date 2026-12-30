//! Public links, and pages that they show.

use zettel_api::{
    Block, BlockContent, FileId, ImageAlign, Inline, LinkHref, Mark, PageId, ParentRef,
    PublicLinkId, PublicLinkSecret, PublicReach, WorkspaceId,
};

use super::people::{random_bytes, stored_hash};
use super::{Actor, Bodies, Fixture, PageWorld, Tree, paragraph};
use crate::TestDb;

/// Makes public links in one workspace.
#[derive(Debug, Clone, Copy)]
pub struct PublicLinks<'a> {
    db: &'a TestDb,
    workspace: WorkspaceId,
}

impl<'a> PublicLinks<'a> {
    #[must_use]
    pub fn new(db: &'a TestDb, workspace: &Fixture) -> Self {
        Self {
            db,
            workspace: workspace.id,
        }
    }

    /// A link of a page, kept by `keeper`, whatever they may do with it. Returns its secret.
    ///
    /// # Errors
    ///
    /// Fails if the statement does.
    pub async fn publish(
        &self,
        page: PageId,
        keeper: &Actor,
        shows: PublicReach,
    ) -> anyhow::Result<String> {
        Ok(self.publish_link(page, keeper, shows).await?.secret)
    }

    /// The same, with its id. Nothing is kept of its address, as on a server without a secret key: only a
    /// server can seal one.
    ///
    /// # Errors
    ///
    /// Fails if the statement does.
    pub async fn publish_link(
        &self,
        page: PageId,
        keeper: &Actor,
        shows: PublicReach,
    ) -> anyhow::Result<Published> {
        let id = PublicLinkId::generate();
        let secret = PublicLinkSecret::from_bytes(&random_bytes(id.0));
        sqlx::query(
            "INSERT INTO public_links (workspace_id, id, page_id, secret_sha256, shows, made_by, kept_by)
             VALUES ($1, $2, $3, $4, $5, $6, $6)",
        )
        .bind(self.workspace.0)
        .bind(id.0)
        .bind(page.0)
        .bind(stored_hash(secret.expose()))
        .bind(shows.as_str())
        .bind(keeper.id.0)
        .execute(self.db.pool())
        .await?;
        let secret = secret.into();
        Ok(Published { id, secret })
    }
}

/// A link that was made, and the secret in its address.
#[derive(Debug, Clone)]
pub struct Published {
    pub id: PublicLinkId,
    pub secret: String,
}

/// Pages that anybody can read, beside those of a [`PageWorld`].
///
/// ```text
/// team
///   open             a picture, a file behind a word, a link to `inside` and to `restricted`, and the member
///     inside         nothing of its own
///     last           the same
/// ```
///
/// The owner keeps the links of `open`: one that shows the two below as well, and a newer one for the page alone.
/// The member keeps that of `restricted`.
#[derive(Debug, Clone)]
pub struct PublicWorld {
    pub open: PageId,
    pub inside: PageId,
    pub last: PageId,
    /// In the text of `open`.
    pub picture: FileId,
    /// The secret of the link of `open` that shows the pages below it.
    pub secret: String,
    /// That link.
    pub link: PublicLinkId,
    /// The secret of the link of `open` that is for the page alone.
    pub alone_secret: String,
    /// The secret of the link of `restricted`.
    pub restricted_secret: String,
    /// That link.
    pub restricted_link: PublicLinkId,
}

/// The first bytes of a picture.
const PICTURE: &[u8] = b"GIF89a and what comes after that";

fn line(text: Vec<Inline>) -> Block {
    Block::new(BlockContent::Paragraph { text })
}

impl PublicWorld {
    pub const PICTURE: &'static [u8] = PICTURE;

    /// Adds them to a workspace with pages.
    ///
    /// # Errors
    ///
    /// Fails if a statement does.
    pub async fn create(
        db: &TestDb,
        workspace: &Fixture,
        pages: &PageWorld,
    ) -> anyhow::Result<Self> {
        let (tree, bodies) = (Tree::new(db, workspace), Bodies::new(db, workspace).await?);
        let open = tree.page(pages.team.top(), "Open house").await?;
        let page_id = open;
        let inside = tree
            .page(ParentRef::Page { page_id }, "The way there")
            .await?;
        let last = tree
            .page(ParentRef::Page { page_id }, "The way back")
            .await?;
        let picture = bodies
            .file(open, "house.gif", ("image/gif", PICTURE))
            .await?;
        let report = bodies
            .file(
                open,
                "plan.pdf",
                ("application/pdf", b"%PDF-1.7 The plan".as_slice()),
            )
            .await?;
        let word = Inline::Text {
            text: "the plan".to_owned(),
            marks: vec![Mark::Link {
                href: LinkHref::file(report),
            }],
        };
        let blocks = [
            paragraph("Come and see"),
            Block::new(BlockContent::Image {
                file_id: Some(picture),
                alt: "The house".to_owned(),
                width: None,
                align: ImageAlign::default(),
            }),
            line(vec![
                word,
                Inline::PageLink { page_id: inside },
                Inline::PageLink {
                    page_id: pages.restricted,
                },
                Inline::Mention {
                    id: None,
                    user_id: workspace.member.id,
                },
            ]),
        ];
        bodies.write(open, &blocks).await?;
        bodies.link(open, &[inside, pages.restricted]).await?;
        let links = PublicLinks::new(db, workspace);
        let shows = PublicReach::PageAndBelow;
        let with_below = links.publish_link(open, &workspace.owner, shows).await?;
        let alone = PublicReach::Page;
        let alone = links.publish(open, &workspace.owner, alone).await?;
        let restricted = links
            .publish_link(pages.restricted, &workspace.member, shows)
            .await?;
        Ok(Self {
            open,
            inside,
            last,
            picture,
            secret: with_below.secret,
            link: with_below.id,
            alone_secret: alone,
            restricted_secret: restricted.secret,
            restricted_link: restricted.id,
        })
    }
}
