//! Models that are chosen one after the other, while a server reads, is killed, and takes away what nobody needs: with what the
//! server itself does for that ([`set_up`], [`tidy`]), and nobody who reads but the test. At some starts the model that comes
//! with the server cannot be opened.
//!
//! The simple truth beside it: whoever had an answer in a workspace has one still, unless an admin turned to another address.

use std::sync::Arc;

use anyhow::{Context as _, Result};
use uuid::Uuid;
use zettel_api::{AiConnectionId, AiReach, PageId, WorkspaceId};
use zettel_db::InstanceAdmin;
use zettel_db::assistant::{NewKey, StoredConnection, WantedConnection};
use zettel_db::meaning::{NewMeaning, ReadSpaces, TriedModel};
use zettel_embed_mock::MockModel;
use zettel_meaning::{MadeBy, PagePassages, Passages, Size};
use zettel_test_support::fixtures::{AssistantWorld, Tree};

use super::super::chosen_tests::root;
use super::super::tests::Stage;
use super::*;

const HOME: &str = "http://192.168.1.20:11434";
const CLOUD: &str = "https://api.example.org";

struct Chaos<'a> {
    stage: &'a Stage,
    root: &'a InstanceAdmin,
    shared: Shared,
    built_in: BuiltIn,
    found: Found,
    /// The first two are at one address.
    models: [(StoredConnection, TriedModel); 3],
    /// Each workspace with its pages.
    library: [(WorkspaceId, Vec<PageId>); 2],
    /// Whether somebody who searches there has an answer of a model that knows every page.
    has_answer: [bool; 2],
    /// So many pages of each the one that reads has got through since it was chosen. It need not do that twice.
    got_through: [usize; 2],
}

fn tried(name: &str, numbers: usize) -> TriedModel {
    TriedModel {
        model: name.to_owned().try_into().unwrap(),
        series: Uuid::now_v7(),
        size: Size::new(numbers).unwrap(),
        sends_size: false,
        before_question: String::new(),
        before_page: String::new(),
        longest: None,
        least: 0.5,
        sample: vec![1, 2, 3],
        english_alone: false,
    }
}

async fn connect(stage: &Stage, root: &InstanceAdmin, origin: &str) -> Result<StoredConnection> {
    let id = AiConnectionId::generate();
    let address = |raw: String| raw.try_into().unwrap();
    let wanted = WantedConnection {
        name: &format!("At {}", origin.len()).try_into()?,
        provider: zettel_api::AiProvider::Compatible,
        address: &address(format!("{origin}/v1")),
        origin: &address(origin.to_owned()),
        key: NewKey::None,
        models: &[],
        reach: &AiReach::MadeByAdmins,
        person_daily_tokens: 1,
        workspace_daily_tokens: 1,
    };
    stage.db.add_ai_connection(root, id, wanted).await?;
    Ok(stage.db.ai_connection(root, id).await?)
}

