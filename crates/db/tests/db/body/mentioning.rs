//! Who is told that the text of a page mentions them, and that nobody is told twice.

use anyhow::{Context as _, Result, ensure};
use uuid::Uuid;
use zettel_api::{
    AccessLevel, Block, BlockContent, BlockId, CommentAuthor, EditedThrough, GrantChange, Grantee,
    Inline, NewPlace, Notification, NotificationAbout, PageDraft, PageId, PartOf, SetGrant, Unread,
    UserId,
};
use zettel_collab::{Brings, Plan, SaveResult, Through};
use zettel_db::body::{FirstBody, PageContent, Projection, Restart};
use zettel_db::tree::FirstText;
use zettel_db::{Db, Scope, WorkspaceSignal};
use zettel_doc::blocks::{KnownThreads, read, seed, write};
use zettel_doc::engine::{ClientId, DocEngine as _};
use zettel_test_support::fixtures::{Actor, Tree, paragraph};
use zettel_test_support::open_page::{OpenPage, Tab, load};
use zettel_test_support::{MIGRATOR, TestDb};

use super::copying::copy;
use super::support::{Server, end, fresh_client};
use crate::support::scope;
use crate::tree::support::announced;

/// The last migration before mentions tell anybody.
const BEFORE: i64 = 20_270_101_004_000;

fn id(name: &str) -> Result<BlockId> {
    Ok(BlockId::try_from(name.to_owned())?)
}

/// A line that mentions somebody.
pub(super) fn line(name: &str, user_id: UserId) -> Result<Block> {
    let mention = Inline::Mention {
        id: Some(id(name)?),
        user_id,
    };
    let ask = Inline::Text {
        text: "Ask ".to_owned(),
        marks: Vec::new(),
    };
    let text = vec![ask, mention];
    Ok(Block::new(BlockContent::Paragraph { text }))
}

/// Reads the text of a page as it is stored, as the server does after an edit.
pub(super) async fn read_anew(server: &Server, page: PageId) -> Result<bool> {
    let stored = server.read(page).await?;
    let blocks = read(&load(&stored.content, ClientId::random())?.tree()?);
    let projection = Projection {
        at: end(&stored),
        content: PageContent::new(blocks),
    };
    let body = server.body(page).await?;
    let db = server.db();
    Ok(db
        .store_projection(server.writer(), &body, &projection)
        .await?)
}

/// The page of `server` with a browser of `who`.
pub(super) async fn open(server: &Server, page: PageId, who: &Actor) -> Result<(OpenPage, Tab)> {
    let mut open = server.open(page).await?;
    let tab = open.join(who.id, fresh_client())?;
    Ok((open, tab))
}

/// Somebody writes a line at the top of the page.
pub(super) async fn put(server: &Server, page: PageId, who: &Actor, block: Block) -> Result<()> {
    let (mut open, mut tab) = open(server, page, who).await?;
    open.insert(&mut tab, write(&[block])?)?;
    server.save_all(&mut open).await
}

/// Somebody deletes the first line of the page.
pub(super) async fn take(server: &Server, page: PageId, who: &Actor) -> Result<()> {
    let (mut open, mut tab) = open(server, page, who).await?;
    open.delete_first(&mut tab)?;
    server.save_all(&mut open).await
}

/// As long as a mention waits goes by.
pub(super) async fn time_goes_by(server: &Server) -> Result<()> {
    let sql = "UPDATE page_mentions SET due_at = now() WHERE due_at IS NOT NULL";
    server.test_db.run(sql, &[]).await?;
    Ok(())
}

/// What the server does every few seconds.
pub(super) async fn tell(db: &Db) -> Result<()> {
    for due in db.mentions_due().await? {
        db.tell_of_mentions(due).await?;
    }
    ensure!(db.mentions_due().await?.is_empty(), "somebody still waits");
    Ok(())
}

