//! Copies of pages with what is on them.

use std::collections::BTreeMap;

use anyhow::{Context as _, Result};
use zettel_api::{
    AccessLevel, ApiErrorCode, Block, BlockContent, FileId, ImageAlign, Inline, PageId, PageTitle,
    ParentRef, PartOf, SubpageCopy,
};
use zettel_collab::fresh_document;
use zettel_db::body::{BodyRef, FirstBody, PageContent, Within};
use zettel_db::tree::{CopiedText, CopyPlan};
use zettel_db::{DbError, Refusal};
use zettel_doc::blocks::{Copies, copy_of, links, read};
use zettel_doc::engine::{ClientId, DocEngine as _, OctoEngine};
use zettel_doc::schema::engine_config;
use zettel_test_support::fixtures::{Bodies, Tree, paragraph};
use zettel_test_support::open_page::load;

use super::support::{Server, whole};
use crate::support::{refusal, refused_as};

/// Reads what a plan needs and makes the copies of it, as the server does.
async fn text_of(server: &Server, plan: &CopyPlan) -> Result<CopiedText> {
    let mut trees = Vec::new();
    let mut named = Vec::new();
    for source in plan.sources() {
        let Some(body) = source.body() else {
            continue;
        };
        let tree = tree_of(server, &body).await?;
        named.extend(
            links(&read(&tree))
                .files
                .into_iter()
                .map(|file| (source.page(), file)),
        );
        trees.push((source.page(), tree));
    }
    let files = server
        .db()
        .files_to_copy(&server.scope, plan, &named)
        .await?;
    let mut bodies = BTreeMap::new();
    for (page, tree) in trees {
        let on_page = files.iter().filter(|file| file.page() == page);
        let copies = Copies {
            pages: plan.pages(),
            files: on_page.map(|file| (file.file(), file.copy())).collect(),
        };
        let tree = copy_of(&tree, &copies);
        let snapshot = fresh_document::<OctoEngine>(&tree, ClientId::random(), engine_config())?;
        let content = PageContent::new(read(&tree));
        bodies.insert(page, FirstBody::new(snapshot, &content)?);
    }
    Ok(CopiedText { bodies, files })
}

async fn tree_of(server: &Server, body: &BodyRef) -> Result<zettel_doc::engine::Tree> {
    let stored = whole(server.db().read_body(body).await?)?;
    Ok(load(&stored.content, ClientId::random())?.tree()?)
}

pub(super) async fn copy(server: &Server, page: PageId) -> Result<PageId> {
    let (db, scope) = (server.db(), &server.scope);
    let plan = db.plan_copy(scope, page, SubpageCopy::All).await?;
    let text = text_of(server, &plan).await?;
    let copied = db.duplicate_page(scope, &plan, Some(server.writer()), &text);
    Ok(copied.await?.context("the pages have changed")?.id)
}

/// The blocks of a page, read from its document and from what was made of it: the two are the same.
async fn blocks(server: &Server, page: PageId) -> Result<Vec<Block>> {
    let body = server.body(page).await?;
    let blocks = read(&tree_of(server, &body).await?);
    let projected = server
        .db()
        .projected_body(&body, usize::MAX)
        .await?
        .and_then(Within::whole);
    let projected = projected.context("not projected")?;
    assert_eq!(projected.blocks().await?, blocks);
    Ok(blocks)
}

/// The copy of the page with this title below `parent`.
async fn child(server: &Server, parent: PageId, title: &str) -> Result<PageId> {
    let tree = server
        .db()
        .tree_page(&server.scope, PartOf::default())
        .await?;
    let mut pages = tree.items.into_iter();
    let is_it = |page: &zettel_api::PageNode| {
        let placement = zettel_api::Placement::Child { parent_id: parent };
        page.placement() == placement && page.title.as_str() == title
    };
    Ok(pages.find(is_it).context("no such copy")?.id)
}

fn page_link(page_id: PageId) -> Block {
    let text = vec![Inline::PageLink { page_id }];
    Block::new(BlockContent::Paragraph { text })
}

fn image(file: FileId) -> Block {
    Block::new(BlockContent::Image {
        file_id: Some(file),
        alt: String::new(),
        width: None,
        align: ImageAlign::default(),
    })
}

