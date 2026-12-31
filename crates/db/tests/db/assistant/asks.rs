//! The assistant of the server, which reads for the person who asked it: when it may, and that it does nothing else.

use std::collections::BTreeSet;

use anyhow::{Context as _, Result};
use zettel_api::{
    AccessLevel, ApiErrorCode, FileId, PageId, PageOrder, PartOf, SpaceAssistant, UserId,
    WorkspaceId, WorkspaceRole,
};
use zettel_db::{Authority, Db, Principal, Reach, Refusal, Scope};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, AssistantWorld, PageWorld};

use super::address;
use super::asked::Asking;
use crate::support::{refusal, refused_as, scope, session_hash, world};

/// `actor` as the assistant shows them.
async fn asking(db: &Db, actor: &Actor) -> Result<Principal> {
    let found = db.assistant_by_session(&session_hash(actor)?).await?;
    found.context("not signed in")
}

async fn enters(db: &Db, actor: &Actor, workspace: WorkspaceId) -> Result<Option<Refusal>> {
    let entered = db.enter(&asking(db, actor).await?, workspace).await;
    Ok(match entered {
        Ok(_) => None,
        refused => Some(refusal(refused)?),
    })
}

/// Takes something away with one statement, asks, and puts it back with another.
async fn without(
    (test_db, db): (&TestDb, &Db),
    (actor, workspace): (&Actor, WorkspaceId),
    [take, put_back]: [&'static str; 2],
) -> Result<Option<Refusal>> {
    let id = workspace.0.to_string();
    anyhow::ensure!(test_db.run(take, &[&id]).await? > 0, "{take}");
    let refused = enters(db, actor, workspace).await?;
    anyhow::ensure!(test_db.run(put_back, &[&id]).await? > 0, "{put_back}");
    let again = enters(db, actor, workspace).await?;
    anyhow::ensure!(again.is_none(), "{put_back}: {again:?}");
    Ok(refused)
}

#[tokio::test]
async fn the_assistant_asks_only_while_the_workspace_has_it_and_its_person_agrees() -> Result<()> {
    let (test_db, world, db) = world().await?;
    AssistantWorld::create(&test_db, &world.a).await?;
    let (a, owner) = (world.a.id, &world.a.owner);
    assert_eq!(enters(&db, owner, a).await?, None);
    let not_agreed = Some(Refusal::ASSISTANT_NOT_AGREED);
    assert_eq!(enters(&db, &world.a.member, a).await?, not_agreed);
    // Whoever is not there is told what everybody is told.
    let stranger = enters(&db, &world.b.owner, a).await?;
    assert_eq!(stranger, Some(Refusal::NO_WORKSPACE));
    assert_eq!(
        enters(&db, owner, world.b.id).await?,
        Some(Refusal::NO_WORKSPACE)
    );

    let both = (&test_db, &db);
    let off = Some(Refusal::ASSISTANT_OFF);
    // There is one connection with one model, and the owners of the workspace agree again.
    let chosen = "INSERT INTO ai_workspaces (workspace_id, connection_id, model)
                  SELECT $1::uuid, connection_id, model FROM ai_models";
    let offered = "INSERT INTO ai_connection_workspaces (workspace_id, connection_id)
                   SELECT $1::uuid, id FROM ai_connections";
    let agreed = "INSERT INTO ai_agreements (workspace_id, user_id, origin)
                  SELECT m.workspace_id, m.user_id, c.origin FROM memberships m, ai_connections c
                   WHERE m.workspace_id = $1::uuid AND m.role = 'owner'";
    for (take, put_back, refused) in [
        (
            "DELETE FROM ai_workspaces WHERE workspace_id = $1::uuid",
            chosen,
            off,
        ),
        (
            "DELETE FROM ai_connection_workspaces WHERE workspace_id = $1::uuid",
            offered,
            off,
        ),
        (
            "DELETE FROM ai_agreements WHERE workspace_id = $1::uuid",
            agreed,
            not_agreed,
        ),
        // The admin of the server sends everything elsewhere: nobody has agreed to that.
        (
            "UPDATE ai_connections SET origin = 'http://127.0.0.1:10', address = 'http://127.0.0.1:10/v1'
              WHERE id IN (SELECT connection_id FROM ai_workspaces WHERE workspace_id = $1::uuid)",
            "UPDATE ai_connections SET origin = 'http://127.0.0.1:9', address = 'http://127.0.0.1:9/v1'
              WHERE id IN (SELECT connection_id FROM ai_workspaces WHERE workspace_id = $1::uuid)",
            not_agreed,
        ),
    ] {
        let found = without(both, (owner, a), [take, put_back]).await?;
        assert_eq!(found, refused, "{take}");
    }

    // What the person does at a browser counts for the next request of the assistant.
    let person = scope(&db, owner, a).await?;
    db.withdraw_from_ai(&person).await?;
    assert_eq!(enters(&db, owner, a).await?, not_agreed);
    db.agree_to_ai(&person, &address(AssistantWorld::ORIGIN)?)
        .await?;
    assert_eq!(enters(&db, owner, a).await?, None);
    db.choose_assistant(&person, None).await?;
    assert_eq!(enters(&db, owner, a).await?, off);
    test_db.close().await
}

/// The assistant is for those who are more than guests. What somebody agreed to before they were made a guest
/// does not come back with the role: they are asked anew.
#[tokio::test]
async fn a_guest_has_no_assistant_whatever_agreement_is_left() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let assistant = AssistantWorld::create(&test_db, &world.a).await?;
    let (a, member) = (world.a.id, &world.a.member);
    assistant.agree(&test_db, &world.a, member).await?;
    assert_eq!(enters(&db, member, a).await?, None);
    let ids = [&a.0.to_string(), &member.id.0.to_string()];
    let agreed = async || {
        let agreements =
            "SELECT origin FROM ai_agreements WHERE workspace_id = $1::uuid AND user_id = $2::uuid";
        anyhow::Ok(test_db.texts(agreements, &[ids[0], ids[1]]).await?.len())
    };

    // Past the server, so that the agreement is still there.
    let guest = "UPDATE memberships SET role = 'guest' WHERE workspace_id = $1::uuid AND user_id = $2::uuid";
    test_db.run(guest, &[ids[0], ids[1]]).await?;
    let for_members = Some(Refusal::ASSISTANT_FOR_MEMBERS);
    assert_eq!(
        (agreed().await?, enters(&db, member, a).await?),
        (1, for_members)
    );
    let back = "UPDATE memberships SET role = 'member' WHERE workspace_id = $1::uuid AND user_id = $2::uuid";
    test_db.run(back, &[ids[0], ids[1]]).await?;
    assert_eq!(enters(&db, member, a).await?, None);

    // As an admin does it: the agreement goes with the role.
    let owner = scope(&db, &world.a.owner, a).await?;
    db.change_role(&owner, member.id, WorkspaceRole::Guest)
        .await?;
    assert_eq!(
        (agreed().await?, enters(&db, member, a).await?),
        (0, for_members)
    );
    db.change_role(&owner, member.id, WorkspaceRole::Member)
        .await?;
    let not_agreed = Some(Refusal::ASSISTANT_NOT_AGREED);
    assert_eq!(
        (agreed().await?, enters(&db, member, a).await?),
        (0, not_agreed)
    );
    let person = scope(&db, member, a).await?;
    db.agree_to_ai(&person, &address(AssistantWorld::ORIGIN)?)
        .await?;
    assert_eq!(enters(&db, member, a).await?, None);
    test_db.close().await
}

