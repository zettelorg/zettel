//! Which model reads the pages of the server, and what becomes of the numbers of the one before.

use anyhow::{Context as _, Result};
use uuid::Uuid;
use zettel_api::{AiConnectionId, AiReach, ApiErrorCode, PageId, WorkspaceId};
use zettel_db::assistant::{NewKey, StoredConnection};
use zettel_db::meaning::{
    MayGo, NewMeaning, PageReader, PageReaders, ReadSpaces, Standing, ToSend, TriedModel,
};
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

/// Who reads, and then the earlier ones, by name.
fn names(readers: &PageReaders) -> Vec<&str> {
    let all = std::iter::once(&readers.now).chain(&readers.earlier);
    let name = |reader| match reader {
        &PageReader::BuiltIn => "built in",
        PageReader::Theirs(theirs) => theirs.tried.model.as_str(),
    };
    all.map(name).collect()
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
    assert_eq!(names(&db.page_readers().await?), ["built in"]);

    let home = connect(&db, &root, HOME).await?;
    let (one, two) = (tried("one", 768)?, tried("two", 1_024)?);
    let readers = db.choose_page_reader(&root, Some((&home, &one))).await?;
    assert_eq!(names(&readers), ["one", "built in"]);
    let PageReader::Theirs(theirs) = &readers.now else {
        anyhow::bail!("the built-in one");
    };
    assert_eq!(theirs.tried, one);
    assert_eq!(theirs.connection.origin, home.origin);

    let readers = db.choose_page_reader(&root, Some((&home, &two))).await?;
    assert_eq!(names(&readers), ["two", "one", "built in"]);
    // Each is there once.
    let readers = db.choose_page_reader(&root, Some((&home, &one))).await?;
    assert_eq!(names(&readers), ["one", "two", "built in"]);
    db.end_page_readers(&[&readers.now, &readers.earlier[1]])
        .await?;
    let readers = db.page_readers().await?;
    assert_eq!(names(&readers), ["one", "two"], "the one that reads stays");

    // Nobody has asked the one at home to answer once the text goes somewhere else, or nowhere.
    let cloud = connect(&db, &root, CLOUD).await?;
    let readers = db.choose_page_reader(&root, Some((&cloud, &two))).await?;
    assert_eq!(names(&readers), ["two"]);
    let readers = db.choose_page_reader(&root, None).await?;
    assert_eq!(names(&readers), ["built in"]);

    let lines = "SELECT concat_ws(' ', action, detail) FROM instance_audit_log
                  WHERE action LIKE 'meaning_%' ORDER BY id";
    let lines: Vec<_> = test_db.texts(lines, &[]).await?;
    let lines: Vec<String> = lines.into_iter().flatten().collect();
    assert_eq!(lines.len(), 5);
    assert_eq!(lines[0], format!("meaning_model_chosen one ({HOME})"));
    assert_eq!(lines[4], "meaning_model_built_in");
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
    assert_eq!(names(&db.page_readers().await?), ["one", "built in"]);
    let moved = Wish::at(CLOUD, AiReach::MadeByAdmins)?;
    db.change_ai_connection(&root, home.id, moved.with(NewKey::Keep))
        .await?;
    assert_eq!(names(&db.page_readers().await?), ["built in"]);

    // It was tried where the connection led before.
    let late = db.choose_page_reader(&root, Some((&home, &one))).await;
    assert_eq!(refused_as(late), Some(ApiErrorCode::NotFound));

    let now = db.ai_connection(&root, home.id).await?;
    db.choose_page_reader(&root, Some((&now, &one))).await?;
    db.delete_ai_connection(&root, home.id).await?;
    assert_eq!(names(&db.page_readers().await?), ["built in"]);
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
    for (workspace, made_by) in [(a.id, old), (a.id, new), (b.id, old)] {
        db.note_workspace_done(workspace, made_by).await?;
        db.note_workspace_done(workspace, made_by).await?;
    }
    assert_eq!(db.workspaces_done(&[old, new]).await?.len(), 3);
    assert_eq!(db.workspaces_done(&[new]).await?, [(a.id, new)]);

    assert!(!db.forget_other_page_readers(a.id, &[old, new]).await?);
    assert!(db.forget_other_page_readers(a.id, &[new]).await?);
    assert!(!db.forget_other_page_readers(a.id, &[new]).await?);
    assert_eq!(db.workspaces_done(&[old, new]).await?.len(), 2);
    assert!(db.forget_other_page_readers(b.id, &[new]).await?);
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

    // Before anything is sent somebody asks once more.
    let root = admin_of_the_server(&db, &world.instance_admin).await?;
    let home = connect(&db, &root, HOME).await?;
    let one = tried("one", 768)?;
    let of_page = |page| ToSend::OfPage(a.id, page);
    assert_eq!(
        db.may_go(one.series, ToSend::NoPage).await?,
        MayGo::NotThere
    );
    db.choose_page_reader(&root, Some((&home, &one))).await?;
    for (what, may_go) in [
        (ToSend::NoPage, MayGo::Yes),
        (of_page(read), MayGo::Yes),
        (of_page(unread), MayGo::NotThisPage),
        (of_page(PageId::generate()), MayGo::NotThisPage),
    ] {
        assert_eq!(db.may_go(one.series, what).await?, may_go, "{what:?}");
    }
    tree.trash(read).await?;
    assert_eq!(
        db.may_go(one.series, of_page(read)).await?,
        MayGo::NotThisPage
    );
    db.choose_page_reader(&root, None).await?;
    assert_eq!(
        db.may_go(one.series, ToSend::NoPage).await?,
        MayGo::NotThere
    );

    // Nobody owns it any more, so nobody can close it.
    let private = tree.private_space(&a.member).await?;
    AssistantWorld::open(&test_db, private.id).await?;
    assert_eq!(db.spaces_closed_to_ai(a.id).await?, [closed.id]);
    let left = "UPDATE spaces SET owner_id = NULL WHERE id = $1::uuid";
    test_db.run(left, &[&private.id.0.to_string()]).await?;
    assert_eq!(db.spaces_closed_to_ai(a.id).await?.len(), 2);
    test_db.close().await
}

