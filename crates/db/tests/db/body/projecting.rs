//! What is made from the content of a page, and who hears of it.

use std::sync::Arc;

use anyhow::{Context as _, Result};
use time::OffsetDateTime;
use tokio::sync::broadcast::Receiver;
use uuid::Uuid;
use zettel_api::{AccessListId, Block, BlockContent, Inline, Mark, PageId, ThreadId};
use zettel_collab::{LogSeq, Plan, Position};
use zettel_db::body::{PROJECTOR_VERSION, PageContent, Projection, Within};
use zettel_db::{Committed, DbError, PageSet, WorkspaceSignal};
use zettel_doc::blocks::{COMMENT_RANGE, comment_mark};
use zettel_doc::engine::{DocEngine as _, Edit, Element, Node, TextRange, TextRun};
use zettel_test_support::fixtures::{Comments, Tree, paragraph};
use zettel_test_support::open_page::load;

use super::support::{Server, end, point};

/// The entry `seq` of the page, whoever wrote it.
fn at(end: Position, seq: u32) -> Position {
    Position {
        seq: LogSeq::new(seq),
        ..end
    }
}

pub(super) fn text(lines: &[&str]) -> Vec<Block> {
    lines.iter().map(|line| paragraph(line)).collect()
}

pub(super) async fn project(
    server: &Server,
    page: PageId,
    at: Position,
    blocks: Vec<Block>,
) -> Result<bool, DbError> {
    let body = server.body(page).await.map_err(DbError::Internal)?;
    let content = PageContent::new(blocks);
    let projection = Projection { at, content };
    let stored = server
        .db()
        .store_projection(server.writer(), &body, &projection);
    stored.await
}

/// The date of a page, and the marker for the search index.
async fn marks(server: &Server, page: PageId) -> Result<(OffsetDateTime, Uuid)> {
    let marks = sqlx::query_as("SELECT updated_at, search_version FROM pages WHERE id = $1");
    Ok(marks.bind(page.0).fetch_one(server.test_db.pool()).await?)
}

/// When the entries of a page were written, on the hour of the day given for each.
async fn typed_at(server: &Server, page: PageId, hours: &[i32]) -> Result<()> {
    for (seq, hour) in (1_i64..).zip(hours) {
        sqlx::query(
            "UPDATE page_doc_update SET created_at = '2027-01-01Z'::timestamptz + $3 * interval '1 hour'
              WHERE page_id = $1 AND seq = $2",
        )
        .bind(page.0)
        .bind(seq)
        .bind(hour)
        .execute(server.test_db.pool())
        .await?;
    }
    Ok(())
}

fn hour(at: OffsetDateTime) -> (i32, u8) {
    (at.year(), at.hour())
}

#[tokio::test]
async fn the_date_moves_with_the_content_and_never_back() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    server.write(page, &["Three", "Four"]).await?;
    typed_at(&server, page, &[10, 11, 12, 9]).await?;
    let last = end(&server.read(page).await?);
    let before = marks(&server, page).await?;

    assert!(project(&server, page, at(last, 1), text(&["a"])).await?);
    let first = marks(&server, page).await?;
    assert_eq!(hour(first.0), (2027, 10));
    assert_ne!(first.1, before.1);

    // The same content under a later entry.
    assert!(project(&server, page, at(last, 2), text(&["a"])).await?);
    assert_eq!(marks(&server, page).await?, first);

    // An older projection that comes late, and the same once more.
    assert!(!project(&server, page, at(last, 1), text(&["old"])).await?);
    assert!(!project(&server, page, at(last, 2), text(&["old"])).await?);
    assert_eq!(marks(&server, page).await?, first);

    // Bold. That is another content and the same text.
    let mut bold = text(&["a"]);
    bold[0].content = BlockContent::Paragraph {
        text: vec![Inline::Text {
            text: "a".to_owned(),
            marks: vec![Mark::Bold],
        }],
    };
    assert!(project(&server, page, at(last, 3), bold).await?);
    let third = marks(&server, page).await?;
    assert_eq!(hour(third.0), (2027, 12));

    // The clock went back before the last edit.
    assert!(project(&server, page, at(last, 4), text(&["b"])).await?);
    let fourth = marks(&server, page).await?;
    assert_eq!(fourth.0, third.0);
    assert_ne!(fourth.1, third.1);
    server.close().await
}

