//! Exports of Zettel itself: what somebody takes out of one workspace is there again in another one.

use std::collections::BTreeMap;

use anyhow::{Context as _, Result, ensure};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use zettel_api::{
    AccessLevel, Block, BlockColor, FileId, Grantee, Import, ImportId, ImportItem, ImportItemState,
    ImportItems, ImportSource, ImportStatus, ImportWarning, PageId, ParentRef, ReportedLabels,
    UnlinkedChoice, WorkspaceId,
};
use zettel_doc::blocks::seed_again;
use zettel_doc::engine::{ClientId, DocEngine as _, Element, Node, OctoEngine, Stored};
use zettel_doc::schema::engine_config;
use zettel_export::{PageContent, PageRecord};
use zettel_test_support::fixtures::{Actor, Bodies, Comments, Tags, TestSpace, Tree, words};
use zettel_test_support::until_some;

use super::support::Stage;
use crate::exports::Unpacked;

/// One block of every kind, as the API publishes them.
const GOLDEN: &str = include_str!("../../../../api/src/blocks_golden.json");
/// What they name.
const PAGE: &str = "0190b2f0-7c3a-7e4b-9a51-0242ac120002";
const FILE: &str = "0190b2f0-7c3a-7e4b-9a51-0242ac120003";
const USER: &str = "0190b2f0-7c3a-7e4b-9a51-0242ac120001";
const THREAD: &str = "0190b2f0-7c3a-7e4b-9a51-0242ac1200a1";

/// A page in the space Kitchen with every kind of block, a file and threads, and what is around it.
struct Kitchen {
    space: TestSpace,
}

/// The nodes of these blocks, with their comments and something that no version knows.
fn nodes(blocks: &[Block]) -> Result<Vec<Node>> {
    let snapshot = seed_again(blocks)?;
    let stored = Stored {
        snapshot: Some(snapshot.as_bytes()),
        log: Vec::new(),
    };
    let page = OctoEngine::load(ClientId::random(), &stored, engine_config())?;
    let mut nodes = page.tree()?.children.clone();
    nodes.push(Node::Element(Element::new("whiteboard")));
    Ok(nodes)
}

impl Kitchen {
    async fn create(stage: &Stage) -> Result<Self> {
        let (db, a) = (&stage.test_db, &stage.world.a);
        let both = &stage.world.both;
        let tree = Tree::new(db, a).by(both);
        let space = tree.team_space("Kitchen").await?;
        // Theirs as well, so that the export has them.
        tree.grant(
            space.list,
            Grantee::User { user_id: both.id },
            AccessLevel::Full,
        )
        .await?;
        let soup = tree.page(space.top(), "Soup / Suppe").await?;
        let below = ParentRef::Page { page_id: soup };
        let salt = tree.page(below, "Salt").await?;
        let bread = tree.page(below, "Bread").await?;
        let again = tree.page(space.top(), "").await?;
        db.run(
            "UPDATE pages SET icon = '🍲', other_names = ARRAY['Broth', 'Potage'], created_at = '2001-02-03 04:05:06Z',
                              updated_at = '2004-05-06 07:08:09Z' WHERE id = $1::uuid",
            &[&soup.0.to_string()],
        )
        .await?;

        let comments = Comments::new(db, a);
        let (about_words, _) = comments.thread(soup, both, &words("Which one?")).await?;
        db.run(
            "UPDATE comment_threads SET anchor = 'text', quote = 'all', marked_generation = 1, marked_seq = 1
              WHERE id = $1::uuid",
            &[&about_words.0.to_string()],
        )
        .await?;
        let (open, _) = comments
            .thread(soup, &a.member, &words("More salt"))
            .await?;
        comments.answer((soup, open), both, &words("No")).await?;
        comments.resolve(about_words, both).await?;

        let bodies = Bodies::new(db, a).await?;
        let file = bodies
            .file(
                soup,
                "map.png",
                ("image/png", b"\x89PNG\r\n\x1a\n and more"),
            )
            .await?;
        bodies
            .file(
                bread,
                "forgotten.pdf",
                ("application/pdf", b"%PDF-1.7 beside"),
            )
            .await?;
        // It says the same so often that a reader could take it for a bomb.
        let content = json!({ "type": "code", "language": null, "text": "x".repeat(3 << 20) });
        let block =
            serde_json::from_value(json!({ "id": "long", "indent": 0, "content": content }))?;
        bodies.write(again, &[block]).await?;
        let golden = GOLDEN
            .replace(PAGE, &salt.0.to_string())
            .replace(FILE, &file.0.to_string())
            .replace(USER, &a.member.id.0.to_string())
            .replace(THREAD, &about_words.0.to_string());
        let mut golden: Vec<Block> = serde_json::from_str(&golden)?;
        // The last one is what no document can be made of: `nodes` has another.
        golden.pop();
        bodies.draw(soup, nodes(&golden)?).await?;
        // It links to one that comes later, and to one that is in no export.
        bodies.mark(salt, "See", bread).await?;
        bodies.mark(bread, "See", stage.pages.diary).await?;

        let tags = Tags::new(db, a).await?;
        tags.tag("Dinner", BlockColor::Violet, &[soup, bread])
            .await?;
        tags.tag("quick", BlockColor::Rose, &[bread]).await?;
        Ok(Self { space })
    }
}

