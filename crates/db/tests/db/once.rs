//! A change that is asked for twice with one key happens once.

use std::sync::Arc;

use anyhow::{Context as _, Result};
use zettel_api::{
    ApiErrorCode, ApiTokenSecret, ChangeKey, CommentBody, DisplayName, GroupName, InviteLabel,
    InviteLifetime, InviteRole, InviteToken, Made, McpWrites, NewApiToken, NewInvite, NewPage,
    NewPassword, NewTag, NewThread, NewWorkspace, PageOrder, PageTitle, ResetToken, SubpageCopy,
    TagName, ThreadTarget, TokenLifetime, TokenName, TokenReach, TokenScope, WorkspaceName,
    WorkspaceSlug,
};
use zettel_db::approval::{Approver, Deed};
use zettel_db::{
    Channel, Db, DbError, DoneAlready, Invitee, NamedChange, PasswordHash, Principal, Scope,
    SecretHash,
};
use zettel_test_support::fixtures::{Actor, PageWorld, World, words};
use zettel_test_support::{MIGRATOR, TestDb};

use crate::support::{copy_pages, principal, refused_as, session, world};

const ONCE: Option<ApiErrorCode> = Some(ApiErrorCode::AlreadyDone);

fn change(key: ChangeKey, body: &str) -> NamedChange {
    NamedChange::new(key, "POST", "/api/somewhere", body.as_bytes())
}

/// The actor at a browser, who asks for `change`.
async fn asks(db: &Db, actor: &Actor, change: NamedChange) -> Result<Principal> {
    Ok(principal(db, actor).await?.naming(Some(change)))
}

struct Stage {
    test_db: TestDb,
    world: World,
    db: Db,
    pages: PageWorld,
}

impl Stage {
    async fn new() -> Result<Self> {
        let (test_db, world, db) = world().await?;
        let pages = PageWorld::create(&test_db, &world.a).await?;
        Ok(Self {
            test_db,
            world,
            db,
            pages,
        })
    }

    async fn enter(&self, caller: &Principal) -> Result<Scope> {
        Ok(self.db.enter(caller, self.world.a.id).await?)
    }

    async fn page(&self, scope: &Scope) -> Result<Made, DbError> {
        let title = PageTitle::try_from("Soup".to_owned());
        let page = NewPage {
            parent: self.pages.team.top(),
            order: PageOrder::Last,
            title: title.map_err(|error| DbError::Internal(error.into()))?,
            icon: None,
            markdown: None,
        };
        let page = self.db.create_page(scope, &page).await?;
        Ok(Made::Page {
            page_id: page.node.id,
        })
    }

    async fn soups(&self) -> Result<usize> {
        let soups = "SELECT id::text FROM pages WHERE title = 'Soup'";
        Ok(self.test_db.texts(soups, &[]).await?.len())
    }

    async fn keys(&self) -> Result<usize> {
        let keys = "SELECT encode(key_sha256, 'hex') FROM done_changes";
        Ok(self.test_db.texts(keys, &[]).await?.len())
    }
}

#[tokio::test]
async fn of_two_at_once_one_makes_a_page_and_the_other_is_told_which() -> Result<()> {
    let stage = Stage::new().await?;
    let caller = change(ChangeKey::generate(), "a page");
    let caller = asks(&stage.db, &stage.world.a.member, caller).await?;
    let scope = stage.enter(&caller).await?;
    let (one, two) = tokio::join!(stage.page(&scope), stage.page(&scope));
    let answers = [one, two];
    let made: Vec<_> = answers.iter().filter_map(|it| it.as_ref().ok()).collect();
    let refused = answers
        .iter()
        .find(|it| it.is_err())
        .context("both did it")?;
    assert!(matches!(refused, Err(DbError::Refused(it)) if Some(it.code) == ONCE));
    let [made] = made.as_slice() else {
        anyhow::bail!("{answers:?}");
    };
    let told = stage.db.done_already(&caller).await?;
    assert_eq!(told, Some(DoneAlready { made: Some(**made) }));
    assert_eq!((stage.soups().await?, stage.keys().await?), (1, 1));
    stage.test_db.close().await
}

