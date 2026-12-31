//! What the mentions of a page are in an inbox: entries that stand for several, the room that they take, and nobody who
//! waits for them.

use std::collections::BTreeSet;
use std::time::Duration;

use anyhow::Result;
use zettel_api::{NotificationState, Unread};
use zettel_db::inbox::{KEPT, KEPT_OF_ONE};
use zettel_doc::blocks::write;

use super::mentioning::{
    inbox, known, line, open, put, read_anew, reader, says, settle, take, tell, time_goes_by, told,
};
use super::support::Server;

/// **What one writer mentions somebody for on one page is one entry**: it is listed and counted once, a mark is for all
/// of it, and what is taken out of the text takes nothing else along. Another writer and another page are other entries,
/// and one that comes after somebody has read the others is unread by itself.
#[tokio::test]
async fn the_mentions_of_one_text_are_one_entry() -> Result<()> {
    let server = Server::start().await?;
    let (a, page, db) = (&server.world.a, server.pages.child, server.db());
    let admin = reader(&server, &a.admin).await?;
    for n in 0..5 {
        put(
            &server,
            page,
            &a.member,
            line(&format!("m-{n}"), a.admin.id)?,
        )
        .await?;
    }
    settle(&server, page).await?;
    put(&server, page, &a.owner, line("other", a.admin.id)?).await?;
    settle(&server, page).await?;
    put(
        &server,
        server.pages.root,
        &a.member,
        line("m-0", a.admin.id)?,
    )
    .await?;
    settle(&server, server.pages.root).await?;
    // `inbox` compares the list with the count.
    let all = inbox(&server, &admin).await?;
    let writers: Vec<_> = told(&server, &admin)
        .await?
        .into_iter()
        .map(|it| it.1)
        .collect();
    assert_eq!(writers, [a.member.id, a.owner.id, a.member.id]);
    let stored = "SELECT count(*)::text FROM notifications WHERE read_at IS NULL";
    assert_eq!(
        server.test_db.texts(stored, &[]).await?,
        [Some("7".to_owned())]
    );

    // The one that the entry leads to is taken out: another one stands for the rest.
    let shown = told(&server, &admin).await?[2].0.clone();
    let hidden =
        "UPDATE page_mentions SET stands = FALSE WHERE mention_id = $1 AND page_id = $2::uuid";
    let there = page.0.to_string();
    server.test_db.run(hidden, &[&shown, &there]).await?;
    let now = inbox(&server, &admin).await?;
    assert_eq!(now.len(), 3);
    assert_ne!(now[2].id, all[2].id);

    // One more arrives while they look at the entry: the mark is for what they saw.
    put(&server, page, &a.member, line("late", a.admin.id)?).await?;
    settle(&server, page).await?;
    let left = db
        .set_notification_state(&admin, now[2].id, NotificationState::Read)
        .await?;
    assert_eq!(left, Unread::counted(3));
    let unread = "SELECT mention_id FROM notifications JOIN page_mentions m USING (workspace_id, page_id, mention_id)
                   WHERE m.stands AND read_at IS NULL ORDER BY mention_id";
    let unread = server.test_db.texts(unread, &[]).await?;
    let unread: BTreeSet<String> = unread.into_iter().flatten().collect();
    // The one that was gone came back with that, and is newer than what they saw.
    let still = ["late", "m-0", &shown, "other"].map(str::to_owned);
    assert_eq!(unread, still.into());
    // It is unread again as a whole.
    let left = db
        .set_notification_state(&admin, now[2].id, NotificationState::Unread)
        .await?;
    assert_eq!(left, Unread::counted(3));
    let left = db.set_notifications_read(&admin, now[0].id).await?;
    assert_eq!(left, Unread::counted(1));
    server.close().await
}