async fn call(
    stage: &Stage,
    who: &Actor,
    (method, uri): (Method, &str),
    body: Option<Value>,
) -> Result<bytes::Bytes> {
    let call = stage.app.call(method, uri).cookie(who);
    let answer = match body {
        Some(body) => call.json(body.to_string()).send().await?,
        None => call.send().await?,
    };
    ensure!(answer.status.is_success(), "{uri}: {answer:?}");
    Ok(answer.body)
}

pub(super) async fn export(
    stage: &Stage,
    who: &Actor,
    workspace: WorkspaceId,
    of: &str,
) -> Result<Vec<u8>> {
    let uri = format!("/api/workspaces/{}{of}/export", workspace.0);
    Ok(call(stage, who, (Method::GET, &uri), None).await?.to_vec())
}

/// Sends an export to the second workspace, and waits for the report.
pub(super) async fn upload(stage: &Stage, who: &Actor, zip: Vec<u8>) -> Result<Import> {
    let b = stage.world.b.id;
    let uri = format!("/api/workspaces/{}/imports?name=kitchen.zip", b.0);
    let sent = stage
        .app
        .call(Method::POST, &uri)
        .cookie(who)
        .bytes(zip)
        .send()
        .await?;
    ensure!(sent.status == StatusCode::CREATED, "{sent:?}");
    settled(stage, who, sent.json::<Import>()?.id).await
}

pub(super) async fn settled(stage: &Stage, who: &Actor, import: ImportId) -> Result<Import> {
    let uri = format!(
        "/api/workspaces/{}/imports/{}",
        stage.world.b.id.0, import.0
    );
    until_some("the import does nothing more by itself", async || {
        let import = call(stage, who, (Method::GET, &uri), None).await?;
        let import: Import = serde_json::from_slice(&import)?;
        let is_busy = matches!(
            import.status,
            ImportStatus::Uploading | ImportStatus::Analysing | ImportStatus::Running { .. }
        );
        Ok((!is_busy).then_some(import))
    })
    .await
}

/// Starts it with all of its tags, and waits for its end. Returns the page that everything is under.
pub(super) async fn run(
    stage: &Stage,
    who: &Actor,
    import: &Import,
    into: ParentRef,
) -> Result<(PageId, Import)> {
    let ImportStatus::Ready { report, .. } = &import.status else {
        anyhow::bail!("{import:?}");
    };
    let ReportedLabels::Shown { tags } = &report.labels else {
        anyhow::bail!("{report:?}");
    };
    let names: Vec<_> = tags.iter().map(|tag| &tag.name).collect();
    let start =
        json!({ "parent": into, "tags": names, "unlinked_attachments": UnlinkedChoice::Append });
    let uri = format!(
        "/api/workspaces/{}/imports/{}/start",
        stage.world.b.id.0, import.id.0
    );
    call(stage, who, (Method::POST, &uri), Some(start)).await?;
    let done = settled(stage, who, import.id).await?;
    let ImportStatus::Done { root_page_id, .. } = done.status else {
        anyhow::bail!("{done:?}");
    };
    Ok((root_page_id, done))
}

pub(super) async fn items(stage: &Stage, who: &Actor, import: ImportId) -> Result<Vec<ImportItem>> {
    let uri = format!(
        "/api/workspaces/{}/imports/{}/items",
        stage.world.b.id.0, import.0
    );
    let items = call(stage, who, (Method::GET, &uri), None).await?;
    Ok(serde_json::from_slice::<ImportItems>(&items)?.items)
}