/// Reads the text, lets time go by and tells whoever is to be told.
pub(super) async fn settle(server: &Server, page: PageId) -> Result<()> {
    read_anew(server, page).await?;
    time_goes_by(server).await?;
    tell(server.db()).await
}

pub(super) async fn inbox(server: &Server, reader: &Scope) -> Result<Vec<Notification>> {
    let db = server.db();
    let told = db.notifications(reader, None, PartOf::default()).await?;
    let unread = db.unread(reader).await?;
    ensure!(
        unread == Unread::counted(u32::try_from(told.items.len())?),
        "{unread:?}"
    );
    Ok(told.items)
}

pub(super) async fn reader(server: &Server, who: &Actor) -> Result<Scope> {
    scope(server.db(), who, server.world.a.id).await
}

/// The mentions that somebody was told of, by whom, newest first.
pub(super) async fn told(server: &Server, reader: &Scope) -> Result<Vec<(String, UserId)>> {
    let told = inbox(server, reader).await?;
    let mentions = told.into_iter().map(|told| {
        let NotificationAbout::PageMention {
            mention_id,
            by: CommentAuthor::Person { person, .. },
        } = told.about
        else {
            anyhow::bail!("{told:?}");
        };
        Ok((mention_id.into(), person.user_id))
    });
    mentions.collect()
}

/// What the table says of each mention of a page: its state, and whether it stands.
pub(super) async fn known(server: &Server, page: PageId) -> Result<Vec<(String, String, bool)>> {
    let known = sqlx::query_as(
        "SELECT mention_id, state, stands FROM page_mentions WHERE page_id = $1 ORDER BY mention_id",
    );
    let known = known.bind(page.0).fetch_all(server.test_db.pool()).await?;
    Ok(known)
}

pub(super) fn says(name: &str, state: &str, stands: bool) -> (String, String, bool) {
    (name.to_owned(), state.to_owned(), stands)
}

/// **Somebody is told once of each mention, whatever becomes of the text.** It leaves the inbox when it is taken away,
/// and is there again, as the same notification, when it is back. Whoever writes a mention of themselves is not told.
#[tokio::test]
async fn a_mention_tells_its_person_once() -> Result<()> {
    let server = Server::start().await?;
    let (a, page) = (&server.world.a, server.pages.child);
    let (admin, member) = (reader(&server, &a.admin).await?, server.scope.clone());
    put(&server, page, &a.member, line("m", a.admin.id)?).await?;
    put(&server, page, &a.member, line("own", a.member.id)?).await?;
    read_anew(&server, page).await?;
    tell(server.db()).await?;
    assert_eq!(
        told(&server, &admin).await?,
        [],
        "not before it has stood for a while"
    );

    time_goes_by(&server).await?;
    let mut signals = server.db().signals();
    tell(server.db()).await?;
    let heard = announced(&mut signals)?;
    assert_eq!(heard, [WorkspaceSignal::InboxChanged(vec![a.admin.id])]);
    assert_eq!(
        told(&server, &admin).await?,
        [("m".to_owned(), a.member.id)]
    );
    assert_eq!(told(&server, &member).await?, []);
    let first = inbox(&server, &admin).await?;
    assert_eq!(first[0].page.page_id, page);

    // Another edit, and the same text read once more.
    put(&server, page, &a.member, paragraph("More")).await?;
    settle(&server, page).await?;
    read_anew(&server, page).await?;
    settle(&server, page).await?;
    assert_eq!(inbox(&server, &admin).await?, first);

    // All three lines go, and the mention comes back, as when somebody undoes that.
    for _ in 0..3 {
        take(&server, page, &a.member).await?;
    }
    let mut signals = server.db().signals();
    read_anew(&server, page).await?;
    let heard = announced(&mut signals)?;
    assert!(
        heard.contains(&WorkspaceSignal::InboxChanged(vec![a.admin.id])),
        "{heard:?}"
    );
    assert_eq!(inbox(&server, &admin).await?, []);
    let gone = [says("m", "told", false), says("own", "quiet", false)];
    assert_eq!(known(&server, page).await?, gone);

    put(&server, page, &a.owner, line("m", a.admin.id)?).await?;
    let mut signals = server.db().signals();
    read_anew(&server, page).await?;
    let heard = announced(&mut signals)?;
    assert!(
        heard.contains(&WorkspaceSignal::InboxChanged(vec![a.admin.id])),
        "{heard:?}"
    );
    settle(&server, page).await?;
    assert_eq!(inbox(&server, &admin).await?, first);
    server.close().await
}