/// Models that are chosen one after the other, while a server reads, is killed, and takes away what nobody needs. The simple
/// truth beside it: whoever had an answer in a workspace has one still, unless an admin turned to another address.
struct Chaos<'a> {
    test_db: &'a TestDb,
    db: &'a Db,
    root: &'a InstanceAdmin,
    /// The first two are at one address.
    models: [(StoredConnection, TriedModel); 3],
    /// Each workspace with its pages.
    library: [(WorkspaceId, Vec<PageId>); 2],
    standing: Standing,
    readers: PageReaders,
    /// Whether somebody who searches there has an answer of a model that knows every page.
    has_answer: [bool; 2],
    /// So many pages of each the one that reads has got through since it was chosen. It need not do that twice.
    got_through: [usize; 2],
}

fn built_in() -> MadeBy {
    MadeBy::model(Size::BUILT_IN, &["of the server"])
}

fn mark_of(reader: &PageReader) -> MadeBy {
    match reader {
        PageReader::BuiltIn => built_in(),
        PageReader::Theirs(model) => model.tried.made_by(),
    }
}

async fn standing(db: &Db, readers: &PageReaders) -> Result<Standing> {
    let earlier: Vec<MadeBy> = readers.earlier.iter().map(mark_of).collect();
    let now = mark_of(&readers.now);
    let done = db.workspaces_done(&[&earlier[..], &[now]].concat()).await?;
    Ok(Standing::new(now, earlier, done))
}