/// What an export says of each page, by the way to it, with the names of things in the place of their ids.
fn picture(zip: &[u8], root: Option<PageId>) -> Result<BTreeMap<String, Value>> {
    let archive = Unpacked::read(zip)?;
    let (manifest, records) = (archive.manifest()?, archive.records()?);
    let way = |page: PageId| {
        let above = |page: &PageId| records.get(page)?.parent_id.filter(|it| Some(*it) != root);
        let way = std::iter::successors(Some(page), above);
        let titles = way.map(|page| records.get(&page).map_or("", |it| it.title.as_str()));
        titles.collect::<Vec<_>>().join(" < ")
    };
    // Which of the pages beside it a page is. The positions themselves are others after an import.
    let above = |page: &PageRecord| page.parent_id.filter(|it| Some(*it) != root);
    let place = |page: &PageRecord| {
        let beside = records.values().filter(|it| Some(it.id) != root);
        let before = beside.filter(|it| {
            (above(it), it.space_id) == (above(page), page.space_id) && it.position < page.position
        });
        before.count()
    };
    let mut called: Vec<(String, String)> = Vec::new();
    called.extend(
        records
            .keys()
            .map(|page| (page.0.to_string(), format!("page {}", way(*page)))),
    );
    called.extend(manifest.tags.iter().map(|tag| {
        (
            tag.id.0.to_string(),
            format!("{} {}", tag.name.as_str(), tag.color.as_str()),
        )
    }));
    let mut bytes: BTreeMap<FileId, &[u8]> = BTreeMap::new();
    for record in records.values() {
        for (nth, thread) in record.threads.iter().enumerate() {
            called.push((thread.id.0.to_string(), format!("thread {nth}")));
        }
        for file in &record.files {
            called.push((
                file.file.id.0.to_string(),
                format!("file {}", file.file.name.as_str()),
            ));
            bytes.insert(file.file.id, archive.bytes(&file.path)?);
        }
    }
    let mut picture = BTreeMap::new();
    for record in records.values().filter(|record| Some(record.id) != root) {
        let PageContent::Whole { blocks } = &record.content else {
            anyhow::bail!("{} is damaged", record.title.as_str());
        };
        let threads = record.threads.iter().map(|thread| {
            let said = thread
                .comments
                .iter()
                .map(|comment| json!([comment.said, comment.created_at, comment.edited_at]));
            let resolved_at = match &thread.status {
                zettel_api::ThreadStatus::Open => None,
                zettel_api::ThreadStatus::Resolved { at, .. } => Some(at),
            };
            json!([
                thread.id,
                thread.anchor,
                resolved_at,
                said.collect::<Vec<_>>()
            ])
        });
        let files = record
            .files
            .iter()
            .map(|file| (&file.file.name, &bytes[&file.file.id]));
        let page = json!({
            "place": place(record), "title": record.title, "icon": record.icon, "names": record.other_names, "tags": record.tags,
            "created": record.created_at, "edited": record.updated_at, "blocks": blocks, "threads": threads.collect::<Vec<_>>(), "files": files.collect::<Vec<_>>(),
        });
        let text = called
            .iter()
            .fold(page.to_string(), |text, (id, name)| text.replace(id, name));
        let mut page: Value = serde_json::from_str(&text)?;
        // A view has another name in each database that was made of the same one (`properties/mod.rs` follows it there).
        for block in page["blocks"].as_array_mut().into_iter().flatten() {
            let view = block["content"].get_mut("view_id");
            if let Some(view) = view.filter(|view| view.is_string()) {
                *view = json!("its view");
            }
        }
        picture.insert(way(record.id), page);
    }
    Ok(picture)
}

/// How the page is said to be here that has everything: only what no other workspace can have is different.
fn as_text(soup: &mut Value) -> Result<()> {
    let blocks = soup["blocks"].as_array_mut().context("no blocks")?;
    let line = &mut blocks[1]["content"]["text"];
    assert_eq!(line[2]["type"], "mention");
    line[2] = json!({ "type": "text", "text": "@member-a", "marks": [] });
    let last = blocks.last_mut().context("no block")?;
    assert_eq!(last["content"]["type"], "unsupported");
    last["content"] = json!({ "type": "paragraph", "text": [] });
    let others = &mut soup["threads"][1][3][0][0];
    assert_eq!(others["text"][0]["text"], "More salt");
    *others = json!({ "kind": "text", "markdown": "**member-a:** More salt", "text": [
        { "type": "text", "text": "member-a:", "marks": [{ "type": "bold" }] },
        { "type": "text", "text": " More salt", "marks": [] },
    ] });
    Ok(())
}

