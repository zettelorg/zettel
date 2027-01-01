//! Which model reads the pages of the server, and what becomes of the numbers of the one before.

use anyhow::{Context as _, Result};
use uuid::Uuid;
use zettel_api::{AiConnectionId, AiReach, ApiErrorCode, PageId, WorkspaceId};
use zettel_db::assistant::{NewKey, StoredConnection};
use zettel_db::meaning::{NewMeaning, PageReader, PageReaders, ReadSpaces, TriedModel};
use zettel_db::{Db, InstanceAdmin};
use zettel_meaning::{MadeBy, PagePassages, Passages, Size};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{AssistantWorld, Tree};

use super::{CLOUD, HOME, Wish, admin_of_the_server, model};
use crate::support::{refused_as, world};

fn tried(name: &str, numbers: usize) -> Result<TriedModel> {
    Ok(TriedModel {
        model: model(name)?,
        series: Uuid::now_v7(),
        size: Size::new(numbers).context("no such size")?,
        sends_size: false,
        before_question: "query: ".to_owned(),
        before_page: String::new(),
        longest: Some(1_800),
        least: 0.5,
        sample: vec![1, 2, 3],
        english_alone: true,
    })
}

async fn connect(db: &Db, root: &InstanceAdmin, origin: &str) -> Result<StoredConnection> {
    let id = AiConnectionId::generate();
    let mut wish = Wish::at(origin, AiReach::MadeByAdmins)?;
    wish.name = format!("At {id:?}")
        .chars()
        .take(40)
        .collect::<String>()
        .try_into()?;
    db.add_ai_connection(root, id, wish.with(NewKey::None))
        .await?;
    Ok(db.ai_connection(root, id).await?)
}

/// Who reads now and who did before, by name.
fn names(readers: &PageReaders) -> (String, Option<String>) {
    let name = |reader: &PageReader| match reader {
        PageReader::BuiltIn => "built in".to_owned(),
        PageReader::Theirs(theirs) => theirs.tried.model.as_str().to_owned(),
    };
    (name(&readers.now), readers.before.as_ref().map(name))
}

fn said(now: &str, before: Option<&str>) -> (String, Option<String>) {
    (now.to_owned(), before.map(str::to_owned))
}

/// As if a model had read a page in which there is nothing.
async fn store(db: &Db, workspace: WorkspaceId, page: PageId, made_by: MadeBy) -> Result<()> {
    let passages = PagePassages {
        text: Passages::none(made_by),
        comments: Passages::none(made_by),
    };
    let reader = (made_by, ReadSpaces::All);
    let read = db.page_to_read(workspace, page, reader).await?;
    let new = NewMeaning {
        version: read.context("no such page")?.version,
        made_by,
        passages: &passages,
    };
    assert!(db.store_meaning(workspace, page, new).await?);
    Ok(())
}

async fn rows(test_db: &TestDb) -> Result<Option<String>> {
    let count = test_db.texts("SELECT count(*)::text FROM page_meaning", &[]);
    Ok(count.await?.into_iter().next().flatten())
}

#[tokio::test]
async fn the_one_before_goes_on_only_where_its_text_may_go_still() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let root = admin_of_the_server(&db, &world.instance_admin).await?;
    assert_eq!(names(&db.page_readers().await?), said("built in", None));

    let home = connect(&db, &root, HOME).await?;
    let (one, two) = (tried("one", 768)?, tried("two", 1_024)?);
    let readers = db.choose_page_reader(&root, Some((&home, &one))).await?;
    assert_eq!(names(&readers), said("one", Some("built in")));
    let PageReader::Theirs(theirs) = &readers.now else {
        anyhow::bail!("the built-in one");
    };
    assert_eq!(theirs.tried, one);
    assert_eq!(theirs.connection.origin, home.origin);

    // A third one before the second was done: what answers is still the first.
    let readers = db.choose_page_reader(&root, Some((&home, &two))).await?;
    assert_eq!(names(&readers), said("two", Some("built in")));
    db.end_page_reader_before().await?;
    let readers = db.choose_page_reader(&root, Some((&home, &one))).await?;
    assert_eq!(names(&readers), said("one", Some("two")));
    // The same one once more changes nothing.
    let readers = db.choose_page_reader(&root, Some((&home, &one))).await?;
    assert_eq!(names(&readers), said("one", Some("two")));

    // Nobody has asked the one at home to answer once the text goes somewhere else, or nowhere.
    let cloud = connect(&db, &root, CLOUD).await?;
    let readers = db.choose_page_reader(&root, Some((&cloud, &two))).await?;
    assert_eq!(names(&readers), said("two", None));
    let readers = db.choose_page_reader(&root, None).await?;
    assert_eq!(names(&readers), said("built in", None));

    let lines = "SELECT concat_ws(' ', action, detail) FROM instance_audit_log
                  WHERE action LIKE 'meaning_%' ORDER BY id";
    let lines: Vec<_> = test_db.texts(lines, &[]).await?;
    let lines: Vec<String> = lines.into_iter().flatten().collect();
    assert_eq!(lines.len(), 6);
    assert_eq!(lines[0], format!("meaning_model_chosen one ({HOME})"));
    assert_eq!(lines[5], "meaning_model_built_in");
    test_db.close().await
}