#[tokio::test]
async fn a_change_without_a_key_happens_as_often_as_it_is_asked_for() -> Result<()> {
    let stage = Stage::new().await?;
    let scope = stage
        .enter(&principal(&stage.db, &stage.world.a.member).await?)
        .await?;
    for _ in 0..2 {
        stage.page(&scope).await?;
    }
    assert_eq!((stage.soups().await?, stage.keys().await?), (2, 0));
    stage.test_db.close().await
}

#[derive(Debug)]
struct Never;

impl Approver for Never {
    fn approves(&self, _: &Deed) -> bool {
        false
    }

    fn look_of_title(&self, title: &str) -> String {
        title.to_owned()
    }

    fn look_of_name(&self, name: &str) -> String {
        name.to_owned()
    }
}

/// So a program that only asks what a change would do can go on with the same key.
#[tokio::test]
async fn a_change_that_was_undone_or_refused_uses_no_key_up() -> Result<()> {
    let stage = Stage::new().await?;
    let caller = change(ChangeKey::generate(), "a page");
    let caller = asks(&stage.db, &stage.world.a.member, caller).await?;
    let scope = stage.enter(&caller).await?;
    let refused = stage.page(&scope.clone().asking(Arc::new(Never))).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::Conflict));
    assert_eq!(stage.db.done_already(&caller).await?, None);
    stage.page(&scope).await?;
    assert_eq!((stage.soups().await?, stage.keys().await?), (1, 1));
    stage.test_db.close().await
}

#[tokio::test]
async fn a_key_belongs_to_one_change_of_one_account() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a) = (&stage.db, &stage.world.a);
    let key = ChangeKey::generate();
    let first = asks(db, &a.member, change(key, "a page")).await?;
    stage.page(&stage.enter(&first).await?).await?;

    // Another body, another address and another method.
    for other in [
        change(key, "another page"),
        NamedChange::new(key, "POST", "/api/elsewhere", b"a page"),
        NamedChange::new(key, "PUT", "/api/somewhere", b"a page"),
    ] {
        let other = asks(db, &a.member, other).await?;
        let refused = stage.page(&stage.enter(&other).await?).await;
        assert_eq!(refused_as(refused), Some(ApiErrorCode::BadRequest));
        assert_eq!(db.done_already(&other).await?, None);
    }
    assert_eq!(stage.soups().await?, 1);

    // Somebody else does not learn that it was used, and uses it as well.
    let owner = asks(db, &a.owner, change(key, "a page")).await?;
    assert_eq!(db.done_already(&owner).await?, None);
    stage.page(&stage.enter(&owner).await?).await?;
    assert_eq!((stage.soups().await?, stage.keys().await?), (2, 2));
    stage.test_db.close().await
}

/// All that an account signs in with shares its keys, and each is told only what it may see.
#[tokio::test]
async fn a_token_has_the_keys_of_its_owner_and_learns_nothing_new_by_them() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a) = (&stage.db, &stage.world.a);
    let program = async |space, named| {
        let write = TokenScope::Write;
        let secret = a.space_token(&stage.test_db, &a.member, write, space);
        let secret = SecretHash::of(&ApiTokenSecret::try_from(secret.await?)?);
        let token = db.principal_by_token(&secret, Channel::Rest).await?;
        anyhow::Ok(token.context("no token")?.naming(Some(named)))
    };
    let named = change(ChangeKey::generate(), "a page");
    let made = stage
        .page(&stage.enter(&asks(db, &a.member, named).await?).await?)
        .await?;
    for (space, sees) in [(stage.pages.team.id, true), (stage.pages.closed.id, false)] {
        let program = program(space, named).await?;
        let again = stage.page(&stage.enter(&program).await?).await;
        assert_eq!(refused_as(again), ONCE);
        let told = db.done_already(&program).await?;
        let made = sees.then_some(made);
        assert_eq!(told, Some(DoneAlready { made }), "sees it: {sees}");
    }
    assert_eq!(stage.soups().await?, 1);
    stage.test_db.close().await
}

