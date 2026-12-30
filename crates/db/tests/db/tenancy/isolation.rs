//! Somebody who is in two workspaces. Their id is the same in both, so a statement that forgets the
//! workspace would reach from one into the other, and tests with people of one workspace do not see it.

use anyhow::{Context as _, Result};
use zettel_api::{
    AccessLevel, ApiErrorCode, ApiTokenSecret, CommentBody, GroupName, Inline, InviteRole,
    InviteViewer, NewApiToken, NewThread, NotificationState, RestrictKeep, SpaceAssistant,
    SpaceEdit, SpaceOrder, TakeoverReason, ThreadTarget, TokenLifetime, TokenName, TokenScope,
    WorkspaceName, WorkspaceRole, WorkspaceSlug,
};
use zettel_db::{Db, Invitee, Scope};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Fixture, PageWorld, PublicWorld, World, words};

use super::invites::{invite, link, made};
use super::{EVERYWHERE, code, furnish, tenant_rows};
use crate::access::{new_space, person, set};
use crate::support::{scope, session, world};

/// Gives the owner of both workspaces an API token, a place in a group and an open invite in this one.
async fn settle_in(db: &Db, world: &World, fixture: &Fixture, n: u8) -> Result<Scope> {
    let both = scope(db, &world.both, fixture.id).await?;
    let new = NewApiToken {
        name: TokenName::try_from(fixture.slug.clone())?,
        scope: TokenScope::Read,
        reach: EVERYWHERE,
        lifetime: TokenLifetime::Week,
    };
    db.create_api_token(&both, &new, &ApiTokenSecret::from_bytes(&[n; 32]))
        .await?;
    db.add_group_member(&both, fixture.group, world.both.id)
        .await?;
    invite(db, &both, InviteRole::Member, n).await?;
    Ok(both)
}

/// Everybody who wrote a comment is mentioned in the text of its page, everywhere. Nothing writes that table yet.
const MENTIONED: &str = "INSERT INTO page_mentions (workspace_id, page_id, mention_id, user_id)
     SELECT workspace_id, page_id, id::text, author_id FROM comments";

/// A thread about words was deleted on every page that has a thread, everywhere, and its mark is still in the
/// text. Only a room puts such a mark there, and none is here.
const LEFT: &str = "INSERT INTO comment_marks_left (workspace_id, page_id, thread_id, deleted_by)
     SELECT workspace_id, page_id, gen_random_uuid(), created_by FROM comment_threads";

/// A new thread that mentions the owner and the member of each workspace, and whoever is in both.
fn to_everybody(world: &World) -> Result<NewThread> {
    let (a, b) = (&world.a, &world.b);
    let everybody = [
        a.owner.id,
        a.member.id,
        b.owner.id,
        b.member.id,
        world.both.id,
    ];
    let mut text = words("Everybody: ");
    let mentions = everybody.iter();
    text.extend(mentions.map(|&user_id| Inline::Mention { id: None, user_id }));
    Ok(NewThread {
        target: ThreadTarget::Page,
        text: CommentBody::try_from(text)?,
    })
}

/// In each workspace its admin begins a thread on `root` and mentions people of both. Whoever made the page and
/// whoever is mentioned and is there is told, and nobody of the other one.
pub(super) async fn tell_everywhere(
    (test_db, db): (&TestDb, &Db),
    world: &World,
    pages: [&PageWorld; 2],
) -> Result<()> {
    test_db.run(MENTIONED, &[]).await?;
    let new = to_everybody(world)?;
    for (workspace, pages) in [&world.a, &world.b].into_iter().zip(pages) {
        let admin = scope(db, &workspace.admin, workspace.id).await?;
        db.create_thread(&admin, pages.root, &new).await?;
    }
    test_db.run(LEFT, &[]).await?;
    let told = "SELECT count(*)::text FROM notifications GROUP BY workspace_id";
    let told = test_db.texts(told, &[]).await?;
    assert_eq!(told, [Some("3".to_owned()), Some("3".to_owned())]);
    Ok(())
}