/// **A mention that is taken away soon after tells nobody**, and one that comes back waits anew.
#[tokio::test]
async fn whoever_picks_the_wrong_name_and_takes_it_away_tells_nobody() -> Result<()> {
    let server = Server::start().await?;
    let (a, page) = (&server.world.a, server.pages.child);
    let admin = reader(&server, &a.admin).await?;
    put(&server, page, &a.member, line("m", a.admin.id)?).await?;
    read_anew(&server, page).await?;
    take(&server, page, &a.member).await?;
    settle(&server, page).await?;
    assert_eq!(inbox(&server, &admin).await?, []);
    assert_eq!(known(&server, page).await?, [says("m", "waiting", false)]);

    put(&server, page, &a.member, line("m", a.admin.id)?).await?;
    read_anew(&server, page).await?;
    tell(server.db()).await?;
    assert_eq!(inbox(&server, &admin).await?, []);
    time_goes_by(&server).await?;
    tell(server.db()).await?;
    assert_eq!(
        told(&server, &admin).await?,
        [("m".to_owned(), a.member.id)]
    );
    server.close().await
}

/// **The same id for somebody else is no new mention**: nobody is told in the name of whoever wrote the first one.
#[tokio::test]
async fn an_id_that_is_used_again_tells_nobody_else() -> Result<()> {
    let server = Server::start().await?;
    let (a, page) = (&server.world.a, server.pages.child);
    put(&server, page, &a.member, line("m", a.admin.id)?).await?;
    settle(&server, page).await?;
    take(&server, page, &a.member).await?;
    put(&server, page, &a.member, line("m", a.owner.id)?).await?;
    settle(&server, page).await?;
    for who in [&a.admin, &a.owner] {
        let who = reader(&server, who).await?;
        assert_eq!(inbox(&server, &who).await?, []);
    }
    server.close().await
}

fn grant(who: UserId, change: GrantChange) -> SetGrant {
    SetGrant {
        grantee: Grantee::User { user_id: who },
        change,
    }
}

/// **Only who can open the page is told**, and whoever loses the page does not see it any more, and does again when they
/// are let in. **Whoever shares a page after they have written it tells the people in it**: that is looked for again every
/// hour.
#[tokio::test]
async fn only_somebody_who_can_open_the_page_is_told() -> Result<()> {
    let server = Server::start().await?;
    let (a, page, db) = (&server.world.a, server.pages.extended, server.db());
    let (owner, guest) = (
        reader(&server, &a.owner).await?,
        reader(&server, &a.guest).await?,
    );
    let view = GrantChange::Set {
        level: AccessLevel::View,
    };
    let shut = grant(a.guest.id, GrantChange::Remove);
    let open = grant(a.guest.id, view);
    db.set_page_grant(&owner, page, shut).await?;
    put(&server, page, &a.member, line("m", a.guest.id)?).await?;
    settle(&server, page).await?;
    assert_eq!(inbox(&server, &guest).await?, []);
    assert_eq!(known(&server, page).await?, [says("m", "waiting", true)]);
    let due = "SELECT (due_at - now() BETWEEN interval '50 minutes' AND interval '1 hour')::text FROM page_mentions";
    assert_eq!(
        server.test_db.texts(due, &[]).await?,
        [Some("true".to_owned())]
    );

    db.set_page_grant(&owner, page, open).await?;
    settle(&server, page).await?;
    let there = [("m".to_owned(), a.member.id)];
    assert_eq!(told(&server, &guest).await?, there);
    db.set_page_grant(&owner, page, shut).await?;
    assert_eq!(told(&server, &guest).await?, []);
    db.set_page_grant(&owner, page, open).await?;
    assert_eq!(told(&server, &guest).await?, there);
    server.close().await
}