#[tokio::test]
async fn links_between_copied_pages_and_files_lead_to_the_copies() -> Result<()> {
    let server = Server::start().await?;
    let (db, a, pages) = (server.db(), &server.world.a, &server.pages);
    let tree = Tree::new(&server.test_db, a);
    let bodies = Bodies::new(&server.test_db, a).await?;
    let below = |page_id| ParentRef::Page { page_id };
    let trip = tree.page(pages.team.top(), "Trip").await?;
    let hotel = tree.page(below(trip), "Hotel").await?;
    let empty = tree.page(below(trip), "Nothing yet").await?;
    let photo = bodies
        .file(hotel, "photo.png", ("image/png", b"png"))
        .await?;
    let elsewhere = server.bodies.file;
    bodies
        .write(
            trip,
            &[page_link(hotel), page_link(pages.child), page_link(empty)],
        )
        .await?;
    // It names a file of another page as well, which the member could read there.
    bodies
        .write(hotel, &[image(photo), image(elsewhere), page_link(trip)])
        .await?;
    // There is no room for anything.
    let room = "UPDATE instance_settings SET workspace_quota_bytes = (SELECT max(charged_bytes) FROM workspace_storage)";
    server.test_db.run(room, &[]).await?;
    let taken = "SELECT charged_bytes::text FROM workspace_storage ORDER BY workspace_id";
    let taken_before = server.test_db.texts(taken, &[]).await?;

    let copied = copy(&server, trip).await?;
    let hotel_copy = child(&server, copied, "Hotel").await?;
    let empty_copy = child(&server, copied, "Nothing yet").await?;
    let named = links(&blocks(&server, copied).await?).pages;
    assert_eq!(named, [hotel_copy, pages.child, empty_copy].into());
    let named = links(&blocks(&server, hotel_copy).await?);
    assert_eq!(named.pages, [copied].into());
    let access = db.page_access(&server.scope, hotel_copy, AccessLevel::View);
    let access = access.await?;
    let files = db.page_files(&access, PartOf::default()).await?.items;
    let [file] = &files[..] else {
        anyhow::bail!("one file goes along: {files:?}");
    };
    assert_ne!(file.id, photo);
    // That of the other page is as missing here as it was on the original.
    assert_eq!(named.files, [file.id, elsewhere].into());
    let blobs = "SELECT count(DISTINCT blob_id)::text FROM files WHERE name = 'photo.png'";
    assert_eq!(
        server.test_db.texts(blobs, &[]).await?,
        [Some("1".to_owned())]
    );
    assert_eq!(server.test_db.texts(taken, &[]).await?, taken_before);

    // Search and backlinks know the copies at once.
    let access = db.page_access(&server.scope, hotel_copy, AccessLevel::View);
    let linking = db.backlinks(&access.await?, PartOf::default()).await?;
    assert_eq!(
        linking.items.iter().map(|it| it.id).collect::<Vec<_>>(),
        [copied]
    );
    assert!(
        db.bodies_behind(None, 100)
            .await?
            .iter()
            .all(|it| it.body.page_id() != copied)
    );
    server.close().await
}

/// The document is a new one: what somebody types on the copy is on the copy alone.
#[tokio::test]
async fn a_copy_of_every_kind_of_block_can_be_edited() -> Result<()> {
    let server = Server::start().await?;
    let extended = server.pages.extended;
    // The page below it cannot be read, and is moved away.
    let broken = "DELETE FROM pages WHERE id = $1";
    server.run(broken, server.bodies.damaged).await?;
    let copied = copy(&server, extended).await?;
    let without_files = |blocks: &[Block]| -> Result<Vec<serde_json::Value>> {
        let mut json = serde_json::to_value(blocks)?;
        let blocks = json.as_array_mut().context("no list")?;
        for block in blocks.iter_mut() {
            if let Some(file) = block.pointer_mut("/content/file_id") {
                *file = serde_json::Value::Null;
            }
        }
        Ok(blocks.clone())
    };
    let original = blocks(&server, extended).await?;
    let copy = blocks(&server, copied).await?;
    assert_eq!(without_files(&copy)?, without_files(&original)?);
    server.write(copied, &["Only here"]).await?;
    assert_eq!(server.lines(copied).await?[0], "Only here");
    assert_eq!(blocks(&server, extended).await?, original);
    server.close().await
}