/// The date is that of the new title already, so nothing seems to change.
#[tokio::test]
async fn text_from_before_the_page_was_renamed_gets_into_the_index() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    typed_at(&server, page, &[10, 11]).await?;
    let last = end(&server.read(page).await?);
    assert!(project(&server, page, at(last, 1), text(&["a"])).await?);
    server
        .run(
            "UPDATE pages SET title = 'New', updated_at = '2027-01-01 12:00Z', edited_by = id WHERE id = $1",
            page,
        )
        .await?;
    let renamed = marks(&server, page).await?;
    assert!(project(&server, page, last, text(&["b"])).await?);
    let projected = marks(&server, page).await?;
    assert_eq!(projected.0, renamed.0);
    assert_ne!(projected.1, renamed.1);
    // The last edit is still the new title.
    let same = "SELECT 1::text FROM pages WHERE id = $1::uuid AND edited_by = id";
    let same = server.test_db.texts(same, &[&page.0.to_string()]).await?;
    assert_eq!(same.len(), 1);
    server.close().await
}

/// The server puts the mark of a new comment on all the text of the page, for a member who commented.
async fn comment(server: &Server, page: PageId) -> Result<ThreadId> {
    let thread_id = ThreadId::generate();
    let mark = comment_mark(thread_id);
    let plan = Plan::new(0, move |_, _| {
        let (range, most) = (TextRange::everything(), COMMENT_RANGE);
        Ok(vec![Edit::AddMark {
            range,
            mark,
            most,
            beside: zettel_doc::engine::Beside::Every,
        }])
    });
    let mut open = server.open(page).await?;
    open.edit_as_server(server.member(), plan.as_server());
    server.save_all(&mut open).await?;
    Ok(thread_id)
}

/// A comment is no edit of the page, and neither is text that the server puts back: it writes both by itself,
/// in entries without an author. They are content, so the page is projected again, and its date and its last
/// editor stay those of the last entry that somebody wrote.
#[tokio::test]
async fn what_the_server_writes_by_itself_is_no_edit_of_the_page() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    server.write(page, &["Three"]).await?;
    let threads = [comment(&server, page).await?, comment(&server, page).await?];
    typed_at(&server, page, &[10, 11, 12, 13, 14]).await?;
    let id = page.0.to_string();
    let authors = "SELECT coalesce(author_id::text, 'the server') FROM page_doc_update
                    WHERE page_id = $1::uuid ORDER BY seq";
    let authors = server.test_db.texts(authors, &[&id]).await?;
    let member = Some(server.member().0.to_string());
    let its_own = Some("the server".to_owned());
    assert_eq!(authors[2..], [member.clone(), its_own.clone(), its_own]);
    let last = end(&server.read(page).await?);
    let editor = async || {
        let editor = "SELECT edited_by::text FROM pages WHERE id = $1::uuid";
        server.test_db.texts(editor, &[&id]).await
    };
    let commented = |threads: &[ThreadId]| {
        let marks = threads.iter().map(|thread_id| Mark::Comment {
            thread_id: *thread_id,
        });
        let text = vec![Inline::Text {
            text: "a".to_owned(),
            marks: marks.collect(),
        }];
        vec![Block::new(BlockContent::Paragraph { text })]
    };

    assert!(project(&server, page, at(last, 3), text(&["a"])).await?);
    let edited = marks(&server, page).await?;
    assert_eq!(hour(edited.0), (2027, 12));
    assert_eq!(editor().await?, std::slice::from_ref(&member));

    // The first mark, an hour later: other content, the same text, and nobody has edited anything.
    assert!(project(&server, page, at(last, 4), commented(&threads[..1])).await?);
    assert_eq!(marks(&server, page).await?, edited);
    assert_eq!(editor().await?, [member]);

    // Somebody renames the page, and then the second mark is projected: the last edit is the new title, and
    // not the text of the member from before it.
    let rename = "UPDATE pages SET title = 'New', updated_at = '2027-01-01 13:30Z', edited_by = id WHERE id = $1";
    server.run(rename, page).await?;
    let renamed = marks(&server, page).await?;
    assert!(project(&server, page, last, commented(&threads)).await?);
    assert_eq!(marks(&server, page).await?, renamed);
    assert_eq!(editor().await?, [Some(id.clone())]);
    server.close().await
}