/// **After a week nobody waits any more** for somebody to be let in, and nothing is kept of who wrote it. Nobody is told
/// either of a mention that is gone by the time the page is shared.
#[tokio::test]
async fn whoever_is_let_in_much_later_is_not_told() -> Result<()> {
    let server = Server::start().await?;
    let (a, page, db) = (&server.world.a, server.pages.extended, server.db());
    let (owner, guest) = (
        reader(&server, &a.owner).await?,
        reader(&server, &a.guest).await?,
    );
    db.set_page_grant(&owner, page, grant(a.guest.id, GrantChange::Remove))
        .await?;
    put(&server, page, &a.member, line("old", a.guest.id)?).await?;
    settle(&server, page).await?;
    let week = "UPDATE page_mentions SET waits_until = now()";
    server.test_db.run(week, &[]).await?;
    put(&server, page, &a.member, line("gone", a.guest.id)?).await?;
    settle(&server, page).await?;
    take(&server, page, &a.member).await?;
    settle(&server, page).await?;
    let known_now = [says("gone", "waiting", false), says("old", "quiet", true)];
    assert_eq!(known(&server, page).await?, known_now);
    let level = AccessLevel::View;
    db.set_page_grant(&owner, page, grant(a.guest.id, GrantChange::Set { level }))
        .await?;
    settle(&server, page).await?;
    assert_eq!(inbox(&server, &guest).await?, []);
    server.close().await
}

/// **What one writer mentions somebody for on one page is one entry**: it is listed and counted once, a mark is for all
/// of it, and what is taken out of the text takes nothing else along. Another writer and another page are other entries,
/// A mention on a page in the trash waits until the page is back.
#[tokio::test]
async fn a_page_in_the_trash_tells_nobody_until_it_is_back() -> Result<()> {
    let server = Server::start().await?;
    let (a, page, db) = (&server.world.a, server.pages.extended, server.db());
    let admin = reader(&server, &a.admin).await?;
    let owner = reader(&server, &a.owner).await?;
    put(&server, page, &a.member, line("m", a.admin.id)?).await?;
    read_anew(&server, page).await?;
    let due = {
        time_goes_by(&server).await?;
        db.mentions_due().await?
    };
    db.trash_page(&owner, page).await?;
    assert_eq!(db.mentions_due().await?, []);
    // Somebody had found it before it went there.
    db.tell_of_mentions(due[0]).await?;
    assert_eq!(known(&server, page).await?, [says("m", "waiting", true)]);
    db.restore_page(&owner, page, &zettel_api::PageRestore::Original)
        .await?;
    tell(db).await?;
    assert_eq!(told(&server, &admin).await?.len(), 1);
    server.close().await
}

/// **Who mentioned is whoever wrote it first**, and not whoever has moved it since, nor whoever typed its id as a word. A
/// program says that it is one.
#[tokio::test]
async fn whoever_wrote_it_first_has_mentioned() -> Result<()> {
    let server = Server::start().await?;
    let (a, page) = (&server.world.a, server.pages.child);
    let admin = reader(&server, &a.admin).await?;
    put(&server, page, &a.guest, paragraph("m")).await?;
    put(&server, page, &a.member, line("m", a.admin.id)?).await?;
    take(&server, page, &a.owner).await?;
    put(&server, page, &a.owner, line("m", a.admin.id)?).await?;
    settle(&server, page).await?;
    assert_eq!(
        told(&server, &admin).await?,
        [("m".to_owned(), a.member.id)]
    );
    server.close().await
}