/// **A mention that was taken out takes no room in an inbox**: of one writer, and of all.
#[tokio::test]
async fn what_was_taken_out_pushes_nothing_out() -> Result<()> {
    let server = Server::start().await?;
    let (a, page, db) = (&server.world.a, server.pages.child, server.db());
    put(&server, page, &a.member, line("first", a.admin.id)?).await?;
    settle(&server, page).await?;
    for (round, number) in [(0, KEPT_OF_ONE), (1, KEPT_OF_ONE / 2)] {
        let (mut open, mut tab) = open(&server, page, &a.member).await?;
        let lines = (0..number).map(|n| line(&format!("m-{round}-{n}"), a.admin.id));
        // As one line each, below which "first" is the last.
        let lines = lines.collect::<Result<Vec<_>>>()?;
        open.insert(&mut tab, write(&lines[1..])?)?;
        server.save_all(&mut open).await?;
        settle(&server, page).await?;
        for _ in 1..number {
            take(&server, page, &a.member).await?;
        }
        read_anew(&server, page).await?;
    }
    let first = "SELECT 'there' FROM notifications WHERE mention_id = 'first'";
    let there = [Some("there".to_owned())];
    assert_eq!(server.test_db.texts(first, &[]).await?, there);

    // The same for the room of everybody together, which the clean-up looks after.
    let many = "WITH gone AS (
           INSERT INTO page_mentions (workspace_id, page_id, mention_id, user_id, state, stands, author_id)
           SELECT workspace_id, page_id, 'g-' || n, user_id, 'told', FALSE, gen_random_uuid()
             FROM page_mentions, generate_series(1, 600) n WHERE mention_id = 'first'
           RETURNING *
         ) INSERT INTO notifications (workspace_id, id, user_id, kind, page_id, mention_id, actor_id)
           SELECT workspace_id, uuidv7(), user_id, 'page_mention', page_id, mention_id, author_id FROM gone";
    server.test_db.run(many, &[]).await?;
    db.thin_inboxes().await?;
    assert_eq!(server.test_db.texts(first, &[]).await?, there);
    let left = "SELECT count(*)::text FROM notifications";
    let left = server.test_db.texts(left, &[]).await?;
    assert_eq!(
        left,
        [Some((KEPT + 1).to_string())],
        "the newest of those that nobody sees are kept too"
    );
    server.close().await
}

/// **Nobody in the workspace waits for a page whose text is being read.** It is left alone soon, and told at the next look.
#[tokio::test]
async fn a_page_that_is_busy_holds_up_nobody() -> Result<()> {
    let server = Server::start().await?;
    let (a, page, db) = (&server.world.a, server.pages.child, server.db());
    let admin = reader(&server, &a.admin).await?;
    put(&server, page, &a.member, line("m", a.admin.id)?).await?;
    read_anew(&server, page).await?;
    time_goes_by(&server).await?;
    let due = db.mentions_due().await?[0];
    let mut reading = server.test_db.pool().begin().await?;
    sqlx::query("SELECT 1 FROM pages WHERE id = $1 FOR NO KEY UPDATE")
        .bind(page.0)
        .execute(&mut *reading)
        .await?;
    // Every other lock is waited for five seconds.
    let told_soon = tokio::time::timeout(Duration::from_secs(3), db.tell_of_mentions(due)).await?;
    assert!(told_soon.is_err());
    assert_eq!(known(&server, page).await?, [says("m", "waiting", true)]);
    reading.rollback().await?;
    tell(db).await?;
    assert_eq!(told(&server, &admin).await?.len(), 1);
    server.close().await
}

/// Two servers at once, or one that comes back: whoever is second finds nothing to do.
#[tokio::test]
async fn telling_twice_at_once_tells_once() -> Result<()> {
    let server = Server::start().await?;
    let (a, page, db) = (&server.world.a, server.pages.child, server.db());
    let admin = reader(&server, &a.admin).await?;
    put(&server, page, &a.member, line("m", a.admin.id)?).await?;
    read_anew(&server, page).await?;
    time_goes_by(&server).await?;
    let due = db.mentions_due().await?[0];
    tokio::try_join!(db.tell_of_mentions(due), db.tell_of_mentions(due))?;
    assert_eq!(told(&server, &admin).await?.len(), 1);

    // If what is known of it were lost, the inbox itself has it once.
    let lost = "UPDATE page_mentions SET state = 'waiting', due_at = now(), waits_until = now()";
    server.test_db.run(lost, &[]).await?;
    tell(db).await?;
    assert_eq!(told(&server, &admin).await?.len(), 1);
    server.close().await
}

/// **One writer has no more than their share of an inbox**, with mentions as with comments.
#[tokio::test]
async fn very_many_mentions_leave_the_newest_ones() -> Result<()> {
    let server = Server::start().await?;
    let (a, page) = (&server.world.a, server.pages.child);
    let (mut open, mut tab) = open(&server, page, &a.member).await?;
    let lines = (0..KEPT_OF_ONE + 5).map(|n| line(&format!("m-{n}"), a.admin.id));
    let lines = lines.collect::<Result<Vec<_>>>()?;
    open.insert(&mut tab, write(&lines)?)?;
    server.save_all(&mut open).await?;
    settle(&server, page).await?;
    let stored = "SELECT count(*)::text FROM notifications";
    let stored = server.test_db.texts(stored, &[]).await?;
    assert_eq!(stored, [Some(KEPT_OF_ONE.to_string())]);
    server.close().await
}