/// Whose edit the last one was is asked of the log alone: the last entry up to the projected one that somebody
/// wrote. Whether that entry changed a block nobody asks, as nobody did before the server wrote marks for
/// comments. So a person whose entry left the blocks as they were is named, at the time of that entry, once
/// the server has written something after it.
#[tokio::test]
async fn the_last_editor_is_who_wrote_last_whatever_that_entry_changed() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    server.write(page, &["Three"]).await?;
    let thread = comment(&server, page).await?;
    typed_at(&server, page, &[10, 11, 12, 13]).await?;
    let id = page.0.to_string();
    let last = end(&server.read(page).await?);
    assert_eq!(last.seq, LogSeq::new(4));
    // The third entry is another person's, and changes no block.
    let other = server.world.a.admin.id;
    sqlx::query("UPDATE page_doc_update SET author_id = $2 WHERE page_id = $1 AND seq = 3")
        .bind(page.0)
        .bind(other.0)
        .execute(server.test_db.pool())
        .await?;
    let editor = async || {
        let editor = "SELECT edited_by::text FROM pages WHERE id = $1::uuid";
        server.test_db.texts(editor, &[&id]).await
    };

    assert!(project(&server, page, at(last, 2), text(&["a"])).await?);
    let edited = marks(&server, page).await?;
    assert_eq!(hour(edited.0), (2027, 11));
    assert_eq!(editor().await?, [Some(server.member().0.to_string())]);
    assert!(project(&server, page, at(last, 3), text(&["a"])).await?);
    assert_eq!(marks(&server, page).await?, edited);
    assert_eq!(editor().await?, [Some(server.member().0.to_string())]);

    // The mark of the comment is projected: other content, and the last entry of a person is the third.
    let text = vec![Inline::Text {
        text: "a".to_owned(),
        marks: vec![Mark::Comment { thread_id: thread }],
    }];
    let commented = vec![Block::new(BlockContent::Paragraph { text })];
    assert!(project(&server, page, last, commented).await?);
    assert_eq!(hour(marks(&server, page).await?.0), (2027, 12));
    assert_eq!(editor().await?, [Some(other.0.to_string())]);
    server.close().await
}

/// What was announced since the last time.
fn told(signals: &mut Receiver<Arc<Committed>>) -> Vec<WorkspaceSignal> {
    let mut told = Vec::new();
    while let Ok(committed) = signals.try_recv() {
        if let Committed::Workspace { signals, .. } = &*committed {
            told.extend(signals.iter().cloned());
        }
    }
    told
}

#[tokio::test]
async fn the_index_hears_of_every_change_and_browsers_once_a_minute() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    server.write(page, &["Three"]).await?;
    let last = end(&server.read(page).await?);
    let mut signals = server.db().signals();
    let projected = WorkspaceSignal::BodyProjected(page);

    project(&server, page, at(last, 1), text(&["a"])).await?;
    let list: Uuid = sqlx::query_scalar("SELECT access_list_id FROM pages WHERE id = $1")
        .bind(page.0)
        .fetch_one(server.test_db.pool())
        .await?;
    let list = AccessListId(list);
    let changed = WorkspaceSignal::Pages(PageSet::Changed {
        before: list,
        after: list,
        page_ids: vec![page],
    });
    assert_eq!(told(&mut signals), [projected.clone(), changed]);
    project(&server, page, at(last, 2), text(&["b"])).await?;
    assert_eq!(told(&mut signals), [projected]);
    // Nothing new, and something old.
    project(&server, page, at(last, 3), text(&["b"])).await?;
    project(&server, page, at(last, 1), text(&["c"])).await?;
    assert_eq!(told(&mut signals), []);
    // Nobody lists the pages in the trash. Search still has to know.
    let page = server.pages.trashed;
    server.write(page, &["One"]).await?;
    let last = end(&server.read(page).await?);
    project(&server, page, last, text(&["d"])).await?;
    assert_eq!(told(&mut signals), [WorkspaceSignal::BodyProjected(page)]);
    server.close().await
}