impl Chaos<'_> {
    /// `None`: the one of the server reads, and could not be opened at this start.
    fn now(&self) -> Option<MadeBy> {
        self.shared.readers.now().map(|it| it.made_by())
    }

    fn is_away(&self) -> bool {
        matches!(self.shared.sources.built_in, ModelSource::Nowhere)
    }

    /// Whether the model of the server has read all of this workspace, and may answer there when it can be opened again.
    async fn is_done_by_the_server(&self, at: usize) -> Result<bool> {
        let own = [MockModel::new().made_by()];
        let done = self.stage.db.workspaces_done(&own).await?;
        Ok(done.iter().any(|(it, _)| *it == self.library[at].0))
    }

    /// As a server does that starts, or that hears of another choice.
    async fn set_up(&mut self) -> Result<()> {
        self.found = set_up(&self.shared, &mut self.built_in).await?;
        Ok(())
    }

    /// As one that was killed: it knows nothing but what is stored.
    async fn start_anew(&mut self, built_in: ModelSource) -> Result<()> {
        self.shared = self.stage.shared(built_in);
        self.built_in = None;
        self.set_up().await
    }

    async fn choose(&mut self, which: Option<usize>) -> Result<()> {
        let origin = |reader: &PageReader| match reader {
            PageReader::BuiltIn => None,
            PageReader::Theirs(model) => Some(model.connection.origin.clone()),
        };
        let (was, before) = (self.now(), origin(&self.found.now));
        let chosen = which.map(|which| &self.models[which]);
        let chosen = chosen.map(|(connection, tried)| (connection, tried));
        self.stage.db.choose_page_reader(self.root, chosen).await?;
        self.set_up().await?;
        if self.now() == was {
            return Ok(());
        }
        self.got_through = [0; 2];
        if before.is_some() && before != origin(&self.found.now) {
            // Some may have one still, of the model of the server.
            for (at, (workspace, _)) in self.library.iter().enumerate() {
                let waits = self.is_away() && self.is_done_by_the_server(at).await?;
                self.has_answer[at] &= self.answers(*workspace).is_some() || waits;
            }
        }
        Ok(())
    }

    /// Who answers there, if that one knows every page.
    fn answers(&self, workspace: WorkspaceId) -> Option<MadeBy> {
        let answering = self.shared.readers.answering(workspace).ok()?;
        let is_done = self.shared.readers.is_done(workspace);
        (is_done || answering.is_before).then(|| answering.reader.made_by())
    }

    /// The one that reads gets through so many pages of a workspace, and perhaps through all.
    async fn read(&mut self, at: usize, pages: usize) -> Result<()> {
        let Some(made_by) = self.now() else {
            return Ok(());
        };
        let db = &self.stage.db;
        let (workspace, all) = &self.library[at];
        let passages = &PagePassages {
            text: Passages::none(made_by),
            comments: Passages::none(made_by),
        };
        for page in all.iter().take(pages) {
            let read = db.page_to_read(*workspace, *page, (made_by, ReadSpaces::All));
            let version = read.await?.context("no such page")?.version;
            let new = NewMeaning {
                version,
                made_by,
                passages,
            };
            db.store_meaning(*workspace, *page, new).await?;
        }
        if pages >= all.len() {
            db.note_workspace_done(*workspace, made_by).await?;
            self.shared.readers.finish(*workspace);
            self.has_answer[at] = true;
        }
        self.got_through[at] = self.got_through[at].max(pages.min(all.len()));
        Ok(())
    }

    async fn known(&self, at: usize, by: MadeBy) -> Result<usize> {
        let (workspace, pages) = &self.library[at];
        let known = self.stage.db.text_meanings(*workspace, pages, by, 1 << 20);
        Ok(known.await?.pages.len())
    }

    async fn check(&self, steps: &[String]) -> Result<()> {
        for (at, (workspace, pages)) in self.library.iter().enumerate() {
            let answers = self.answers(*workspace);
            if answers.is_none() && self.has_answer[at] {
                // It is that of the model of the server, which answers again once it can be opened.
                assert!(self.is_away(), "{at} has no answer: {steps:?}");
                assert!(self.is_done_by_the_server(at).await?, "{at}: {steps:?}");
                let known = self.known(at, MockModel::new().made_by()).await?;
                assert_eq!(known, pages.len(), "{at} has lost its answer: {steps:?}");
            }
            if let Some(now) = self.now() {
                let is_kept = self.known(at, now).await? >= self.got_through[at];
                assert!(is_kept, "{at} has to be read twice: {steps:?}");
            }
            if let Some(answers) = answers {
                let known = self.known(at, answers).await?;
                assert_eq!(known, pages.len(), "{at} lacks pages: {steps:?}");
            }
        }
        Ok(())
    }

    async fn start_over(&mut self) -> Result<()> {
        for empty in [
            "DELETE FROM meaning_models",
            "DELETE FROM meaning_done",
            "DELETE FROM page_meaning",
        ] {
            self.stage.test_db.run(empty, &[]).await?;
        }
        (self.has_answer, self.got_through) = ([false; 2], [0; 2]);
        self.start_anew(mock()).await
    }
}

fn mock() -> ModelSource {
    ModelSource::Ready(Arc::new(MockModel::new()))
}