/// Everything that can be made, by whoever may, and what they are told once it is out of their sight.
#[tokio::test]
async fn whoever_asks_again_is_told_what_was_made_while_they_can_see_it() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a) = (&stage.db, &stage.world.a);
    let ask = async |actor: &Actor| asks(db, actor, change(ChangeKey::generate(), "it")).await;
    let hide = async |sql: &'static str| stage.test_db.run(sql, &[]).await.map(drop);
    let sees = async |caller: &Principal, made: Option<Made>, what: &str| {
        let told = db.done_already(caller).await?;
        assert_eq!(told, Some(DoneAlready { made }), "{what}");
        anyhow::Ok(())
    };

    let caller = ask(&a.member).await?;
    let page = stage.page(&stage.enter(&caller).await?).await?;
    sees(&caller, Some(page), "a page").await?;
    hide("DELETE FROM pages WHERE title = 'Soup'").await?;
    sees(&caller, None, "a page that is gone").await?;

    let caller = ask(&a.admin).await?;
    let admin = stage.enter(&caller).await?;
    let group = GroupName::try_from("Cooks".to_owned())?;
    let group_id = db.create_group(&admin, &group).await?.id;
    let group = Made::Group { group_id };
    sees(&caller, Some(group), "a group").await?;

    let caller = ask(&a.admin).await?;
    let admin = stage.enter(&caller).await?;
    let new = NewInvite {
        role: InviteRole::Member,
        label: InviteLabel::try_from(String::new())?,
        lifetime: InviteLifetime::Week,
    };
    let link = SecretHash::of(&InviteToken::from_bytes(&[9; 32]));
    let invite_id = db.create_invite(&admin, &new, &link).await?.id;
    sees(&caller, Some(Made::Invite { invite_id }), "an invite").await?;
    hide("UPDATE memberships SET role = 'member' WHERE role = 'admin'").await?;
    sees(&caller, None, "an invite, for one who is no admin").await?;

    let caller = ask(&a.member).await?;
    let new = NewApiToken {
        name: TokenName::try_from("Backup".to_owned())?,
        scope: TokenScope::Read,
        reach: TokenReach::Workspace {
            mcp: McpWrites::Refused,
        },
        lifetime: TokenLifetime::Week,
    };
    let secret = ApiTokenSecret::from_bytes(&[8; 32]);
    let member = stage.enter(&caller).await?;
    let token_id = db.create_api_token(&member, &new, &secret).await?.id;
    sees(&caller, Some(Made::Token { token_id }), "a token").await?;
    hide("DELETE FROM api_tokens WHERE name = 'Backup'").await?;
    sees(&caller, None, "a token that is revoked").await?;

    let root = &stage.world.instance_admin;
    let named = change(ChangeKey::generate(), "a workspace");
    let person = session(db, root).await?.context("not signed in")?;
    let person = person.naming(Some(named));
    let new = NewWorkspace {
        name: WorkspaceName::try_from("Kitchen".to_owned())?,
        slug: WorkspaceSlug::from_name("Kitchen"),
    };
    let workspace_id = db.create_workspace(&person, &new).await?.id;
    let workspace = Made::Workspace { workspace_id };
    assert_eq!(refused_as(db.create_workspace(&person, &new).await), ONCE);
    let caller = Principal::from(person);
    sees(&caller, Some(workspace), "a workspace").await?;
    hide("DELETE FROM memberships m USING workspaces w WHERE w.id = m.workspace_id AND w.name = 'Kitchen'")
        .await?;
    sees(&caller, None, "a workspace that they have left").await?;
    stage.test_db.close().await
}

