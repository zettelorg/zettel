//! Every way in which a public link ends. Each time it opens nothing from that moment on, does not come back when
//! what ended it is undone, and there is a line in the log.

use std::collections::BTreeSet;
use std::sync::Arc;

use anyhow::{Context as _, Result};
use tokio::sync::broadcast::Receiver;
use zettel_api::{
    AccessChangeConsent, AccessLevel, GrantChange, Grantee, NewPlace, PageId, PageMove,
    PageRestore, ParentRef, PasswordSignIn, PublicLinksSwitch, RestrictKeep, SetGrant, UserChange,
    WorkspaceRole,
};
use zettel_db::{Committed, Db, PageSet, Scope, WorkspaceSignal};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{PageWorld, Tree, World};

use super::{Hash, end_all, is_no_page, log, publish, visitor};
use crate::support::{scope, session, world};

/// The member keeps the link of the page that they alone can open, and of their diary. The owner keeps one that
/// has nothing to do with anything.
struct Stage {
    test_db: TestDb,
    db: Db,
    world: World,
    pages: PageWorld,
    owner: Scope,
    member: Scope,
    restricted: Hash,
    diary: Hash,
    other: Hash,
    /// The page of `other`.
    beds: PageId,
}

/// The pages that the commits since the last time named to their readers.
fn named(signals: &mut Receiver<Arc<Committed>>) -> BTreeSet<PageId> {
    let mut named = BTreeSet::new();
    while let Ok(committed) = signals.try_recv() {
        let Committed::Workspace { signals, .. } = committed.as_ref() else {
            continue;
        };
        for signal in signals {
            if let WorkspaceSignal::Pages(
                PageSet::Appeared { page_ids, .. }
                | PageSet::Disappeared { page_ids, .. }
                | PageSet::Changed { page_ids, .. },
            ) = signal
            {
                named.extend(page_ids);
            }
        }
    }
    named
}

impl Stage {
    async fn new() -> Result<Self> {
        let (test_db, world, db) = world().await?;
        let pages = PageWorld::create(&test_db, &world.a).await?;
        let tree = Tree::new(&test_db, &world.a);
        let beds = tree.page(pages.empty.top(), "Beds").await?;
        let owner = scope(&db, &world.a.owner, world.a.id).await?;
        let member = scope(&db, &world.a.member, world.a.id).await?;
        let (_, restricted) = publish(&db, &member, pages.restricted).await?;
        let (_, diary) = publish(&db, &member, pages.diary).await?;
        let (_, other) = publish(&db, &owner, beds).await?;
        Ok(Self {
            test_db,
            db,
            world,
            pages,
            owner,
            member,
            restricted,
            diary,
            other,
            beds,
        })
    }

    /// Full access to the restricted page for the owner as well.
    async fn let_the_owner_in(&self) -> Result<()> {
        self.set(
            &self.member,
            &self.owner,
            GrantChange::Set {
                level: AccessLevel::Full,
            },
        )
        .await
    }

    /// `by` changes what `whom` may do with the restricted page.
    async fn set(&self, by: &Scope, whom: &Scope, change: GrantChange) -> Result<()> {
        let wish = SetGrant {
            grantee: Grantee::User {
                user_id: whom.user_id(),
            },
            change,
        };
        let page = self.pages.restricted;
        self.db.set_page_grant(by, page, wish).await?;
        Ok(())
    }

    async fn change_user(&self, change: UserChange) -> Result<()> {
        let admin = session(&self.db, &self.world.instance_admin).await?;
        let admin = admin.context("not signed in")?.instance_admin();
        let (admin, user) = (admin.context("no admin")?, self.member.user_id());
        let policy = PasswordSignIn::Everyone;
        self.db.change_user(&admin, user, change, policy).await?;
        Ok(())
    }