/// The server asks for a person who is at a browser. That is no use of their session.
#[tokio::test]
async fn the_assistant_leaves_the_session_of_its_person_as_it_is() -> Result<()> {
    let (test_db, world, _) = world().await?;
    let owner = &world.a.owner;
    let id = owner.session.0.to_string();
    let long_ago =
        "UPDATE sessions SET last_seen_at = now() - interval '2 hours', user_agent = 'a browser'
                     WHERE id = $1::uuid";
    test_db.run(long_ago, &[&id]).await?;
    let row = "SELECT to_jsonb(s)::text FROM sessions s WHERE id = $1::uuid";
    let before = test_db.texts(row, &[&id]).await?;
    assert_eq!(before.len(), 1);

    // A handle with connections of its own: closing it waits for whatever is written after an answer.
    let db = zettel_db::connect_to_change(&test_db.url()).await?;
    let found = db.assistant_by_session(&session_hash(owner)?).await?;
    let found = found.context("the session is good")?;
    assert_eq!(found.user_id(), owner.id);
    db.close().await;

    assert_eq!(test_db.texts(row, &[&id]).await?, before);
    test_db.close().await
}

/// Everything here would be allowed to the owner at a browser.
#[tokio::test]
async fn the_assistant_changes_nothing_whoever_it_asks_for() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    AssistantWorld::create(&test_db, &world.a).await?;
    AssistantWorld::open(&test_db, pages.team.id).await?;
    let (a, owner) = (world.a.id, &world.a.owner);
    let inside = db.enter(&asking(&db, owner).await?, a).await?;
    assert_eq!(inside.authority(), Authority::Assistant);
    assert_eq!(
        (inside.reach(), inside.is_confined()),
        (Reach::OpenToAssistant, true)
    );
    assert_eq!(inside.ceiling(), AccessLevel::View);
    assert_eq!(inside.may_share(), Err(Refusal::ASSISTANT_ONLY_READS));
    assert!(inside.require(WorkspaceRole::Member).is_ok());
    for role in [WorkspaceRole::Admin, WorkspaceRole::Owner] {
        assert_eq!(inside.require(role), Err(Refusal::ASSISTANT_ONLY_READS));
    }

    let before = everything(&test_db).await?;
    let origin = address(AssistantWorld::ORIGIN)?;
    let (page, team) = (pages.root, pages.team.id);
    let new_space =
        serde_json::from_value(serde_json::json!({ "name": "More", "everyone": "view" }))?;
    let new_tag = serde_json::from_value(serde_json::json!({ "name": "urgent" }))?;
    let name = "Ours".to_owned().try_into()?;
    let closed = SpaceAssistant::Closed;
    let attempts = [
        ("rename", refusal(db.rename_workspace(&inside, &name).await)),
        ("space", refusal(db.create_space(&inside, &new_space).await)),
        ("tag", refusal(db.create_tag(&inside, &new_tag).await)),
        ("trash", refusal(db.trash_page(&inside, page).await)),
        ("visit", refusal(db.record_visit(&inside, page).await)),
        (
            "favourite",
            refusal(db.set_favorite(&inside, page, PageOrder::First).await),
        ),
        ("agree", refusal(db.agree_to_ai(&inside, &origin).await)),
        ("withdraw", refusal(db.withdraw_from_ai(&inside).await)),
        ("off", refusal(db.choose_assistant(&inside, None).await)),
        (
            "close",
            refusal(db.set_space_assistant(&inside, team, closed).await),
        ),
    ];
    for (what, refused) in attempts {
        assert_eq!(refused?, Refusal::ASSISTANT_ONLY_READS, "{what}");
    }
    // More than reading is never reached on a page, whatever its person may do with it.
    for need in [AccessLevel::Comment, AccessLevel::Edit, AccessLevel::Full] {
        let found = db.page_access(&inside, page, need).await;
        assert_eq!(refused_as(found), Some(ApiErrorCode::Forbidden), "{need:?}");
    }
    assert_eq!(everything(&test_db).await?, before);
    test_db.close().await
}