/// **What nobody has written tells nobody**: a text without an entry in the log that wrote the mention.
#[tokio::test]
async fn a_mention_that_no_entry_has_written_is_quiet() -> Result<()> {
    let server = Server::start().await?;
    let (a, page) = (&server.world.a, server.pages.child);
    server.write(page, &["Nobody is here"]).await?;
    let body = server.body(page).await?;
    let projection = Projection {
        at: end(&server.read(page).await?),
        content: PageContent::new(vec![line("m", a.admin.id)?]),
    };
    let db = server.db();
    assert!(
        db.store_projection(server.writer(), &body, &projection)
            .await?
    );
    assert_eq!(known(&server, page).await?, [says("m", "quiet", true)]);
    server.close().await
}

/// **A version that comes back tells nobody**, also of a mention that nothing is known of. One that is typed is new.
#[tokio::test]
async fn a_version_that_comes_back_is_quiet() -> Result<()> {
    let server = Server::start().await?;
    let (a, page) = (&server.world.a, server.pages.child);
    server.write(page, &["Now"]).await?;
    let read = server.read(page).await?;
    let mut open = server.open(page).await?;
    let older = vec![line("m", a.admin.id)?];
    let known_threads = KnownThreads::default();
    let plan = Plan::bring_back(end(&read).into(), older, known_threads, |_| {});
    open.edit_as_server(a.member.id, plan);
    let batch = open.batch().context("nothing to save")?;
    let brings: Vec<Brings> = batch.rows().map(|row| row.brings).collect();
    assert_eq!(brings, [Brings::Back].repeat(brings.len()));
    assert_eq!(server.save(&[&batch]).await?, [SaveResult::Saved]);
    settle(&server, page).await?;
    assert_eq!(known(&server, page).await?, [says("m", "quiet", true)]);
    server.close().await
}

/// **Whoever makes a page with a text mentions people in it. A copy of the page does not**, and nor does somebody who
/// moves a mention on the copy.
#[tokio::test]
async fn a_new_page_tells_and_a_copy_of_it_does_not() -> Result<()> {
    let server = Server::start().await?;
    let (a, db) = (&server.world.a, server.db());
    let admin = reader(&server, &a.admin).await?;
    let blocks = vec![line("m", a.admin.id)?, line("own", a.member.id)?];
    let first = FirstBody::new(seed(&blocks)?, &PageContent::new(blocks))?;
    let text = FirstText {
        writer: server.writer(),
        body: &first,
        files: &[],
    };
    let new = PageDraft {
        place: NewPlace::last_in(server.pages.team.top()),
        title: "Trip".to_owned().try_into()?,
        icon: None,
        tags: Vec::new(),
    };
    let made = db.create_page_with(&server.scope, &new, Some(text)).await?;
    let page = made.page.id;
    let there = [says("m", "waiting", true), says("own", "quiet", true)];
    assert_eq!(known(&server, page).await?, there);
    let copied = copy(&server, page).await?;
    let quiet = [says("m", "quiet", true), says("own", "quiet", true)];
    assert_eq!(known(&server, copied).await?, quiet);

    take(&server, copied, &a.owner).await?;
    put(&server, copied, &a.owner, line("m", a.admin.id)?).await?;
    settle(&server, copied).await?;
    let told = inbox(&server, &admin).await?;
    let pages: Vec<PageId> = told.iter().map(|told| told.page.page_id).collect();
    assert_eq!(pages, [page]);
    server.close().await
}

/// **A page that begins again loses nobody**: what was typed right before that is in the log of the document that it had.
#[tokio::test]
async fn a_mention_from_right_before_a_new_document_is_told() -> Result<()> {
    let server = Server::start().await?;
    let (a, page, db) = (&server.world.a, server.pages.child, server.db());
    let admin = reader(&server, &a.admin).await?;
    put(&server, page, &a.member, line("m", a.admin.id)?).await?;
    let blocks = vec![line("m", a.admin.id)?];
    let new = zettel_db::body::NewBody {
        snapshot: seed(&blocks)?,
        content: PageContent::new(blocks),
    };
    let restart = Restart {
        reason: zettel_collab::StartOverReason::ManyClients,
        from: end(&server.read(page).await?),
    };
    let body = server.body(page).await?;
    let begun = db.start_over(server.writer(), &body, restart, &new).await?;
    assert!(begun.is_some());
    settle(&server, page).await?;
    assert_eq!(
        told(&server, &admin).await?,
        [("m".to_owned(), a.member.id)]
    );
    server.close().await
}

