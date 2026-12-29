//! The inbox over HTTP: a comment reaches whoever it is for, and is marked as read there. Who may call what is in
//! the sweep, what everybody's inbox shows in `leaks`, and who is told of which comment in the tests of
//! `zettel-db`.

use anyhow::Result;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use zettel_api::{
    ApiErrorCode, ChangeKey, NotificationAbout, NotificationId, NotificationList,
    NotificationState, PageId, Thread, TokenScope, Unread, UnreadWorkspace,
};
use zettel_db::Db;
use zettel_server::{AppState, Config};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, Fixture, PageWorld, World};

use crate::support::App;
use crate::tenancy::{send, send_with_token, uri, world};

const NOT_FOUND: (u16, ApiErrorCode) = (404, ApiErrorCode::NotFound);

fn exactly(unread: u32) -> Unread {
    Unread::counted(unread)
}

/// `by` begins a thread on a page and mentions these people in it.
async fn mention(
    app: &App,
    (workspace, by): (&Fixture, &Actor),
    page: PageId,
    people: &[&Actor],
) -> Result<Thread> {
    let mut text = vec![json!({ "type": "text", "text": "Who brings the map? ", "marks": [] })];
    for person in people {
        text.push(json!({ "type": "mention", "id": null, "user_id": person.id.0 }));
    }
    let new = json!({ "target": { "on": "page" }, "text": text });
    let threads = uri(workspace, &format!("/pages/{}/threads", page.0));
    let begun = send(app, by, Method::POST, &threads, new).await?;
    assert_eq!(begun.status, StatusCode::CREATED);
    begun.json()
}

async fn inbox(
    app: &App,
    workspace: &Fixture,
    reader: &Actor,
    query: &str,
) -> Result<NotificationList> {
    let at = uri(workspace, &format!("/notifications{query}"));
    send(app, reader, Method::GET, &at, Value::Null)
        .await?
        .json()
}

async fn unread(app: &App, workspace: &Fixture, reader: &Actor) -> Result<Unread> {
    let at = uri(workspace, "/notifications/count");
    send(app, reader, Method::GET, &at, Value::Null)
        .await?
        .json()
}

#[tokio::test]
async fn a_comment_is_in_the_inbox_of_whoever_it_is_for_and_is_marked_as_read() -> Result<()> {
    let (db, people, app) = world().await?;
    let a = &people.a;
    let pages = PageWorld::create(&db, a).await?;
    let (owner, member, guest) = (&a.owner, &a.member, &a.guest);
    // The owner made the page.
    let thread = mention(&app, (a, member), pages.extended, &[guest]).await?;

    assert_eq!(inbox(&app, a, member, "").await?.notifications, []);
    assert_eq!(unread(&app, a, member).await?, exactly(0));
    let theirs = inbox(&app, a, guest, "").await?;
    let [told] = &theirs.notifications[..] else {
        anyhow::bail!("{theirs:?}");
    };
    assert_eq!(told.state, NotificationState::Unread);
    assert_eq!(told.page.page_id, pages.extended);
    let NotificationAbout::CommentMention { thread_id, comment } = &told.about else {
        anyhow::bail!("{told:?}");
    };
    assert_eq!((*thread_id, comment), (thread.id, &thread.first));
    assert_eq!(
        theirs.named.people.len(),
        2,
        "who wrote, and who is mentioned"
    );
    let of_owner = inbox(&app, a, owner, "?state=unread").await?;
    let [made] = &of_owner.notifications[..] else {
        anyhow::bail!("{of_owner:?}");
    };
    assert!(matches!(made.about, NotificationAbout::PageComment { .. }));

    // One by one, by whose it is.
    let one = |id: NotificationId| uri(a, &format!("/notifications/{}/state", id.0));
    let read = json!({ "state": "read" });
    let other = send(&app, guest, Method::PUT, &one(made.id), read.clone()).await?;
    assert_eq!(other.refused_as()?, NOT_FOUND);
    let none = one(NotificationId::generate());
    let none = send(&app, guest, Method::PUT, &none, read.clone()).await?;
    assert_eq!((none.refused_as()?, &none.body), (NOT_FOUND, &other.body));
    let marked = send(&app, guest, Method::PUT, &one(told.id), read.clone()).await?;
    assert_eq!(marked.json::<Unread>()?, exactly(0));
    assert_eq!(unread(&app, a, guest).await?, exactly(0));
    assert_eq!(
        inbox(&app, a, guest, "?state=unread").await?.notifications,
        []
    );
    let seen = inbox(&app, a, guest, "?state=read").await?;
    assert_eq!(seen.notifications[0].id, told.id);
    let back = json!({ "state": "unread" });
    let back = send(&app, guest, Method::PUT, &one(told.id), back).await?;
    assert_eq!(back.json::<Unread>()?, exactly(1));
    for wrong in [json!({ "state": "seen" }), json!({})] {
        let refused = send(&app, guest, Method::PUT, &one(told.id), wrong).await?;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST);
    }

    // All up to one. What somebody else was told is no place in one's own inbox.
    let all = uri(a, "/notifications/read");
    let through = |id: NotificationId| json!({ "through": id.0 });
    let wrong = send(&app, guest, Method::PUT, &all, through(made.id)).await?;
    assert_eq!(wrong.refused_as()?, NOT_FOUND);
    let marked = send(&app, guest, Method::PUT, &all, through(told.id)).await?;
    assert_eq!(marked.json::<Unread>()?, exactly(0));
    assert_eq!(
        unread(&app, a, owner).await?,
        exactly(1),
        "theirs is theirs"
    );

    // Every workspace at once, for whoever is at a browser.
    let everywhere = async |who: &Actor| -> Result<Vec<UnreadWorkspace>> {
        let asked = send(&app, who, Method::GET, "/api/me/unread", Value::Null);
        asked.await?.json()
    };
    let here = UnreadWorkspace {
        workspace_id: a.id,
        unread: exactly(1),
    };
    assert_eq!(everywhere(owner).await?, [here]);
    assert_eq!(everywhere(guest).await?, []);
    assert_eq!(everywhere(&people.outsider).await?, []);
    db.close().await
}