/// Every row of every table, but for when a session was last seen.
async fn everything(test_db: &TestDb) -> Result<BTreeSet<Option<String>>> {
    let rows = test_db
        .texts(
            "SELECT c.relname || ' ' || row::text
               FROM pg_class c, unnest(xpath('//r/text()', query_to_xml(format(
                      'SELECT to_jsonb(t) - ''last_used_at'' - ''last_seen_at'' AS r FROM %I t',
                      c.relname), true, false, ''))) AS row
              WHERE c.relnamespace = 'public'::regnamespace AND c.relkind = 'r'",
            &[],
        )
        .await?;
    anyhow::ensure!(rows.len() > 30, "too few rows: {rows:?}");
    Ok(rows.into_iter().collect())
}

/// What goes on for a while, such as a download, asks again in between.
#[tokio::test]
async fn what_the_assistant_reads_for_a_while_ends_with_the_agreement() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    AssistantWorld::create(&test_db, &world.a).await?;
    AssistantWorld::open(&test_db, pages.team.id).await?;
    let (a, owner) = (world.a.id, &world.a.owner);
    let inside = db.enter(&asking(&db, owner).await?, a).await?;
    let page = db
        .page_access(&inside, pages.root, AccessLevel::View)
        .await?;
    let no_file = FileId::generate();
    let still = db.is_still_readable(&page, no_file).await;
    assert_eq!(refused_as(still), Some(ApiErrorCode::NotFound));
    // From page to page, as an export goes, it does not go at all: that question asks about a session or a
    // token alone, and the assistant rests on more.
    let on = db.enter_again_at(&inside, pages.root).await;
    assert_eq!(refusal(on)?, Refusal::SIGN_IN_FIRST);

    let person = scope(&db, owner, a).await?;
    db.withdraw_from_ai(&person).await?;
    let still = db.is_still_readable(&page, no_file).await;
    assert_eq!(refusal(still)?, Refusal::ASSISTANT_NOT_AGREED);
    db.agree_to_ai(&person, &address(AssistantWorld::ORIGIN)?)
        .await?;
    test_db
        .run(
            "DELETE FROM sessions WHERE user_id = $1::uuid",
            &[&owner.id.0.to_string()],
        )
        .await?;
    let still = db.is_still_readable(&page, no_file).await;
    assert_eq!(refusal(still)?, Refusal::SIGN_IN_FIRST);
    test_db.close().await
}

