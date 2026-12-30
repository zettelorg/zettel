//! A link whose keeper the sign-in provider has let go opens nothing, and does not end: the provider may be wrong, or
//! know them again in an hour.

use anyhow::{Context as _, Result};
use zettel_api::{
    AccessChangeConsent, AccessLevel, ApiErrorCode, Grantee, MovePage, PageId, PageOrder,
    ParentRef, PasswordSignIn, PublicLinkStanding, UserChange,
};
use zettel_db::{Db, Scope};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{PageWorld, Tree, World};

use super::{Hash, end_all, publish, visitor};
use crate::support::{refused_as, scope, session, world};

/// The member keeps the links of the page that they alone can open and of one that everybody writes on.
struct Stage {
    test_db: TestDb,
    db: Db,
    world: World,
    owner: Scope,
    member: Scope,
    pages: PageWorld,
    beds: PageId,
    own: Hash,
    shared: Hash,
}

impl Stage {
    async fn new() -> Result<Self> {
        let (test_db, world, db) = world().await?;
        let pages = PageWorld::create(&test_db, &world.a).await?;
        let tree = Tree::new(&test_db, &world.a);
        let beds = tree.page(pages.team.top(), "Beds").await?;
        let list = tree.extend(beds).await?;
        let user_id = world.a.member.id;
        tree.grant(list, Grantee::User { user_id }, AccessLevel::Full)
            .await?;
        let owner = scope(&db, &world.a.owner, world.a.id).await?;
        let member = scope(&db, &world.a.member, world.a.id).await?;
        let (_, own) = publish(&db, &member, pages.restricted).await?;
        let (_, shared) = publish(&db, &member, beds).await?;
        Ok(Self {
            test_db,
            db,
            world,
            owner,
            member,
            pages,
            beds,
            own,
            shared,
        })
    }

    /// The provider lets the member go, or knows them again.
    async fn is_suspended(&self, is_suspended: bool) -> Result<()> {
        let sql = "UPDATE users SET disabled_at = CASE WHEN $2 = 'true' THEN now() END, disabled_by_provider = $2 = 'true'
                    WHERE id = $1::uuid";
        let user = self.world.a.member.id.0.to_string();
        let is_suspended = is_suspended.to_string();
        self.test_db.run(sql, &[&user, &is_suspended]).await?;
        Ok(())
    }

    async fn opens(&self, link: &Hash) -> Result<bool> {
        Ok(visitor(&self.db, link).await?.is_some())
    }

    /// Something that has links looked at that are not good.
    async fn somebody_loses_access(&self) -> Result<()> {
        let guest = self.world.a.guest.id;
        self.db.remove_member(&self.owner, guest).await?;
        self.db.clean_up().await;
        Ok(())
    }
}

#[tokio::test]
async fn a_link_opens_again_when_its_keeper_is_back() -> Result<()> {
    let stage = Stage::new().await?;
    let standing = async || {
        let links = stage.db.public_links(&stage.owner, None).await?;
        let links = links.links.into_iter().map(|it| it.link.standing);
        anyhow::Ok(links.collect::<Vec<_>>())
    };
    assert_eq!(standing().await?, [PublicLinkStanding::Open; 2]);
    stage.is_suspended(true).await?;
    stage.somebody_loses_access().await?;
    for link in [&stage.own, &stage.shared] {
        assert!(!stage.opens(link).await?, "it opens");
    }
    assert_eq!(standing().await?, [PublicLinkStanding::Rests; 2]);

    stage.is_suspended(false).await?;
    for link in [&stage.own, &stage.shared] {
        assert!(stage.opens(link).await?, "it has ended");
    }
    assert_eq!(standing().await?, [PublicLinkStanding::Open; 2]);
    stage.test_db.close().await
}

/// Whoever puts a page there is asked now: nobody is when the keeper is back.
#[tokio::test]
async fn a_page_below_one_whose_link_rests_becomes_public_only_with_a_yes() -> Result<()> {
    let stage = Stage::new().await?;
    stage.is_suspended(true).await?;
    let tree = Tree::new(&stage.test_db, &stage.world.a);
    let moved = tree.page(stage.pages.team.top(), "Beside").await?;
    let below = MovePage {
        parent: ParentRef::Page {
            page_id: stage.beds,
        },
        order: PageOrder::Last,
        access_change: AccessChangeConsent::Accept,
    };
    let refused = stage.db.move_page(&stage.owner, moved, &below).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::WouldBePublic));
    stage.test_db.close().await
}

/// What ends a link by somebody's word ends one that rests as well.
#[tokio::test]
async fn a_link_that_rests_ends_like_any_other() -> Result<()> {
    for how in [
        "ended",
        "in the trash",
        "its date",
        "keeper removed",
        "keeper disabled by an admin",
    ] {
        let stage = Stage::new().await?;
        let (db, owner) = (&stage.db, &stage.owner);
        let user = stage.member.user_id();
        stage.is_suspended(true).await?;
        match how {
            "ended" => end_all(db, owner, stage.beds).await?,
            "in the trash" => db.trash_page(owner, stage.beds).await?,
            "its date" => {
                let past = "UPDATE public_links SET ends_at = now() - interval '1 second'";
                stage.test_db.run(past, &[]).await?;
                db.clean_up().await;
            }
            "keeper removed" => db.remove_member(owner, user).await?,
            _ => {
                let admin = session(db, &stage.world.instance_admin).await?;
                let admin = admin.context("not signed in")?.instance_admin();
                let admin = admin.context("no admin")?;
                let policy = PasswordSignIn::Everyone;
                db.change_user(&admin, user, UserChange::Disable, policy)
                    .await?;
            }
        }
        let left = "SELECT id::text FROM public_links WHERE page_id = $1::uuid";
        let page = stage.beds.0.to_string();
        let left = stage.test_db.texts(left, &[&page]).await?;
        assert!(left.is_empty(), "{how}: it still rests");
        stage.test_db.close().await?;
    }
    Ok(())
}