/// Neither gets as far as a transaction the second time: the link is used up, and nobody is in the workspace.
#[tokio::test]
async fn what_the_first_request_took_away_does_not_hide_that_it_was_done() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a) = (&stage.db, &stage.world.a);
    let named = change(ChangeKey::generate(), "yes");
    let person = session(db, &stage.world.outsider).await?;
    let person = person.context("not signed in")?.naming(Some(named));
    let link = SecretHash::of(&InviteToken::try_from(a.invite_token.clone())?);
    let accept = async || db.accept_invite(&link, Invitee::Current(&person)).await;
    accept().await?;
    assert_eq!(refused_as(accept().await), Some(ApiErrorCode::LinkInvalid));
    let joined = Made::Workspace { workspace_id: a.id };
    let told = db.done_already(&Principal::from(person)).await?;
    assert_eq!(told, Some(DoneAlready { made: Some(joined) }));

    let caller = asks(db, &a.member, change(ChangeKey::generate(), "leave")).await?;
    let member = stage.enter(&caller).await?;
    db.remove_member(&member, a.member.id).await?;
    let again = db.enter(&caller, a.id).await;
    assert_eq!(refused_as(again), Some(ApiErrorCode::NotFound));
    let told = db.done_already(&caller).await?;
    assert_eq!(told, Some(DoneAlready { made: None }));
    stage.test_db.close().await
}

#[tokio::test]
async fn a_key_is_kept_for_a_day() -> Result<()> {
    let stage = Stage::new().await?;
    let caller = change(ChangeKey::generate(), "a page");
    let caller = asks(&stage.db, &stage.world.a.member, caller).await?;
    let scope = stage.enter(&caller).await?;
    stage.page(&scope).await?;
    for (age, left) in [
        (
            "UPDATE done_changes SET at = now() - interval '23 hours 59 minutes'",
            1,
        ),
        ("UPDATE done_changes SET at = now() - interval '1 day'", 0),
    ] {
        stage.test_db.run(age, &[]).await?;
        stage.db.clean_up().await;
        assert_eq!(stage.keys().await?, left, "{age}");
    }
    stage.test_db.close().await
}

/// The oldest go, and only those of the account that has too many.
#[tokio::test]
async fn an_account_has_room_for_so_many_keys() -> Result<()> {
    let stage = Stage::new().await?;
    let a = &stage.world.a;
    let many = "INSERT INTO done_changes (user_id, key_sha256, request_sha256, at)
                SELECT u.id, sha256(n::text::bytea), sha256(''), now() - make_interval(secs => n)
                  FROM (VALUES ($1::uuid, 5003), ($2::uuid, 5000)) AS u (id, most),
                       generate_series(1, u.most) n";
    let ids = [&a.member, &a.owner].map(|actor| actor.id.0.to_string());
    let made = stage.test_db.run(many, &[&ids[0], &ids[1]]).await?;
    assert_eq!(made, 10_003);
    let caller = asks(
        &stage.db,
        &a.member,
        change(ChangeKey::generate(), "a page"),
    )
    .await?;
    stage.page(&stage.enter(&caller).await?).await?;
    // How many there are, and the number of the oldest that was made above.
    let kept = "SELECT concat_ws(' ', count(*), max(n)) FROM done_changes
                  LEFT JOIN generate_series(1, 5003) n ON key_sha256 = sha256(n::text::bytea)
                 WHERE user_id = $1::uuid";
    for (id, want) in ids.iter().zip(["5000 4999", "5000 5000"]) {
        let found = stage.test_db.texts(kept, &[id]).await?;
        assert_eq!(found, [Some(want.to_owned())]);
    }
    assert!(stage.db.done_already(&caller).await?.is_some());
    stage.test_db.close().await
}

/// What has no workspace: the account's own things, and what admins of the server do.
#[tokio::test]
async fn a_change_outside_of_workspaces_happens_once_as_well() -> Result<()> {
    let stage = Stage::new().await?;
    let named = change(ChangeKey::generate(), "a name");
    let person = session(&stage.db, &stage.world.outsider).await?;
    let person = person.context("not signed in")?.naming(Some(named));
    let name = |name: &str| DisplayName::try_from(name.to_owned());
    stage.db.update_profile(&person, &name("One")?).await?;
    let again = stage.db.update_profile(&person, &name("Two")?).await;
    assert_eq!(refused_as(again), ONCE);
    assert_eq!(stage.db.me(&person).await?.display_name.as_str(), "One");
    stage.test_db.close().await
}