/// **Whoever shows the threads of a page hears at once that one has its words, or has lost them**, also within the
/// minute after they were told of the page: nothing else says so to them. Letters that are typed into the words are
/// told in turn, as any others.
#[tokio::test]
async fn browsers_hear_at_once_of_a_thread_that_got_its_words_or_lost_them() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    server.write(page, &["Three"]).await?;
    let a = &server.world.a;
    let comments = Comments::new(&server.test_db, a);
    let (thread, _) = comments
        .thread(page, &a.member, &[Inline::LineBreak])
        .await?;
    // As a thread is whose mark was just stored, and nobody has read the page since.
    let marked = "UPDATE comment_threads SET anchor = 'text', marked_generation = 1, marked_seq = 0 WHERE page_id = $1";
    server.run(marked, page).await?;
    let last = end(&server.read(page).await?);
    let commented = |words: &str| {
        let text = vec![Inline::Text {
            text: words.to_owned(),
            marks: vec![Mark::Comment { thread_id: thread }],
        }];
        vec![Block::new(BlockContent::Paragraph { text })]
    };
    let mut signals = server.db().signals();
    let told_browsers = |signals: &mut Receiver<Arc<Committed>>| {
        let told = told(signals);
        told.iter()
            .filter(|signal| matches!(signal, WorkspaceSignal::Pages(_)))
            .count()
    };
    // Each content is read at the same entry again, as by a newer projector.
    let forget =
        "UPDATE page_projection SET projector_version = projector_version - 1 WHERE page_id = $1";

    project(&server, page, last, Vec::new()).await?;
    told_browsers(&mut signals);
    server.run(marked, page).await?;
    server.run(forget, page).await?;
    assert!(project(&server, page, last, commented("a")).await?);
    assert_eq!(told_browsers(&mut signals), 1, "its words are read");
    server.run(forget, page).await?;
    assert!(project(&server, page, last, commented("ab")).await?);
    assert_eq!(told_browsers(&mut signals), 0, "somebody types in them");
    server.run(forget, page).await?;
    assert!(project(&server, page, last, text(&["b"])).await?);
    assert_eq!(told_browsers(&mut signals), 1, "they are gone");
    server.run(forget, page).await?;
    assert!(project(&server, page, last, commented("ab")).await?);
    assert_eq!(told_browsers(&mut signals), 1, "they are back");
    server.close().await
}

/// An empty page that is projected for the first time is as empty as before.
#[tokio::test]
async fn a_page_without_content_changes_nothing() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.restricted;
    drop(server.open(page).await?);
    let before = marks(&server, page).await?;
    let mut signals = server.db().signals();
    let last = end(&server.read(page).await?);
    assert!(project(&server, page, last, Vec::new()).await?);
    assert_eq!(marks(&server, page).await?, before);
    assert_eq!(told(&mut signals), []);
    server.close().await
}

async fn linked_from(server: &Server, page: PageId) -> Result<Vec<Uuid>> {
    let targets = sqlx::query_scalar(
        "SELECT target_page_id FROM page_link WHERE source_page_id = $1 ORDER BY target_page_id",
    );
    Ok(targets
        .bind(page.0)
        .fetch_all(server.test_db.pool())
        .await?)
}

fn linking(pages: &[PageId]) -> Vec<Block> {
    let block = |page: &PageId| Block::new(BlockContent::PageLink { page_id: *page });
    pages.iter().map(block).collect()
}