#[tokio::test]
async fn a_connection_that_leads_somewhere_else_gets_no_pages() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let root = admin_of_the_server(&db, &world.instance_admin).await?;
    let home = connect(&db, &root, HOME).await?;
    let one = tried("one", 768)?;
    db.choose_page_reader(&root, Some((&home, &one))).await?;

    // Another path of the same server is the same place.
    let mut wish = Wish::at(HOME, AiReach::MadeByAdmins)?;
    wish.address = super::address(&format!("{HOME}/other"))?;
    db.change_ai_connection(&root, home.id, wish.with(NewKey::Keep))
        .await?;
    assert_eq!(
        names(&db.page_readers().await?),
        said("one", Some("built in"))
    );
    let moved = Wish::at(CLOUD, AiReach::MadeByAdmins)?;
    db.change_ai_connection(&root, home.id, moved.with(NewKey::Keep))
        .await?;
    assert_eq!(names(&db.page_readers().await?), said("built in", None));

    // It was tried where the connection led before.
    let late = db.choose_page_reader(&root, Some((&home, &one))).await;
    assert_eq!(refused_as(late), Some(ApiErrorCode::NotFound));

    let now = db.ai_connection(&root, home.id).await?;
    db.choose_page_reader(&root, Some((&now, &one))).await?;
    db.delete_ai_connection(&root, home.id).await?;
    assert_eq!(names(&db.page_readers().await?), said("built in", None));
    let late = db.choose_page_reader(&root, Some((&now, &one))).await;
    assert_eq!(refused_as(late), Some(ApiErrorCode::NotFound));

    // Nor does somebody choose who is no admin by now.
    let demoted = "UPDATE users SET instance_role = 'user' WHERE id = $1::uuid";
    let id = world.instance_admin.id.0.to_string();
    test_db.run(demoted, &[&id]).await?;
    let refused = db.choose_page_reader(&root, None).await;
    assert_eq!(refused_as(refused), Some(ApiErrorCode::Forbidden));
    test_db.close().await
}

#[tokio::test]
async fn a_page_has_the_numbers_of_two_models_until_one_has_read_everything() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let (a, b) = (&world.a, &world.b);
    let mut pages = Vec::new();
    for workspace in [a, b] {
        let tree = Tree::new(&test_db, workspace);
        let space = tree.team_space("Garden").await?;
        pages.push(tree.page(space.top(), "Compost").await?);
    }
    let old = MadeBy::model(Size::BUILT_IN, &["old"]);
    let new = tried("new", 768)?.made_by();
    for made_by in [old, new] {
        store(&db, a.id, pages[0], made_by).await?;
    }
    store(&db, b.id, pages[1], old).await?;
    assert_eq!(rows(&test_db).await?.as_deref(), Some("3"));
    for made_by in [old, new] {
        let found = db
            .text_meanings(a.id, &pages[..1], made_by, 1 << 20)
            .await?;
        assert!(found.pages[0].1.read(made_by)?.is_some());
    }
    assert_eq!(db.workspaces_read_by(new).await?, [a.id]);
    assert_eq!(db.workspaces_read_by(old).await?.len(), 2);

    db.forget_page_reader(a.id, old).await?;
    assert_eq!(db.workspaces_read_by(old).await?, [b.id]);
    assert_eq!(db.workspaces_read_by(new).await?, [a.id]);
    assert!(!db.forget_other_page_readers(&[old, new]).await?);
    assert!(db.forget_other_page_readers(&[new]).await?);
    assert!(!db.forget_other_page_readers(&[new]).await?);
    assert_eq!(rows(&test_db).await?.as_deref(), Some("1"));
    test_db.close().await
}

#[tokio::test]
async fn a_space_that_is_closed_to_the_assistant_is_read_by_the_built_in_model_alone() -> Result<()>
{
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let tree = Tree::new(&test_db, a);
    let (open, closed) = (
        tree.team_space("Open").await?,
        tree.team_space("Closed").await?,
    );
    AssistantWorld::open(&test_db, open.id).await?;
    let read = tree.page(open.top(), "Compost").await?;
    let unread = tree.page(closed.top(), "Salaries").await?;
    let made_by = tried("one", 768)?.made_by();

    let all = db
        .pages_without_meaning(a.id, (made_by, ReadSpaces::All), 100)
        .await?;
    assert_eq!(all.len(), 2);
    let theirs = (made_by, ReadSpaces::OpenToAi);
    assert_eq!(db.pages_without_meaning(a.id, theirs, 100).await?, [read]);
    assert!(db.page_to_read(a.id, read, theirs).await?.is_some());
    assert!(db.page_to_read(a.id, unread, theirs).await?.is_none());
    let all = (made_by, ReadSpaces::All);
    assert!(db.page_to_read(a.id, unread, all).await?.is_some());
    assert_eq!(db.spaces_closed_to_ai(a.id).await?, [closed.id]);

    store(&db, a.id, read, made_by).await?;
    assert_eq!(db.pages_with_meaning(theirs).await?, (1, 1));
    assert_eq!(db.pages_with_meaning(all).await?, (1, 2));

    // Nobody owns it any more, so nobody can close it.
    let private = tree.private_space(&a.member).await?;
    AssistantWorld::open(&test_db, private.id).await?;
    assert_eq!(db.spaces_closed_to_ai(a.id).await?, [closed.id]);
    let left = "UPDATE spaces SET owner_id = NULL WHERE id = $1::uuid";
    test_db.run(left, &[&private.id.0.to_string()]).await?;
    assert_eq!(db.spaces_closed_to_ai(a.id).await?.len(), 2);
    test_db.close().await
}