async fn with_two_workspaces<'a>(stage: &'a Stage, root: &'a InstanceAdmin) -> Result<Chaos<'a>> {
    // Only what the test makes, and so much of it that the order of things counts.
    stage.test_db.run("DELETE FROM pages", &[]).await?;
    let home = connect(stage, root, HOME).await?;
    let cloud = connect(stage, root, CLOUD).await?;
    let mut library = Vec::new();
    for workspace in [&stage.world.a, &stage.world.b] {
        let tree = Tree::new(&stage.test_db, workspace);
        let space = tree.team_space("Allotment").await?;
        AssistantWorld::open(&stage.test_db, space.id).await?;
        let pages = [
            tree.page(space.top(), "Compost").await?,
            tree.page(space.top(), "Beans").await?,
        ];
        library.push((workspace.id, pages.to_vec()));
    }
    let shared = stage.shared(mock());
    let mut built_in = None;
    let found = set_up(&shared, &mut built_in).await?;
    Ok(Chaos {
        stage,
        root,
        shared,
        built_in,
        found,
        models: [
            (home.clone(), tried("one", 768)),
            (home, tried("two", 1_024)),
            // As many numbers as the model of the server gives.
            (cloud, tried("three", 384)),
        ],
        library: library
            .try_into()
            .map_err(|_more| anyhow::anyhow!("two workspaces"))?,
        has_answer: [false; 2],
        got_through: [0; 2],
    })
}

/// Its file can be on a disk that came late. Another model is reading, and the one of the server is needed until that is done: at
/// the next start it answers at once, and has read no page again.
#[tokio::test]
async fn what_the_model_of_the_server_has_made_waits_for_a_start_at_which_it_can_be_opened()
-> Result<()> {
    let stage = Stage::new().await?;
    let root = root(&stage).await?;
    let mut chaos = with_two_workspaces(&stage, &root).await?;
    let own = MockModel::new().made_by();
    chaos.read(0, 2).await?;
    chaos.read(1, 2).await?;
    chaos.choose(Some(0)).await?;
    chaos.read(0, 2).await?;
    chaos.read(1, 1).await?;

    chaos.start_anew(ModelSource::Nowhere).await?;
    tidy(&chaos.shared, &chaos.found).await?;
    let second = chaos.library[1].0;
    assert_eq!(chaos.answers(second), None, "it answers without its model");
    assert_eq!(chaos.known(1, own).await?, 2);
    // In the first workspace the other one is done, and so it is over there.
    assert_eq!(chaos.known(0, own).await?, 0);

    chaos.start_anew(mock()).await?;
    assert_eq!(chaos.answers(second), Some(own));
    assert_eq!(chaos.known(1, own).await?, 2);

    // Without it once more, and the other one gets done: nothing waits for ever.
    chaos.start_anew(ModelSource::Nowhere).await?;
    chaos.read(1, 2).await?;
    tidy(&chaos.shared, &chaos.found).await?;
    chaos.set_up().await?;
    assert_eq!(chaos.known(1, own).await?, 0);
    assert!(chaos.found.earlier.is_empty());
    drop(chaos);
    stage.test_db.close().await
}

#[tokio::test]
async fn whatever_an_admin_chooses_nobody_loses_an_answer_and_nothing_stays_for_ever() -> Result<()>
{
    let stage = Stage::new().await?;
    let root = root(&stage).await?;
    let mut chaos = with_two_workspaces(&stage, &root).await?;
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
            let (what, at, more) = (some(13), some(2), some(4));
            steps.push(format!("{what} {at} {more}"));
            match what {
                0..=2 => chaos.choose(Some(more.min(1))).await?,
                3 => chaos.choose([None, Some(2)][at]).await?,
                4..=7 => chaos.read(at, more).await?,
                8 | 9 => tidy(&chaos.shared, &chaos.found).await?,
                10 => chaos.set_up().await?,
                11 => chaos.start_anew(mock()).await?,
                _ => chaos.start_anew(ModelSource::Nowhere).await?,
            }
            chaos.check(&steps).await?;
        }
        // Once everything is read, one model is left, and its numbers alone: also where the one of the server cannot be opened.
        if chaos.now().is_none() {
            chaos.start_anew(mock()).await?;
        }
        for at in 0..2 {
            chaos.read(at, 2).await?;
        }
        tidy(&chaos.shared, &chaos.found).await?;
        chaos.set_up().await?;
        assert!(chaos.found.earlier.is_empty(), "{steps:?}");
        let rows = "SELECT count(*)::text FROM page_meaning";
        let rows = stage.test_db.texts(rows, &[]).await?;
        assert_eq!(rows, [Some("4".to_owned())], "{steps:?}");
    }
    drop(chaos);
    stage.test_db.close().await
}