    /// Ends the link, and undoes what did it as far as that can be done.
    async fn end(&self, how: &str) -> Result<()> {
        let (db, owner, member) = (&self.db, &self.owner, &self.member);
        let (page, user) = (self.pages.restricted, self.member.user_id());
        match how {
            "withdrawn" => end_all(db, member, page).await?,
            "in the trash" => {
                db.trash_page(member, page).await?;
                assert!(visitor(db, &self.restricted).await?.is_none(), "{how}");
                db.restore_page(member, page, &PageRestore::Original)
                    .await?;
            }
            "in the trash with what is above" => {
                db.trash_page(owner, self.pages.root).await?;
                assert!(visitor(db, &self.restricted).await?.is_none(), "{how}");
                db.restore_page(owner, self.pages.root, &PageRestore::Original)
                    .await?;
            }
            "not allowed any more" => {
                self.let_the_owner_in().await?;
                self.set(owner, member, GrantChange::Remove).await?;
                assert!(visitor(db, &self.restricted).await?.is_none(), "{how}");
                let level = AccessLevel::Full;
                self.set(owner, member, GrantChange::Set { level }).await?;
            }
            "only an editor" => {
                self.let_the_owner_in().await?;
                let level = AccessLevel::Edit;
                self.set(owner, member, GrantChange::Set { level }).await?;
            }
            "restricted to somebody else" => {
                self.let_the_owner_in().await?;
                db.restrict_page(owner, page, RestrictKeep::OnlyMe).await?;
            }
            "shared like what is above" => {
                db.inherit_page_access(member, page).await?;
            }
            "a guest" => {
                let role = async |role| db.change_role(owner, user, role).await;
                role(WorkspaceRole::Guest).await?;
                assert!(visitor(db, &self.restricted).await?.is_none(), "{how}");
                role(WorkspaceRole::Member).await?;
            }
            "not in the workspace" => db.remove_member(owner, user).await?,
            "a disabled account" => {
                self.change_user(UserChange::Disable).await?;
                assert!(visitor(db, &self.restricted).await?.is_none(), "{how}");
                self.change_user(UserChange::Enable).await?;
            }
            "its date" => {
                let past = "UPDATE public_links SET ends_at = now() - interval '1 second'
                             WHERE page_id = $1::uuid";
                self.test_db.run(past, &[&page.0.to_string()]).await?;
                assert!(visitor(db, &self.restricted).await?.is_none(), "{how}");
            }
            "its date, and nobody asks" => {
                let past = "UPDATE public_links SET ends_at = now() - interval '1 second'
                             WHERE page_id = $1::uuid";
                self.test_db.run(past, &[&page.0.to_string()]).await?;
                db.clean_up().await;
            }
            other => anyhow::bail!("{other}?"),
        }
        Ok(())
    }
}

#[tokio::test]
async fn a_link_ends_for_good_and_the_log_says_why() -> Result<()> {
    for (how, line, also_the_diary) in [
        ("withdrawn", "member-a public_link_ended withdrawn", false),
        (
            "in the trash",
            "member-a public_link_ended page_trashed",
            false,
        ),
        (
            "in the trash with what is above",
            "owner-a public_link_ended page_trashed",
            false,
        ),
        (
            "not allowed any more",
            "owner-a public_link_ended keeper_lost_access",
            false,
        ),
        (
            "only an editor",
            "owner-a public_link_ended keeper_lost_access",
            false,
        ),
        (
            "restricted to somebody else",
            "owner-a public_link_ended keeper_lost_access",
            false,
        ),
        (
            "shared like what is above",
            "member-a public_link_ended keeper_lost_access",
            false,
        ),
        (
            "a guest",
            "owner-a public_link_ended keeper_lost_access",
            true,
        ),
        (
            "not in the workspace",
            "owner-a public_link_ended keeper_lost_access",
            true,
        ),
        (
            "a disabled account",
            "- public_link_ended keeper_disabled",
            true,
        ),
        ("its date", "- public_link_ended expired", false),
        (
            "its date, and nobody asks",
            "- public_link_ended expired",
            false,
        ),
    ] {
        let stage = Stage::new().await?;
        let db = &stage.db;
        let before = visitor(db, &stage.restricted).await?.context("too early")?;
        let made = log(&stage.test_db).await?.len();
        let mut signals = db.signals();
        stage.end(how).await.context(how)?;

        assert!(visitor(db, &stage.restricted).await?.is_none(), "{how}");
        // Also for somebody who has opened it before.
        let page = db.visited_page(&before, before.page_id()).await;
        assert!(is_no_page(page), "{how}");
        let rows = "SELECT id::text FROM public_links WHERE page_id = $1::uuid";
        let page = stage.pages.restricted.0.to_string();
        let rows = stage.test_db.texts(rows, &[&page]).await?;
        assert!(rows.is_empty(), "{how}: its row is still there");
        let diary = visitor(db, &stage.diary).await?;
        assert_eq!(diary.is_none(), also_the_diary, "{how}");
        assert!(visitor(db, &stage.other).await?.is_some(), "{how}");
        // Whoever has one of the pages open is told to read it again, and nobody about the page of another link.
        let told = named(&mut signals);
        assert!(told.contains(&stage.pages.restricted), "{how}");
        assert!(
            !also_the_diary || told.contains(&stage.pages.diary),
            "{how}"
        );
        assert!(!told.contains(&stage.beds), "{how}");

        let lines = log(&stage.test_db).await?.split_off(made);
        let expected = vec![line; 1 + usize::from(also_the_diary)];
        assert_eq!(lines, expected, "{how}");
        stage.test_db.close().await?;
    }
    Ok(())
}