/// What the assistant reads goes to a provider. A page may name somebody who was never asked about that.
#[tokio::test]
async fn the_assistant_is_told_the_titles_of_open_pages_and_the_name_of_nobody() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    AssistantWorld::create(&test_db, &world.a).await?;
    AssistantWorld::open(&test_db, pages.team.id).await?;
    let (a, owner) = (world.a.id, &world.a.owner);
    test_db
        .run(
            "INSERT INTO access_grants (workspace_id, access_list_id, user_id, level)
             SELECT workspace_id, id, $1::uuid, 40 FROM access_lists WHERE id = $2::uuid",
            &[&owner.id.0.to_string(), &pages.closed.list.0.to_string()],
        )
        .await?;
    let named: BTreeSet<_> = [pages.root, pages.shared].into();
    let people: BTreeSet<_> = [owner.id, world.a.member.id].into();
    let person: Scope = scope(&db, owner, a).await?;
    let told = db.names(&person, &named, &people).await?;
    assert_eq!((told.pages.len(), told.people.len()), (2, 2));
    let inside = db.enter(&asking(&db, owner).await?, a).await?;
    let told = db.names(&inside, &named, &people).await?;
    let titles: Vec<_> = told.pages.keys().copied().collect();
    assert_eq!(titles, [pages.root], "one of them is in a closed space");
    assert!(told.people.is_empty(), "{:?}", told.people);

    // Nor who made a page, edited it last or put it in the trash.
    // The member has put a page in the trash, and here has made and edited another.
    let by_member =
        "UPDATE pages SET created_by = $1::uuid, edited_by = $1::uuid WHERE id = $2::uuid";
    let member = world.a.member.id;
    let ids = [member.0.to_string(), pages.root.0.to_string()];
    test_db.run(by_member, &[&ids[0], &ids[1]]).await?;
    for (scope, is_told) in [(&person, true), (&inside, false)] {
        let told = |who: Option<UserId>| assert_eq!(who, is_told.then_some(member), "{is_told}");
        let page = db.page_access(scope, pages.root, AccessLevel::View).await?;
        let page = db.page(&page).await?;
        told(page.created_by.map(|person| person.user_id));
        told(page.edited_by.map(|editor| editor.person.user_id));
        let trash = db.trash(scope, PartOf::default()).await?.items;
        assert!(!trash.is_empty(), "nothing is in the trash");
        for line in trash {
            told(line.by.map(|person| person.user_id));
        }
    }
    test_db.close().await
}

/// A page can name others that are in the trash, gone, closed to the assistant or not for its reader. A turn that rested on one
/// would lose all that it has read, and its conversation would be forgotten for good.
#[tokio::test]
async fn only_pages_that_are_there_are_given_because_another_one_names_them() -> Result<()> {
    let t = Asking::begin().await?;
    let turn = t.ask("When is the rent due?").await?;
    let (root, child, diary) = (t.pages.root, t.pages.child, t.pages.diary);
    let named = [root, child, diary, PageId::generate()].into();
    let there = t.db.pages_for_ai_turn(&turn, &named).await?;
    assert_eq!(there, [root, child].into());
    let trash = "UPDATE pages SET trashed_at = now(), trash_root_id = id WHERE id = $1::uuid";
    t.test_db.run(trash, &[&child.0.to_string()]).await?;
    let there = t.db.pages_for_ai_turn(&turn, &named).await?;
    assert_eq!(there, [root].into());
    assert!(t.db.pages_for_ai_turn(&turn, &[].into()).await?.is_empty());
    t.test_db.close().await
}