/// What a program writes for somebody is written by them, and says so.
#[tokio::test]
async fn a_program_says_that_it_is_one() -> Result<()> {
    let server = Server::start().await?;
    let (a, page) = (&server.world.a, server.pages.child);
    let admin = reader(&server, &a.admin).await?;
    let blocks = vec![line("m", a.admin.id)?];
    let plan = Plan::append(blocks, |_| {}).with(std::sync::Arc::new(zettel_collab::Receipt {
        through: Some(Through {
            via: zettel_api::TokenVia::Mcp,
            token: a.token,
        }),
        ..zettel_collab::Receipt::default()
    }));
    let mut open = server.open(page).await?;
    open.edit_as_server(a.member.id, plan);
    server.save_all(&mut open).await?;
    settle(&server, page).await?;
    let told = inbox(&server, &admin).await?;
    let NotificationAbout::PageMention {
        by: CommentAuthor::Person { person, through },
        ..
    } = &told[0].about
    else {
        anyhow::bail!("{told:?}");
    };
    assert_eq!(person.user_id, a.member.id);
    assert!(
        matches!(through, Some(EditedThrough::Mcp { token: Some(_) })),
        "{through:?}"
    );
    server.close().await
}

/// **Nobody is told of what stood there before**: not of a mention in a text that was read, not of one that the last
/// server had not come to read, and not of one that somebody moves afterwards.
#[tokio::test]
async fn nobody_is_told_of_what_a_page_had_before_the_upgrade() -> Result<()> {
    let db = TestDb::new().await?;
    let schema = "DROP SCHEMA public CASCADE; CREATE SCHEMA public";
    sqlx::raw_sql(schema).execute(db.pool()).await?;
    MIGRATOR.run_to(BEFORE, db.pool()).await?;
    let world = zettel_test_support::fixtures::World::create(&db).await?;
    let space = Tree::new(&db, &world.a).team_space("Everybody").await?;
    let page = Tree::new(&db, &world.a).page(space.top(), "Old").await?;
    let blocks = [
        line("read", world.a.admin.id)?,
        line("read", world.a.owner.id)?,
    ];
    let blocks = serde_json::to_string(&blocks)?;
    sqlx::raw_sql(
        "INSERT INTO page_doc (workspace_id, page_id, schema_version) SELECT workspace_id, id, 1 FROM pages;
         INSERT INTO page_doc_update (workspace_id, page_id, generation, seq, data, author_id, writer)
         SELECT workspace_id, id, 1, 1, '\\x0000', created_by, uuidv7() FROM pages",
    )
    .execute(db.pool())
    .await?;
    sqlx::query(
        "INSERT INTO page_projection (workspace_id, page_id, generation, seq, writer, projector_version, blocks, search_text)
         SELECT workspace_id, id, 1, 0, uuidv7(), 3, $1::jsonb, '' FROM pages",
    )
    .bind(blocks)
    .execute(db.pool())
    .await?;
    MIGRATOR.run(db.pool()).await?;
    let rows: Vec<(Uuid, String, Uuid, String, bool)> =
        sqlx::query_as("SELECT page_id, mention_id, user_id, state, stands FROM page_mentions")
            .fetch_all(db.pool())
            .await?;
    let quiet = (
        page.0,
        "read".to_owned(),
        world.a.admin.id.0,
        "quiet".to_owned(),
        true,
    );
    assert_eq!(rows, [quiet]);
    let new = db
        .texts("SELECT is_new::text FROM page_doc_update", &[])
        .await?;
    assert_eq!(new, [Some("false".to_owned())]);
    db.close().await
}