#[tokio::test]
async fn links_are_those_of_the_content_to_pages_that_are_there() -> Result<()> {
    let server = Server::start().await?;
    let pages = &server.pages;
    let page = pages.child;
    server.write(page, &["Three"]).await?;
    let last = end(&server.read(page).await?);
    let tree = Tree::new(&server.test_db, &server.world.b);
    let space = tree.team_space("Elsewhere").await?;
    let elsewhere = tree.page(space.top(), "Elsewhere").await?;
    // `child` links to `extended` already.
    assert_eq!(linked_from(&server, page).await?, [pages.extended.0]);

    let named = [
        pages.root,
        pages.extended,
        elsewhere,
        PageId::generate(),
        pages.root,
    ];
    assert!(project(&server, page, at(last, 1), linking(&named)).await?);
    let mut expected = [pages.root.0, pages.extended.0];
    expected.sort_unstable();
    assert_eq!(linked_from(&server, page).await?, expected);

    assert!(project(&server, page, at(last, 2), linking(&[pages.root])).await?);
    assert_eq!(linked_from(&server, page).await?, [pages.root.0]);
    // An older one changes no links either.
    assert!(!project(&server, page, at(last, 1), linking(&named)).await?);
    assert_eq!(linked_from(&server, page).await?, [pages.root.0]);
    assert!(project(&server, page, last, Vec::new()).await?);
    assert!(linked_from(&server, page).await?.is_empty());
    server.close().await
}

/// Whoever deletes pages has locked some and waits for others. A projection that waited for one of the
/// first, with its own page locked, would never end.
#[tokio::test]
async fn a_link_to_a_page_that_is_being_deleted_is_left_for_later() -> Result<()> {
    let server = Server::start().await?;
    let (page, target) = (server.pages.child, server.pages.root);
    let last = end(&server.read(page).await?);
    let mut deleting = server.test_db.pool().begin().await?;
    sqlx::query("SELECT 1 FROM pages WHERE id = $1 FOR UPDATE")
        .bind(target.0)
        .execute(&mut *deleting)
        .await?;
    let refused = project(&server, page, last, linking(&[target])).await;
    assert!(
        matches!(refused, Err(DbError::Unavailable(_))),
        "{refused:?}"
    );
    // It gave up at once, and not after a while in which the two could have waited for each other.
    let why = format!(
        "{:#}",
        anyhow::Error::from(refused.err().context("refused")?)
    );
    assert!(why.contains("could not obtain lock"), "{why}");
    let body = server.body(page).await?;
    assert_eq!(
        server
            .db()
            .projected_body(&body, usize::MAX)
            .await?
            .and_then(Within::whole),
        None,
        "nothing is stored"
    );
    deleting.rollback().await?;
    assert!(project(&server, page, last, linking(&[target])).await?);
    // One that is there already needs no lock.
    let mut deleting = server.test_db.pool().begin().await?;
    sqlx::query("SELECT 1 FROM pages WHERE id = $1 FOR UPDATE")
        .bind(target.0)
        .execute(&mut *deleting)
        .await?;
    drop(deleting);
    assert_eq!(linked_from(&server, page).await?, [target.0]);
    server.close().await
}

/// Another one is being stored that brings other words, and this one brings the old ones back. It compares with
/// what is there when it is its turn, or the index would keep the words in between for ever.
#[tokio::test]
async fn projections_of_one_page_are_stored_one_after_the_other() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.child;
    server.write(page, &["Three"]).await?;
    let last = end(&server.read(page).await?);
    assert!(project(&server, page, at(last, 1), text(&["a"])).await?);
    let mut other = server.test_db.pool().begin().await?;
    for sql in [
        "SELECT 1 FROM pages WHERE id = $1 FOR NO KEY UPDATE",
        "UPDATE page_projection SET seq = 2, blocks = '[]', search_text = 'b' WHERE page_id = $1",
    ] {
        sqlx::query(sql).bind(page.0).execute(&mut *other).await?;
    }
    let before = marks(&server, page).await?;
    let ended = async {
        server.until_somebody_waits().await?;
        anyhow::Ok(other.commit().await?)
    };
    let (projected, ended) = tokio::join!(project(&server, page, last, text(&["a"])), ended);
    ended?;
    assert!(projected?);
    assert_ne!(marks(&server, page).await?.1, before.1, "the index has 'b'");
    server.close().await
}