/// A program that reads reads the inbox of its person, and one that writes marks in it. One for a single space
/// has what was told of the pages there, in the list and in the count, and marks nothing else. None of them asks
/// about all workspaces.
#[tokio::test]
async fn a_program_has_the_inbox_of_its_person_as_far_as_it_reaches() -> Result<()> {
    let (db, people, app) = world().await?;
    let a = &people.a;
    let pages = PageWorld::create(&db, a).await?;
    let (admin, member) = (&a.admin, &a.member);
    // `shared` is in a space that the member cannot open, and the page they can.
    for page in [pages.shared, pages.root] {
        mention(&app, (a, admin), page, &[member]).await?;
    }
    let told = inbox(&app, a, member, "").await?.notifications;
    let about: Vec<_> = told.iter().map(|told| told.page.page_id).collect();
    assert_eq!(about, [pages.root, pages.shared]);
    let (about_root, about_shared) = (told[0].id, told[1].id);

    let list = uri(a, "/notifications");
    let count = uri(a, "/notifications/count");
    let all = uri(a, "/notifications/read");
    let one = |id: NotificationId| uri(a, &format!("/notifications/{}/state", id.0));
    let read = json!({ "state": "read" });
    let through = json!({ "through": about_root.0 });
    let forbidden = (403, ApiErrorCode::Forbidden);

    let reads = a.api_token(&db, member, TokenScope::Read).await?;
    let listed = send_with_token(&app, &reads, Method::GET, &list, Value::Null).await?;
    assert_eq!(listed.json::<NotificationList>()?.notifications, told);
    let counted = send_with_token(&app, &reads, Method::GET, &count, Value::Null).await?;
    assert_eq!(counted.json::<Unread>()?, exactly(2));
    for (at, body) in [(&one(about_root), &read), (&all, &through)] {
        let refused = send_with_token(&app, &reads, Method::PUT, at, body.clone()).await?;
        assert_eq!(refused.refused_as()?, forbidden);
    }
    let everywhere = send_with_token(&app, &reads, Method::GET, "/api/me/unread", Value::Null);
    assert_eq!(everywhere.await?.refused_as()?, forbidden);

    let team = pages.team.id;
    let confined = a.space_token(&db, member, TokenScope::Write, team).await?;
    let listed = send_with_token(&app, &confined, Method::GET, &list, Value::Null).await?;
    let listed: NotificationList = listed.json()?;
    assert_eq!(listed.notifications, told[..1]);
    let counted = send_with_token(&app, &confined, Method::GET, &count, Value::Null).await?;
    assert_eq!(counted.json::<Unread>()?, exactly(1));
    let outside = one(about_shared);
    let outside = send_with_token(&app, &confined, Method::PUT, &outside, read.clone()).await?;
    assert_eq!(outside.refused_as()?, NOT_FOUND);
    let marked = send_with_token(&app, &confined, Method::PUT, &all, through).await?;
    assert_eq!(marked.json::<Unread>()?, exactly(0), "of what it sees");
    assert_eq!(unread(&app, a, member).await?, exactly(1));

    let writes = a.api_token(&db, member, TokenScope::Write).await?;
    let marked = send_with_token(&app, &writes, Method::PUT, &one(about_shared), read).await?;
    assert_eq!(marked.json::<Unread>()?, exactly(0));
    db.close().await
}