/// A request can have a password in it. With only its hash, whoever reads the database could try out many.
#[tokio::test]
async fn what_is_stored_of_a_request_says_nothing_without_the_key() -> Result<()> {
    let stage = Stage::new().await?;
    let ask = "correct horse";
    let mut keys = Vec::new();
    for _ in 0..2 {
        let key = ChangeKey::generate();
        let caller = asks(&stage.db, &stage.world.a.member, change(key, ask)).await?;
        stage.page(&stage.enter(&caller).await?).await?;
        keys.push(key.0);
    }
    // The same request twice, and one cannot be told from the other.
    let requests = "SELECT DISTINCT encode(request_sha256, 'hex') FROM done_changes";
    assert_eq!(stage.test_db.texts(requests, &[]).await?.len(), 2);
    let rows = "SELECT to_jsonb(d)::text FROM done_changes d";
    let rows = format!("{:?}", stage.test_db.texts(rows, &[]).await?);
    for key in keys {
        let has_it = rows.contains(&key.to_string()) || rows.contains(&key.simple().to_string());
        assert!(!has_it, "{key} in {rows}");
    }
    stage.test_db.close().await
}

/// It is among those that would go for a new one, and is there all the same.
#[tokio::test]
async fn the_oldest_key_there_is_room_for_is_still_known() -> Result<()> {
    let stage = Stage::new().await?;
    let member = &stage.world.a.member;
    let caller = asks(&stage.db, member, change(ChangeKey::generate(), "a page")).await?;
    let scope = stage.enter(&caller).await?;
    stage.page(&scope).await?;
    let newer = "INSERT INTO done_changes (user_id, key_sha256, request_sha256, at)
                 SELECT $1::uuid, sha256(n::text::bytea), sha256(''), now() + make_interval(secs => n)
                   FROM generate_series(1, 4999) n";
    let id = member.id.0.to_string();
    assert_eq!(stage.test_db.run(newer, &[&id]).await?, 4999);
    for _ in 0..2 {
        assert_eq!(refused_as(stage.page(&scope).await), ONCE);
    }
    assert_eq!((stage.soups().await?, stage.keys().await?), (1, 5000));
    stage.test_db.close().await
}

#[tokio::test]
async fn a_copy_says_again_how_many_pages_it_leaves_out() -> Result<()> {
    let stage = Stage::new().await?;
    let caller = asks(
        &stage.db,
        &stage.world.a.member,
        change(ChangeKey::generate(), "a copy"),
    );
    let caller = caller.await?;
    let member = stage.enter(&caller).await?;
    let copy = copy_pages(&stage.db, &member, stage.pages.root, SubpageCopy::All).await?;
    assert!(copy.skipped_restricted > 0, "nothing was left out");
    let made = Made::Copy {
        page_id: copy.page.node.id,
        skipped_restricted: copy.skipped_restricted,
    };
    let told = stage.db.done_already(&caller).await?;
    assert_eq!(told, Some(DoneAlready { made: Some(made) }));
    stage.test_db.close().await
}

#[tokio::test]
async fn a_tag_is_made_once_and_named_to_those_who_know_it() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, member) = (&stage.db, &stage.world.a.member);
    let caller = asks(db, member, change(ChangeKey::generate(), "a tag")).await?;
    let scope = stage.enter(&caller).await?;
    let new = NewTag {
        name: TagName::try_from("Soup".to_owned())?,
        color: None,
    };
    let tag_id = db.create_tag(&scope, &new).await?.id;
    // Not that the name is taken.
    assert_eq!(refused_as(db.create_tag(&scope, &new).await), ONCE);
    let made = |made| Some(DoneAlready { made });
    let told = db.done_already(&caller).await?;
    assert_eq!(told, made(Some(Made::Tag { tag_id })));
    // A guest sees the tags on the pages that they read, and this one is on none.
    let guest = "UPDATE memberships SET role = 'guest' WHERE user_id = $1::uuid";
    stage
        .test_db
        .run(guest, &[&member.id.0.to_string()])
        .await?;
    assert_eq!(db.done_already(&caller).await?, made(None));
    stage.test_db.close().await
}