#[tokio::test]
async fn what_changes_while_a_copy_is_prepared_makes_it_plan_again() -> Result<()> {
    let server = Server::start().await?;
    let (db, a, scope) = (server.db(), &server.world.a, &server.scope);
    let tree = Tree::new(&server.test_db, a);
    let bodies = Bodies::new(&server.test_db, a).await?;
    let trip = tree.page(server.pages.team.top(), "Trip").await?;
    let hotel = tree
        .page(ParentRef::Page { page_id: trip }, "Hotel")
        .await?;
    let photo = bodies
        .file(hotel, "photo.png", ("image/png", b"png"))
        .await?;
    bodies.write(hotel, &[image(photo)]).await?;
    let count = "SELECT count(*)::text FROM pages";
    let new = zettel_api::PageDraft {
        place: zettel_api::NewPlace::last_in(ParentRef::Page { page_id: trip }),
        title: PageTitle::try_from("Flight".to_owned())?,
        icon: None,
        tags: Vec::new(),
    };

    let plan = db.plan_copy(scope, trip, SubpageCopy::All).await?;
    let text = text_of(&server, &plan).await?;
    let added = db.create_page(scope, &new).await?.id;
    let before = server.test_db.texts(count, &[]).await?;
    let writer = Some(server.writer());
    assert!(
        db.duplicate_page(scope, &plan, writer, &text)
            .await?
            .is_none()
    );
    assert_eq!(server.test_db.texts(count, &[]).await?, before);

    db.trash_page(scope, added).await?;
    db.trash_page(scope, hotel).await?;
    assert!(
        db.duplicate_page(scope, &plan, writer, &text)
            .await?
            .is_none()
    );
    db.restore_page(scope, hotel, &zettel_api::PageRestore::Original)
        .await?;
    server
        .run("DELETE FROM files WHERE page_id = $1", hotel)
        .await?;
    assert!(
        db.duplicate_page(scope, &plan, writer, &text)
            .await?
            .is_none()
    );
    assert_eq!(server.test_db.texts(count, &[]).await?, before);
    copy(&server, trip).await?;
    server.close().await
}

/// Nobody may think that they have a copy of a text, and have none.
#[tokio::test]
async fn a_text_that_cannot_come_along_is_said() -> Result<()> {
    let server = Server::start().await?;
    let (db, scope, pages) = (server.db(), &server.scope, &server.pages);
    // `extended` has a page below it that is damaged.
    for (subpages, refused) in [
        (SubpageCopy::None, None),
        (SubpageCopy::All, Some(ApiErrorCode::PageDamaged)),
    ] {
        let plan = db.plan_copy(scope, pages.extended, subpages).await;
        assert_eq!(refused_as(plan), refused);
    }
    // Whoever forgets the text of one gets no copy at all.
    let plan = db.plan_copy(scope, pages.child, SubpageCopy::None).await?;
    let nothing = CopiedText::default();
    let text = text_of(&server, &plan).await?;
    for (writer, text) in [(Some(server.writer()), &nothing), (None, &text)] {
        let copied = db.duplicate_page(scope, &plan, writer, text).await;
        assert!(matches!(copied, Err(DbError::Internal(_))), "{copied:?}");
    }
    server.close().await
}

#[tokio::test]
async fn more_than_64_mib_are_not_copied_at_once() -> Result<()> {
    let server = Server::start().await?;
    let (db, a, scope) = (server.db(), &server.world.a, &server.scope);
    let tree = Tree::new(&server.test_db, a);
    let bodies = Bodies::new(&server.test_db, a).await?;
    let parent = tree.page(server.pages.team.top(), "Archive").await?;
    for number in 0..5 {
        let page_id = parent;
        let title = number.to_string();
        let page = tree.page(ParentRef::Page { page_id }, &title).await?;
        bodies.write(page, &[paragraph("Long")]).await?;
    }
    // Four of 16 MiB each, and a little.
    let fill =
        "UPDATE page_doc SET snapshot = snapshot || decode(repeat('00', 16 * 1024 * 1024), 'hex')
                 WHERE page_id IN (SELECT id FROM pages WHERE parent_id = $1 AND title <> '4')";
    server.run(fill, parent).await?;
    let plan = db.plan_copy(scope, parent, SubpageCopy::All).await;
    assert_eq!(refusal(plan)?.code, ApiErrorCode::Conflict);
    server
        .run(
            "DELETE FROM pages WHERE parent_id = $1 AND title = '0'",
            parent,
        )
        .await?;
    db.plan_copy(scope, parent, SubpageCopy::All).await?;
    let trashed = db
        .plan_copy(scope, server.pages.trashed, SubpageCopy::None)
        .await;
    assert_eq!(refusal(trashed)?, Refusal::PAGE_TRASHED);
    server.close().await
}