impl Chaos<'_> {
    /// As a server does that starts, or that hears of another choice.
    async fn begin_again(&mut self) -> Result<()> {
        self.readers = self.db.page_readers().await?;
        self.standing = standing(self.db, &self.readers).await?;
        Ok(())
    }

    async fn choose(&mut self, which: Option<usize>) -> Result<()> {
        let was = mark_of(&self.readers.now);
        let chosen = which.map(|which| &self.models[which]);
        let origin = |reader: &PageReader| match reader {
            PageReader::BuiltIn => None,
            PageReader::Theirs(model) => Some(model.connection.origin.clone()),
        };
        let before = origin(&self.readers.now);
        let chosen = chosen.map(|(connection, tried)| (connection, tried));
        self.db.choose_page_reader(self.root, chosen).await?;
        self.begin_again().await?;
        let after = origin(&self.readers.now);
        if mark_of(&self.readers.now) != was {
            self.got_through = [0; 2];
        }
        let goes_on = before.is_none() || before == after;
        if !goes_on && mark_of(&self.readers.now) != was {
            // Some may have one still, of the model of the server.
            for (at, (workspace, _)) in self.library.iter().enumerate() {
                self.has_answer[at] &= self.answers(*workspace);
            }
        }
        Ok(())
    }

    fn answers(&self, workspace: WorkspaceId) -> bool {
        let answering = self.standing.answering(workspace);
        self.standing.is_done(workspace) || answering != self.standing.now()
    }

    /// The one that reads gets through so many pages of a workspace, and perhaps through all.
    async fn read(&mut self, at: usize, pages: usize) -> Result<()> {
        let now = self.standing.now();
        let (workspace, all) = &self.library[at];
        for page in all.iter().take(pages) {
            store(self.db, *workspace, *page, now).await?;
        }
        if pages >= all.len() {
            self.db.note_workspace_done(*workspace, now).await?;
            self.standing.finish(*workspace);
            self.has_answer[at] = true;
        }
        self.got_through[at] = self.got_through[at].max(pages.min(all.len()));
        Ok(())
    }

    /// Takes away what nobody needs there, or a part of it.
    async fn tidy(&self, at: usize) -> Result<()> {
        let (workspace, _) = &self.library[at];
        let kept = self.standing.kept_in(*workspace);
        self.db.forget_other_page_readers(*workspace, &kept).await?;
        Ok(())
    }

    async fn end_the_others(&mut self) -> Result<()> {
        let all: Vec<WorkspaceId> = self
            .library
            .iter()
            .map(|(workspace, _)| *workspace)
            .collect();
        let of_no_use = self.standing.of_no_use(&all);
        let earlier = self.readers.earlier.iter();
        let ended: Vec<_> = earlier
            .filter(|it| of_no_use.contains(&mark_of(it)))
            .collect();
        self.db.end_page_readers(&ended).await?;
        self.begin_again().await
    }

    /// Whoever answers as one that is done knows every page.
    async fn check(&self, steps: &[String]) -> Result<()> {
        for (at, (workspace, pages)) in self.library.iter().enumerate() {
            assert!(
                self.answers(*workspace) || !self.has_answer[at],
                "{at} has no answer: {steps:?}"
            );
            let now = self.standing.now();
            let known = self
                .db
                .text_meanings(*workspace, pages, now, 1 << 20)
                .await?;
            assert!(
                known.pages.len() >= self.got_through[at],
                "{at} has to be read twice: {steps:?}"
            );
            if self.answers(*workspace) {
                let of = self.standing.answering(*workspace);
                let known = self
                    .db
                    .text_meanings(*workspace, pages, of, 1 << 20)
                    .await?;
                assert_eq!(
                    known.pages.len(),
                    pages.len(),
                    "{at} lacks pages: {steps:?}"
                );
            }
        }
        Ok(())
    }

    async fn start_over(&mut self) -> Result<()> {
        for table in ["meaning_models", "meaning_done", "page_meaning"] {
            let empty = match table {
                "meaning_models" => "DELETE FROM meaning_models",
                "meaning_done" => "DELETE FROM meaning_done",
                _ => "DELETE FROM page_meaning",
            };
            self.test_db.run(empty, &[]).await?;
        }
        (self.has_answer, self.got_through) = ([false; 2], [0; 2]);
        self.begin_again().await
    }
}

#[tokio::test]
async fn whatever_an_admin_chooses_nobody_loses_an_answer_and_nothing_stays_for_ever() -> Result<()>
{
    let (test_db, world, db) = world().await?;
    let root = admin_of_the_server(&db, &world.instance_admin).await?;
    let (home, cloud) = (
        connect(&db, &root, HOME).await?,
        connect(&db, &root, CLOUD).await?,
    );
    let mut library = Vec::new();
    for workspace in [&world.a, &world.b] {
        let tree = Tree::new(&test_db, workspace);
        let space = tree.team_space("Garden").await?;
        let pages = [
            tree.page(space.top(), "Compost").await?,
            tree.page(space.top(), "Beans").await?,
        ];
        library.push((workspace.id, pages.to_vec()));
    }
    let models = [
        (home.clone(), tried("one", 768)?),
        (home, tried("two", 1_024)?),
        (cloud, tried("three", 768)?),
    ];
    let readers = db.page_readers().await?;
    let mut chaos = Chaos {
        test_db: &test_db,
        db: &db,
        root: &root,
        models,
        standing: standing(&db, &readers).await?,
        readers,
        library: library
            .try_into()
            .map_err(|_more| anyhow::anyhow!("two workspaces"))?,
        has_answer: [false; 2],
        got_through: [0; 2],
    };
    let mut number = 0x2545_f491_4f6c_dd1d_u64;
    let mut some = |of: u64| {
        number ^= number << 13;
        number ^= number >> 7;
        number ^= number << 17;
        usize::try_from((number >> 32) % of).unwrap()
    };
    for _ in 0..25 {
        chaos.start_over().await?;
        let mut steps = Vec::new();
        for _ in 0..30 {
            let (what, at, more) = (some(12), some(2), some(4));
            steps.push(format!("{what} {at} {more}"));
            match what {
                0..=2 => chaos.choose(Some(more.min(1))).await?,
                3 => chaos.choose([None, Some(2)][at]).await?,
                4..=7 => chaos.read(at, more).await?,
                8 | 9 => chaos.tidy(at).await?,
                10 => chaos.end_the_others().await?,
                _ => chaos.begin_again().await?,
            }
            chaos.check(&steps).await?;
        }
        // Once everything is read, one model is left, and its numbers alone.
        for at in 0..2 {
            chaos.read(at, 2).await?;
            chaos.tidy(at).await?;
        }
        chaos.end_the_others().await?;
        assert!(chaos.readers.earlier.is_empty(), "{steps:?}");
        assert_eq!(rows(&test_db).await?.as_deref(), Some("4"), "{steps:?}");
    }
    test_db.close().await
}