/// **The way out and back in.** Every kind of block with all that it says, the tree in its order, icons, other names, tags
/// with their colours, files, links between pages and the threads of comments.
#[tokio::test]
async fn a_workspace_comes_back_as_it_was() -> Result<()> {
    let stage = Stage::new().await?;
    let both = &stage.world.both;
    let kitchen = Kitchen::create(&stage).await?;
    let of = format!("/spaces/{}", kitchen.space.id.0);
    let before = export(&stage, both, stage.world.a.id, &of).await?;
    let mut expected = picture(&before, None)?;
    assert_eq!(expected.len(), 4);
    as_text(expected.get_mut("Soup / Suppe").context("no soup")?)?;
    // A link to what is in no export is text, and the file that no page showed is at the end of its page.
    let bread = expected
        .get_mut("Bread < Soup / Suppe")
        .context("no bread")?;
    let blocks = bread["blocks"].as_array_mut().context("no blocks")?;
    let shown = serde_json::to_string(blocks)?;
    assert!(shown.contains(&stage.pages.diary.0.to_string()), "{shown}");

    let empty = Tree::new(&stage.test_db, &stage.world.b)
        .by(both)
        .private_space(both)
        .await?;
    let import = upload(&stage, both, before.clone()).await?;
    let ImportStatus::Ready {
        report, existing, ..
    } = &import.status
    else {
        anyhow::bail!("{import:?}");
    };
    assert_eq!((report.source, *existing), (ImportSource::Zettel, 0));
    // Nothing is kept of it beside the pages.
    assert_eq!((report.record_mib, report.kept_attributes), (0, 0));
    assert_eq!(
        (
            report.importable,
            report.skipped,
            report.unlinked_attachments
        ),
        (4, 0, 1)
    );
    let warned: Vec<_> = report
        .warnings
        .iter()
        .map(|it| (it.warning, it.count))
        .collect();
    use ImportWarning as W;
    assert_eq!(
        warned,
        [
            (W::UnsupportedElement, 1),
            (W::LinkUnresolved, 1),
            (W::PeopleAndAccessLeftOut, 1),
            (W::MentionAsText, 1),
            (W::CommentByAnother, 1),
            (W::CommentAsOwn, 2),
        ]
    );
    let (root, _) = run(&stage, both, &import, empty.top()).await?;
    let after = export(
        &stage,
        both,
        stage.world.b.id,
        &format!("/pages/{}", root.0),
    )
    .await?;
    let mut found = picture(&after, Some(root))?;
    // The block that no version knows had no id that could stay.
    let last = found.get_mut("Soup / Suppe").context("no soup")?["blocks"].as_array_mut();
    last.and_then(|blocks| blocks.last_mut())
        .context("no block")?["id"] = Value::Null;
    let bread = found.remove("Bread < Soup / Suppe").context("no bread")?;
    let theirs = expected
        .remove("Bread < Soup / Suppe")
        .context("no bread")?;
    assert_eq!(found, expected);
    for same in [
        "title", "icon", "names", "tags", "created", "edited", "files", "threads",
    ] {
        assert_eq!(bread[same], theirs[same], "{same}");
    }
    let blocks = bread["blocks"].as_array().context("no blocks")?;
    let [see, file] = &blocks[..] else {
        anyhow::bail!("{blocks:?}");
    };
    assert_eq!(
        see["content"]["text"][0]["text"],
        "See(a page that was not imported)"
    );
    assert!(!see.to_string().contains("page_id"), "{see}");
    assert_eq!(
        file["content"],
        json!({ "type": "file", "file_id": "file forgotten.pdf", "name": "forgotten.pdf" })
    );

    // Nobody has got access by it, nothing is published, and nobody was told anything.
    let b = [&*stage.world.b.id.0.to_string()];
    for (what, sql) in [
        (
            "links",
            "SELECT id::text FROM public_links WHERE workspace_id = $1::uuid",
        ),
        (
            "news",
            "SELECT id::text FROM notifications WHERE workspace_id = $1::uuid",
        ),
        (
            "authors",
            "SELECT id::text FROM comments WHERE workspace_id = $1::uuid AND author_id <>
               (SELECT id FROM users WHERE display_name = 'Both')",
        ),
    ] {
        assert_eq!(stage.test_db.texts(sql, &b).await?, [None; 0], "{what}");
    }
    let lists = "SELECT DISTINCT access_list_id::text FROM pages WHERE workspace_id = $1::uuid";
    let lists = stage.test_db.texts(lists, &b).await?;
    assert_eq!(lists, [Some(empty.list.0.to_string())]);
    let named = "SELECT count(*)::text FROM pages WHERE title = 'Imported from Zettel'";
    assert_eq!(stage.count(named).await?, 1);
    // The pages of the first workspace are as they were, and these are others.
    let twice = "SELECT id::text FROM pages GROUP BY id HAVING count(*) > 1";
    assert_eq!(
        stage
            .count("SELECT count(*)::text FROM pages WHERE title = 'Salt'")
            .await?,
        2
    );
    assert_eq!(stage.texts(twice).await?, [""; 0]);
    stage.end().await
}