/// The id of a thread or a comment is for whoever reads the comments of its page, like the words in it.
#[tokio::test]
async fn a_thread_and_a_comment_are_named_to_those_who_read_the_page() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, guest) = (&stage.db, &stage.world.a.guest);
    let page = stage.pages.extended;
    let body = CommentBody::try_from(words("Who brings the map?"))?;
    let new = NewThread {
        target: ThreadTarget::Page,
        text: body.clone(),
    };
    let began = asks(db, guest, change(ChangeKey::generate(), "a thread")).await?;
    let scope = stage.enter(&began).await?;
    let thread_id = db.create_thread(&scope, page, &new).await?.id;
    assert_eq!(refused_as(db.create_thread(&scope, page, &new).await), ONCE);
    let answered = asks(db, guest, change(ChangeKey::generate(), "a comment")).await?;
    let scope = stage.enter(&answered).await?;
    let at = (page, thread_id);
    let comment_id = db.add_comment(&scope, at, &body).await?.id;
    assert_eq!(refused_as(db.add_comment(&scope, at, &body).await), ONCE);
    let made = |made| Some(DoneAlready { made });
    let thread = Made::Thread { thread_id };
    assert_eq!(db.done_already(&began).await?, made(Some(thread)));
    let comment = Made::Comment { comment_id };
    assert_eq!(db.done_already(&answered).await?, made(Some(comment)));
    // The guest is taken off the page, and is in the workspace as before.
    let off = "DELETE FROM access_grants WHERE user_id = $1::uuid";
    stage.test_db.run(off, &[&guest.id.0.to_string()]).await?;
    for caller in [&began, &answered] {
        assert_eq!(db.done_already(caller).await?, made(None));
    }
    stage.test_db.close().await
}

/// A database can have every migration of page bodies and files, and not this one, which has an older number.
#[tokio::test]
async fn an_older_migration_that_is_missing_is_made_up_for() -> Result<()> {
    let db = TestDb::new().await?;
    sqlx::raw_sql(
        "DROP TABLE done_changes;
         DELETE FROM _sqlx_migrations WHERE version IN (20261226000600, 20261227000410)",
    )
    .execute(db.pool())
    .await?;
    let last: i64 = sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations")
        .fetch_one(db.pool())
        .await?;
    assert!(last > 20_261_226_000_600, "{last}");
    MIGRATOR.run(db.pool()).await?;
    assert_eq!(db.texts("SELECT 'x' FROM done_changes", &[]).await?, []);
    db.close().await
}

/// Whoever holds a link has no session. What they sent, with the key and the link in it, says who they are.
#[tokio::test]
async fn a_change_by_a_link_belongs_to_the_account_it_is_for() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, key) = (&stage.db, ChangeKey::generate());
    let named = change(key, "a new password");
    let link = SecretHash::of(&ResetToken::try_from(stage.world.reset_token.clone())?);
    let password = PasswordHash::of(&NewPassword::try_from("correct horse".to_owned())?);
    assert_eq!(db.done_already_by_somebody(named).await?, None);
    db.reset_password(&link, &password, Some(named)).await?;
    let done = Some(DoneAlready { made: None });
    assert_eq!(db.done_already_by_somebody(named).await?, done);
    for other in [
        change(key, "another"),
        change(ChangeKey::generate(), "a new password"),
    ] {
        assert_eq!(db.done_already_by_somebody(other).await?, None);
    }
    let owner = "SELECT user_id::text FROM done_changes";
    let outsider = stage.world.outsider.id.0.to_string();
    assert_eq!(stage.test_db.texts(owner, &[]).await?, [Some(outsider)]);
    stage.test_db.close().await
}