/// A mark that changes nothing is a change that was asked for like any other. Its name is stored, and the
/// same request arriving once more is told that it is done: it does nothing to what is there by then.
#[tokio::test]
async fn a_mark_that_changes_nothing_happens_once_as_well() -> Result<()> {
    let (db, people, app) = world().await?;
    let a = &people.a;
    let pages = PageWorld::create(&db, a).await?;
    let (admin, member) = (&a.admin, &a.member);
    mention(&app, (a, admin), pages.root, &[member]).await?;
    let told = inbox(&app, a, member, "").await?.notifications;
    let one = uri(a, &format!("/notifications/{}/state", told[0].id.0));
    let all = uri(a, "/notifications/read");
    let read = json!({ "state": "read" });
    let through = json!({ "through": told[0].id.0 });
    let put = |at: &str, body: &Value, key: ChangeKey| {
        let call = app.call(Method::PUT, at).cookie(member);
        call.json(body.to_string()).key(key).send()
    };
    let first = put(&one, &read, ChangeKey::generate()).await?;
    assert_eq!(first.json::<Unread>()?, exactly(0));
    for (at, body) in [(&one, &read), (&all, &through)] {
        let key = ChangeKey::generate();
        let nothing = put(at, body, key).await?;
        assert_eq!(nothing.json::<Unread>()?, exactly(0), "{at}");
        // Meanwhile it is unread again: the request that arrives a second time leaves it so.
        let unread_again = json!({ "state": "unread" });
        let back = put(&one, &unread_again, ChangeKey::generate()).await?;
        assert_eq!(back.json::<Unread>()?, exactly(1));
        let twice = put(at, body, key).await?;
        assert_eq!(
            twice.refused_as()?,
            (409, ApiErrorCode::AlreadyDone),
            "{at}"
        );
        assert_eq!(unread(&app, a, member).await?, exactly(1));
        let again = put(&one, &read, ChangeKey::generate()).await?;
        assert_eq!(again.json::<Unread>()?, exactly(0));
    }
    db.close().await
}

/// Whoever made a token sees how much its program has read. A look at the inbox is among that: it answers
/// with what people said about pages. It counts as one read, however many pages its comments are on, and the
/// number of unread ones is no text and counts as none.
#[tokio::test]
async fn a_look_of_a_program_at_the_inbox_counts_as_a_read() -> Result<()> {
    let db = TestDb::new().await?;
    let people = World::create(&db).await?;
    let state = AppState::new(Db::from_pool(db.pool().clone()), Config::for_tests());
    let app = App::with_state(state.clone());
    let a = &people.a;
    let pages = PageWorld::create(&db, a).await?;
    for page in [pages.root, pages.child] {
        mention(&app, (a, &a.admin), page, &[&a.member]).await?;
    }
    let reads = a.api_token(&db, &a.member, TokenScope::Read).await?;
    // The token of the fixtures has read something before.
    let counted =
        "SELECT coalesce(sum(pages), 0)::text FROM token_reads WHERE token_id <> $1::uuid";
    let other = a.token.0.to_string();
    let count = uri(a, "/notifications/count");
    let asked = send_with_token(&app, &reads, Method::GET, &count, Value::Null).await?;
    assert_eq!(asked.json::<Unread>()?, exactly(2));
    state.store_token_reads().await;
    assert_eq!(db.texts(counted, &[&other]).await?, [Some("0".to_owned())]);

    let list = uri(a, "/notifications");
    for _ in 0..2 {
        let listed = send_with_token(&app, &reads, Method::GET, &list, Value::Null).await?;
        assert_eq!(listed.json::<NotificationList>()?.notifications.len(), 2);
    }
    state.store_token_reads().await;
    assert_eq!(db.texts(counted, &[&other]).await?, [Some("2".to_owned())]);
    db.close().await
}
