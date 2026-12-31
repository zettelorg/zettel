//! A link whose keeper the sign-in provider has let go opens nothing, and does not end: the provider may be wrong, or
//! know them again in an hour.

use anyhow::{Context as _, Result};
use zettel_api::{
    AccessChangeConsent, AccessLevel, ApiErrorCode, GrantChange, Grantee, GroupId, NewPlace,
    PageId, PageMove, ParentRef, PartOf, PasswordSignIn, PublicLinkStanding, PublicLinksSwitch,
    RestrictKeep, SetGrant, UserChange, WorkspaceRole,
};
use zettel_db::{Db, Scope};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{PageWorld, Tree, World};

use super::{Hash, end_all, log, publish, visitor};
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
        let links = stage
            .db
            .public_links(&stage.owner, PartOf::default())
            .await?;
        let links = links.items.into_iter().map(|it| it.link.standing);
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

/// Somebody else with full access takes it over, and it is theirs whatever becomes of the one who kept it.
#[tokio::test]
async fn a_link_that_rests_opens_again_when_somebody_else_keeps_it() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, owner) = (&stage.db, &stage.owner);
    stage.is_suspended(true).await?;
    assert!(!stage.opens(&stage.shared).await?, "it opens");
    let page = db.page_access(owner, stage.beds, AccessLevel::Full).await?;
    let links = db.page_public_links(&page).await?.items;
    let link = links.first().context("it has ended")?;
    assert_eq!(link.standing, PublicLinkStanding::Rests);

    let kept = db.keep_public_link(owner, (stage.beds, link.id)).await?;
    assert_eq!(kept.standing, PublicLinkStanding::Open);
    assert!(stage.opens(&stage.shared).await?, "it still rests");
    // The other one is still in the hands of whoever is gone.
    assert!(!stage.opens(&stage.own).await?, "it opens");
    stage.test_db.close().await
}

/// Whoever puts a page there is asked now: nobody is when the keeper is back.
#[tokio::test]
async fn a_page_below_one_whose_link_rests_becomes_public_only_with_a_yes() -> Result<()> {
    let stage = Stage::new().await?;
    stage.is_suspended(true).await?;
    let tree = Tree::new(&stage.test_db, &stage.world.a);
    let moved = tree.page(stage.pages.team.top(), "Beside").await?;
    let below = PageMove {
        place: NewPlace::last_in(ParentRef::Page {
            page_id: stage.beds,
        }),
        access_change: AccessChangeConsent::Accept,
    };
    let refused = stage.db.move_page(&stage.owner, moved, &below).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::WouldBePublic));
    stage.test_db.close().await
}

/// The ways in which whoever keeps a link stops answering for it. A withdrawal counts while they are gone as well.
const WAYS: [&str; 14] = [
    "ended",
    "in the trash",
    "in the trash with what is above",
    "its date",
    "only an editor",
    "restricted to somebody else",
    "shared like what is above",
    "out of the group",
    "without the group",
    "moved away",
    "a guest",
    "not in the workspace",
    "links turned off",
    "disabled by an admin",
];

impl Stage {
    /// The page `sheets` is in `beds`, and has the access of that. The link of the first is looked at.
    async fn ends(&self, how: &str, group: GroupId, sheets: PageId) -> Result<()> {
        let (db, owner, beds) = (&self.db, &self.owner, self.beds);
        let user_id = self.member.user_id();
        match how {
            "ended" => end_all(db, owner, sheets).await?,
            "in the trash" => db.trash_page(owner, sheets).await.map(drop)?,
            "in the trash with what is above" => db.trash_page(owner, beds).await.map(drop)?,
            "its date" => {
                let past = "UPDATE public_links SET ends_at = now() - interval '1 second'";
                self.test_db.run(past, &[]).await?;
                db.clean_up().await;
            }
            "only an editor" => {
                let wish = SetGrant {
                    grantee: Grantee::Group { group_id: group },
                    change: GrantChange::Set {
                        level: AccessLevel::Edit,
                    },
                };
                db.set_page_grant(owner, beds, wish).await?;
            }
            "restricted to somebody else" => {
                db.restrict_page(owner, sheets, RestrictKeep::OnlyMe)
                    .await?;
            }
            "shared like what is above" => {
                db.inherit_page_access(owner, beds).await?;
            }
            "out of the group" => {
                db.remove_group_member(owner, group, user_id).await?;
            }
            "without the group" => db.delete_group(owner, group).await?,
            "moved away" => {
                let to = PageMove {
                    place: NewPlace::last_in(self.pages.team.top()),
                    access_change: AccessChangeConsent::Accept,
                };
                db.move_page(owner, sheets, &to).await?;
            }
            "a guest" => drop(db.change_role(owner, user_id, WorkspaceRole::Guest).await?),
            "not in the workspace" => db.remove_member(owner, user_id).await?,
            "links turned off" => drop(db.set_public_links(owner, PublicLinksSwitch::Off).await?),
            "disabled by an admin" => {
                let admin = session(db, &self.world.instance_admin).await?;
                let admin = admin.context("not signed in")?.instance_admin();
                let admin = admin.context("no admin")?;
                let policy = PasswordSignIn::Everyone;
                db.change_user(&admin, user_id, UserChange::Disable, policy)
                    .await?;
            }
            other => anyhow::bail!("{other}?"),
        }
        Ok(())
    }
}

#[tokio::test]
async fn a_link_that_rests_ends_like_any_other() -> Result<()> {
    for how in WAYS {
        let stage = Stage::new().await?;
        let (test_db, db, a) = (&stage.test_db, &stage.db, &stage.world.a);
        // The right comes from a group.
        let group = a.group_of(test_db, "Board", &[&a.member]).await?;
        let by_group = "UPDATE access_grants SET user_id = NULL, group_id = $1::uuid
                         WHERE user_id = $2::uuid AND access_list_id =
                               (SELECT access_list_id FROM pages WHERE id = $3::uuid)";
        let [group_id, member, beds] =
            [group.0, a.member.id.0, stage.beds.0].map(|id| id.to_string());
        test_db.run(by_group, &[&group_id, &member, &beds]).await?;
        let tree = Tree::new(test_db, a);
        let page_id = stage.beds;
        let sheets = tree.page(ParentRef::Page { page_id }, "Sheets").await?;
        let (_, link) = publish(db, &stage.member, sheets).await?;
        assert!(stage.opens(&link).await?);

        stage.is_suspended(true).await?;
        stage.somebody_loses_access().await?;
        let left = "SELECT id::text FROM public_links WHERE page_id = $1::uuid";
        let left = async || test_db.texts(left, &[&sheets.0.to_string()]).await;
        assert_eq!(left().await?.len(), 1, "{how}: it has ended already");
        stage.ends(how, group, sheets).await.context(how)?;
        assert_eq!(left().await?.len(), 0, "{how}: it still rests");
        let last = log(test_db).await?;
        let why = match how {
            "ended" => "withdrawn",
            "in the trash" | "in the trash with what is above" => "page_trashed",
            "its date" => "expired",
            "links turned off" => "turned_off",
            "disabled by an admin" => "keeper_disabled",
            _ => "keeper_lost_access",
        };
        let is_said = last
            .iter()
            .any(|line| line.ends_with(&format!("public_link_ended {why}")));
        assert!(is_said, "{how}: {last:?}");
        stage.test_db.close().await?;
    }
    Ok(())
}