/// The right of whoever keeps a link may come from a group, or from what the page is in.
#[tokio::test]
async fn a_link_ends_with_a_right_that_its_keeper_had_another_way() -> Result<()> {
    for how in ["out of the group", "without the group", "moved away"] {
        let stage = Stage::new().await?;
        let (db, a) = (&stage.db, &stage.world.a);
        let family = a.group_of(&stage.test_db, "Board", &[&a.member]).await?;
        let through_the_group = "UPDATE access_grants SET user_id = NULL, group_id = $1::uuid
                                  WHERE access_list_id = $2::uuid";
        let list = stage.pages.restricted_list.0.to_string();
        stage
            .test_db
            .run(through_the_group, &[&family.0.to_string(), &list])
            .await?;
        assert!(visitor(db, &stage.restricted).await?.is_some(), "too early");
        let (ended, kept) = match how {
            "out of the group" => {
                db.remove_group_member(&stage.owner, family, a.member.id)
                    .await?;
                (&stage.restricted, &stage.diary)
            }
            "without the group" => {
                db.delete_group(&stage.owner, family).await?;
                (&stage.restricted, &stage.diary)
            }
            _ => {
                // Into a space where they may only edit.
                let to = PageMove {
                    place: NewPlace::last_in(ParentRef::Space {
                        space_id: stage.pages.team.id,
                    }),
                    access_change: AccessChangeConsent::Accept,
                };
                db.move_page(&stage.member, stage.pages.diary, &to).await?;
                (&stage.diary, &stage.restricted)
            }
        };
        assert!(visitor(db, ended).await?.is_none(), "{how}");
        assert!(visitor(db, kept).await?.is_some(), "{how}");
        let last = log(&stage.test_db).await?.pop();
        let last = last.context("no line")?;
        assert!(last.ends_with("keeper_lost_access"), "{how}: {last}");
        stage.test_db.close().await?;
    }
    Ok(())
}

#[tokio::test]
async fn an_admin_ends_all_links_of_the_workspace_and_nobody_makes_one() -> Result<()> {
    let stage = Stage::new().await?;
    let db = &stage.db;
    let before = log(&stage.test_db).await?.len();
    let refused = db
        .set_public_links(&stage.member, PublicLinksSwitch::Off)
        .await;
    assert!(refused.is_err(), "a member did it");
    for _ in 0..2 {
        db.set_public_links(&stage.owner, PublicLinksSwitch::Off)
            .await?;
    }
    for link in [&stage.restricted, &stage.diary, &stage.other] {
        assert!(visitor(db, link).await?.is_none());
    }
    let lines = log(&stage.test_db).await?.split_off(before);
    let ended = "owner-a public_link_ended turned_off";
    assert_eq!(
        lines,
        ["owner-a public_links_turned_off", ended, ended, ended]
    );
    assert!(publish(db, &stage.member, stage.pages.diary).await.is_err());

    db.set_public_links(&stage.owner, PublicLinksSwitch::On)
        .await?;
    assert!(visitor(db, &stage.diary).await?.is_none(), "it came back");
    let (_, again) = publish(db, &stage.member, stage.pages.diary).await?;
    assert!(visitor(db, &again).await?.is_some());
    stage.test_db.close().await
}

/// Nobody is left to answer for them, and its log goes as well.
#[tokio::test]
async fn links_go_with_their_workspace() -> Result<()> {
    let stage = Stage::new().await?;
    let slug = stage.world.a.slug.clone().try_into()?;
    stage.db.delete_workspace(&stage.owner, &slug).await?;
    for link in [&stage.restricted, &stage.diary, &stage.other] {
        assert!(visitor(&stage.db, link).await?.is_none());
    }
    stage.test_db.close().await
}