/// The content that people and programs read without opening the page.
#[tokio::test]
async fn a_plain_read_gets_the_newest_content_or_none() -> Result<()> {
    let server = Server::start().await?;
    let pages = &server.pages;
    let read = async |page| {
        let body = server.body(page).await?;
        let Some(projected) = server
            .db()
            .projected_body(&body, usize::MAX)
            .await?
            .and_then(Within::whole)
        else {
            return anyhow::Ok(None);
        };
        Ok(Some((projected.at, projected.blocks().await?)))
    };
    let (at, blocks) = read(pages.extended).await?.context("it is projected")?;
    assert_eq!(blocks, server.bodies.written);
    assert_eq!(at, server.bodies.written_at);
    // Whoever has memory for less learns how much it is, and gets none of it.
    let body = server.body(pages.extended).await?;
    let whole = server
        .db()
        .projected_body(&body, usize::MAX)
        .await?
        .and_then(Within::whole);
    let whole = whole.context("it is projected")?;
    let bytes = whole.json().len();
    let within = async |most| server.db().projected_body(&body, most).await;
    assert_eq!(within(bytes).await?, Some(Within::Whole(whole)));
    assert_eq!(within(bytes - 1).await?, Some(Within::Longer(bytes)));

    // Never opened, and then opened and not edited.
    let (at, blocks) = read(pages.restricted).await?.context("it is empty")?;
    assert!(blocks.is_empty());
    drop(server.open(pages.restricted).await?);
    assert_eq!(at, point(&server.read(pages.restricted).await?));

    // Entries without a projection, a new entry, another version of the code, and damage.
    assert_eq!(read(pages.child).await?, None);
    let last = end(&server.read(pages.child).await?);
    project(&server, pages.child, last, text(&["a"])).await?;
    assert_eq!(
        read(pages.child).await?.context("projected")?.0,
        last.into()
    );
    server.write(pages.child, &["Three"]).await?;
    assert_eq!(read(pages.child).await?, None);
    server
        .run(
            "UPDATE page_projection SET projector_version = 0 WHERE page_id = $1",
            pages.extended,
        )
        .await?;
    assert_eq!(read(pages.extended).await?, None);
    assert_eq!(read(server.bodies.damaged).await?, None);
    server.close().await
}

/// After an update of the server, or going back to the one before.
#[tokio::test]
async fn the_version_of_the_code_that_runs_makes_its_own_projection() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.extended;
    let last = end(&server.read(page).await?);
    for version in [PROJECTOR_VERSION - 1, PROJECTOR_VERSION + 1] {
        let version = version.to_string();
        let set =
            "UPDATE page_projection SET projector_version = $2::smallint WHERE page_id = $1::uuid";
        server
            .test_db
            .run(set, &[&page.0.to_string(), &version])
            .await?;
        assert!(
            project(&server, page, last, text(&["a"])).await?,
            "{version}"
        );
        assert!(
            !project(&server, page, last, text(&["a"])).await?,
            "{version}"
        );
    }
    server.close().await
}

/// A document may hold it, and Postgres takes it nowhere. Not in the id of a block: no update gives a
/// block a name that is no id.
#[tokio::test]
async fn a_page_with_a_nul_character_is_projected() -> Result<()> {
    let server = Server::start().await?;
    let page = server.pages.restricted;
    let (mut open, mut tab) = server.typist(page, 11).await?;
    let element = |name| {
        let text = Element::new(name).with_child(TextRun::new("c\0d"));
        let text = text
            .with_attribute("id", name)
            .with_attribute("language", "e\0f");
        Node::from(text.with_attribute("href", "https://a.example/\0"))
    };
    let nodes = ["textBlock", "codeBlock", "unknown"].map(element);
    open.insert(&mut tab, nodes.to_vec())?;
    server.save_all(&mut open).await?;
    let read = server.read(page).await?;
    let blocks = zettel_doc::blocks::read(&load(&read.content, tab.client)?.tree()?);
    assert_eq!(blocks.len(), 3);
    assert!(project(&server, page, end(&read), blocks).await?);
    server.close().await
}