/// A group of the provider let everybody in, everywhere.
pub(super) const BY_A_RULE: &str =
    "INSERT INTO membership_rules (workspace_id, user_id, provider_group, role, follows)
     SELECT workspace_id, user_id, 'family', 'guest', TRUE FROM memberships";

/// Workspace B, and what it held at the beginning.
struct Untouched<'a> {
    db: &'a TestDb,
    world: &'a World,
    rows: Vec<(String, String)>,
}

impl Untouched<'_> {
    async fn after(&self, what: &str) -> Result<()> {
        let now = tenant_rows(self.db, self.world.b.id).await?;
        assert_eq!(now, self.rows, "{what} reached into the other workspace");
        Ok(())
    }
}

#[tokio::test]
async fn nothing_done_in_one_workspace_reaches_into_the_other() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = furnish(&test_db, &world.a).await?;
    let elsewhere = furnish(&test_db, &world.b).await?;
    for (workspace, pages) in [(&world.a, &pages), (&world.b, &elsewhere)] {
        PublicWorld::create(&test_db, workspace, pages).await?;
    }
    tell_everywhere((&test_db, &db), &world, [&pages, &elsewhere]).await?;
    let both = settle_in(&db, &world, &world.a, 1).await?;
    let elsewhere = settle_in(&db, &world, &world.b, 2).await?;
    test_db.run(BY_A_RULE, &[]).await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let b = Untouched {
        db: &test_db,
        world: &world,
        rows: tenant_rows(&test_db, world.b.id).await?,
    };
    assert!(
        b.rows.iter().all(|(_, rows)| !rows.is_empty()),
        "an empty table proves nothing"
    );

    let tokens = db.api_tokens(&both).await?;
    let names: Vec<_> = tokens.iter().map(|token| token.name.as_str()).collect();
    assert_eq!(names, ["a"], "only the token for this workspace");
    let theirs = db.api_tokens(&elsewhere).await?;
    let foreign = db.revoke_api_token(&both, theirs[0].id).await;
    assert_eq!(code(foreign), Some(ApiErrorCode::NotFound));
    b.after("revoking").await?;
    db.revoke_api_token(&both, tokens[0].id).await?;
    b.after("revoking the token of this workspace").await?;

    // What is said in one workspace tells nobody in the other, whoever it mentions, and what somebody was told
    // there is not in their inbox here: not to read, and not to mark.
    let theirs = db.notifications(&elsewhere, None, None).await?;
    let theirs = theirs.notifications.first().context("nothing there")?.id;
    let mine = db.notifications(&both, None, None).await?;
    let [mine] = &mine.notifications[..] else {
        anyhow::bail!("{mine:?}");
    };
    assert_eq!(mine.page.page_id, pages.root);
    let read = NotificationState::Read;
    let foreign = db.set_notification_state(&both, theirs, read).await;
    assert_eq!(code(foreign), Some(ApiErrorCode::NotFound));
    let foreign = db.set_notifications_read(&both, theirs).await;
    assert_eq!(code(foreign), Some(ApiErrorCode::NotFound));
    db.set_notification_state(&both, mine.id, read).await?;
    let new = to_everybody(&world)?;
    let more = db.create_thread(&owner, pages.root, &new).await?;
    let newest = db.notifications(&both, None, None).await?;
    let newest = newest.notifications.first().context("nothing here")?.id;
    db.set_notifications_read(&both, newest).await?;
    let _ = db.delete_thread(&owner, (pages.root, more.id)).await?;
    b.after("comments and what is told of them").await?;

    let family = GroupName::try_from("Family".to_owned())?;
    db.rename_group(&both, world.a.group, &family).await?;
    db.remove_group_member(&both, world.a.group, world.both.id)
        .await?;
    db.add_group_member(&both, world.a.group, world.both.id)
        .await?;
    b.after("changing a group").await?;
    db.renew_invite_link(&both, world.a.invite, &link(3))
        .await?;
    db.revoke_invite(&both, world.a.invite).await?;
    b.after("changing an invite").await?;

    let new = new_space("Kitchen", Some(AccessLevel::Edit))?;
    let space = db.create_space(&both, &new).await?.id;
    let order = SpaceOrder::First;
    db.edit_space(&both, space, &SpaceEdit::Reorder { order })
        .await?;
    let guest = person(&world.a.guest);
    db.set_space_grant(&both, space, set(guest, AccessLevel::View))
        .await?;
    db.delete_space(&both, space).await?;
    db.set_space_assistant(&owner, pages.team.id, SpaceAssistant::Closed)
        .await?;
    db.withdraw_from_ai(&owner).await?;
    db.choose_assistant(&both, None).await?;
    b.after("changing spaces and the assistant").await?;
    db.set_page_grant(&owner, pages.root, set(guest, AccessLevel::View))
        .await?;
    db.restrict_page(&owner, pages.root, RestrictKeep::CurrentPeople)
        .await?;
    db.restrict_page(&owner, pages.root, RestrictKeep::OnlyMe)
        .await?;
    db.inherit_page_access(&owner, pages.root).await?;
    b.after("sharing a page").await?;
    let reason = TakeoverReason::try_from("Nobody is left".to_owned())?;
    db.take_over(&both, pages.orphaned_list, &reason).await?;
    b.after("taking over").await?;

    for role in [WorkspaceRole::Member, WorkspaceRole::Owner] {
        db.change_role(&owner, world.both.id, role).await?;
        b.after("changing a role").await?;
    }
    let both = settle_in(&db, &world, &world.a, 4).await?;
    db.remove_member(&both, world.both.id).await?;
    b.after("leaving").await?;
    db.delete_group(&owner, world.a.group).await?;
    b.after("deleting a group").await?;
    let name = WorkspaceName::try_from("Renamed".to_owned())?;
    db.rename_workspace(&owner, &name).await?;
    b.after("renaming").await?;
    db.delete_workspace(&owner, &WorkspaceSlug::try_from("a".to_owned())?)
        .await?;
    b.after("deleting").await?;
    // Their other membership is as good as before.
    let still = scope(&db, &world.both, world.b.id).await?;
    assert_eq!(still.shown_role(), WorkspaceRole::Owner);
    test_db.close().await
}