/// The same rule as for every other program: a page that is there is left as it is, and only what is missing comes.
#[tokio::test]
async fn the_same_export_twice_makes_no_page_twice() -> Result<()> {
    let stage = Stage::new().await?;
    let both = &stage.world.both;
    Kitchen::create(&stage).await?;
    // All that they can open: the spaces are pages, and one page cannot be read.
    let (db, a) = (&stage.test_db, &stage.world.a);
    let tree = Tree::new(db, a);
    let broken = tree.page(stage.pages.team.top(), "Broken").await?;
    let bodies = Bodies::new(db, a).await?;
    bodies.damage(broken, &[]).await?;
    let zip = export(&stage, both, a.id, "").await?;
    let empty = Tree::new(db, &stage.world.b)
        .by(both)
        .private_space(both)
        .await?;

    let import = upload(&stage, both, zip.clone()).await?;
    let (first, done) = run(&stage, both, &import, empty.top()).await?;
    let ImportStatus::Done {
        outcome, report, ..
    } = &done.status
    else {
        anyhow::bail!("{done:?}");
    };
    assert_eq!(
        (outcome.failed, outcome.existing, outcome.skipped),
        (1, 0, 0)
    );
    assert_eq!(outcome.imported + 1, report.notes_in_export);
    let by_type: Vec<_> = report
        .by_type
        .iter()
        .map(|it| it.note_type.as_str())
        .collect();
    assert_eq!(by_type, ["page", "space"]);
    let listed = items(&stage, both, import.id).await?;
    let kitchen = listed.iter().find(|item| {
        matches!(&item.note, zettel_api::ImportedNote::Shown { title, .. } if title == "Kitchen")
    });
    let kitchen = kitchen.context("the space is no page")?;
    assert_eq!(kitchen.warnings[0].warning, ImportWarning::SpaceAsPage);
    assert_eq!(kitchen.note_type, "space");

    // One of them goes away, and comes back alone.
    let salt = "SELECT id::text FROM pages WHERE title = 'Salt' AND workspace_id = $1::uuid";
    let salt = db.texts(salt, &[&stage.world.b.id.0.to_string()]).await?;
    let salt = salt.into_iter().flatten().next().context("no salt")?;
    let there = Tree::new(db, &stage.world.b).by(both);
    there.trash(PageId(salt.parse()?)).await?;
    let import = upload(&stage, both, zip).await?;
    let ImportStatus::Ready {
        existing, report, ..
    } = &import.status
    else {
        anyhow::bail!("{import:?}");
    };
    assert_eq!(*existing, report.importable - 1);
    let (second, done) = run(&stage, both, &import, empty.top()).await?;
    assert_ne!(first, second);
    let ImportStatus::Done { outcome, .. } = &done.status else {
        anyhow::bail!("{done:?}");
    };
    assert_eq!((outcome.imported, outcome.failed), (1, 0));
    let items = items(&stage, both, import.id).await?;
    let made = items
        .iter()
        .filter(|it| matches!(it.state, ImportItemState::Imported { .. }));
    assert_eq!(made.count(), 1);
    // Its link leads to the page that was there.
    let links = "SELECT 1::text FROM page_link l JOIN pages s ON s.id = l.source_page_id
                   JOIN pages t ON t.id = l.target_page_id
                  WHERE s.title = 'Salt' AND s.trashed_at IS NULL AND t.title = 'Bread' AND l.workspace_id = $1::uuid";
    let links = db.texts(links, &[&stage.world.b.id.0.to_string()]).await?;
    assert_eq!(links.len(), 1);
    stage.end().await
}