#[tokio::test]
async fn being_removed_from_one_workspace_leaves_the_other() -> Result<()> {
    let (test_db, world, db) = world().await?;
    settle_in(&db, &world, &world.a, 1).await?;
    settle_in(&db, &world, &world.b, 2).await?;
    let b = Untouched {
        db: &test_db,
        world: &world,
        rows: tenant_rows(&test_db, world.b.id).await?,
    };
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    db.remove_member(&owner, world.both.id).await?;
    b.after("removing somebody").await?;
    test_db.close().await
}

/// What the maker of an invite and whoever looks at it are elsewhere does not count.
#[tokio::test]
async fn an_invite_asks_about_its_own_workspace_only() -> Result<()> {
    let (test_db, world, db) = world().await?;
    settle_in(&db, &world, &world.a, 1).await?;
    sqlx::query("UPDATE memberships SET role = 'member' WHERE user_id = $1 AND workspace_id = $2")
        .bind(world.both.id.0)
        .bind(world.a.id.0)
        .execute(test_db.pool())
        .await?;
    let shown = db.preview_invite(&link(1), None).await;
    let invalid = Some(ApiErrorCode::LinkInvalid);
    assert_eq!(
        code(shown),
        invalid,
        "its maker is an owner of the other one"
    );
    let outsider = session(&db, &world.outsider).await?.context("signed in")?;
    let invitee = Invitee::Current(&outsider);
    assert_eq!(code(db.accept_invite(&link(1), invitee).await), invalid);

    let member = session(&db, &world.b.member).await?;
    let token = made(&world.a.invite_token)?;
    let shown = db.preview_invite(&token, member.as_ref()).await?;
    let is_new = matches!(shown.viewer, InviteViewer::SignedIn { .. });
    assert!(is_new, "a member of the other one: {:?}", shown.viewer);
    test_db.close().await
}
