//! Another model is chosen while people search, on a real database and with a model over the network.

use std::sync::Arc;

use anyhow::{Context as _, Result};
use zettel_ai_mock::{MEANING, Misbehaviour, MockModels, NUMBERS};
use zettel_api::{AiConnectionId, AiModelName, AiReach, UserId};
use zettel_db::assistant::{NewKey, StoredConnection, WantedConnection};
use zettel_db::{ClientInfo, InstanceAdmin, SecretHash, SessionSecret};
use zettel_embed_mock::MockModel;
use zettel_meaning::Size;
use zettel_test_support::fixtures::{AssistantWorld, PageWorld};
use zettel_test_support::until;

use super::remote::tests::connection;
use super::tests::Stage;
use super::trial::{Fit, Trial, Unfit, Wish};
use super::{Meaning, ModelSource, Stuck};

fn wish(name: &str) -> Wish {
    Wish {
        model: AiModelName::try_from(name.to_owned()).unwrap(),
        size: None,
        before_question: None,
        before_page: None,
    }
}

/// What came of trying a model.
async fn tried(
    meaning: &Meaning,
    connection: &StoredConnection,
    wish: Wish,
) -> Result<Result<Fit, Unfit>> {
    meaning.try_model(connection.clone(), wish);
    assert!(matches!(meaning.trial(), Trial::Running(_)));
    until("the model was tried", async || {
        Ok(matches!(meaning.trial(), Trial::Done(_)))
    })
    .await?;
    match meaning.trial() {
        Trial::Done(outcome) => Ok(outcome.result.clone()),
        Trial::Never | Trial::Running(_) => anyhow::bail!("nothing came of it"),
    }
}

struct Home {
    stage: Stage,
    provider: MockModels,
    connection: StoredConnection,
    root: InstanceAdmin,
}

impl Home {
    async fn new() -> Result<Self> {
        let stage = Stage::new().await?;
        let provider = MockModels::start_without_a_key().await?;
        let secret = SessionSecret::parse(&stage.world.instance_admin.session_token);
        let secret = SecretHash::of(&secret.context("not a secret")?);
        let root = stage
            .db
            .principal_by_session(&secret, ClientInfo::default());
        let root = root.await?.and_then(|it| it.instance_admin());
        let root = root.context("no admin of the server")?;
        let wanted = self::connection(&provider);
        let id = AiConnectionId::generate();
        let wanted = WantedConnection {
            name: &wanted.name,
            provider: wanted.provider,
            address: &wanted.address,
            origin: &wanted.origin,
            key: NewKey::None,
            models: &[],
            reach: &AiReach::MadeByAdmins,
            person_daily_tokens: 1,
            workspace_daily_tokens: 1,
        };
        stage.db.add_ai_connection(&root, id, wanted).await?;
        let connection = stage.db.ai_connection(&root, id).await?;
        AssistantWorld::open(&stage.test_db, stage.pages.team.id).await?;
        Ok(Self {
            stage,
            provider,
            connection,
            root,
        })
    }

    fn built_in() -> ModelSource {
        ModelSource::Ready(Arc::new(MockModel::new()))
    }

    async fn choose(&self, meaning: &Meaning) -> Result<()> {
        let fit = tried(meaning, &self.connection, wish(MEANING)).await?;
        fit.context("it is of no use")?;
        let chosen = meaning.choose_tried(&self.root).await?;
        chosen.context("nothing was tried")?;
        Ok(())
    }

    /// How many pages each model has read, the one with the most first.
    async fn read(&self) -> Result<Vec<String>> {
        let counts =
            "SELECT count(*)::text FROM page_meaning GROUP BY made_by ORDER BY count(*) DESC";
        let counts = self.stage.test_db.texts(counts, &[]).await?;
        Ok(counts.into_iter().flatten().collect())
    }

    /// The live pages of a workspace that the assistant may read.
    async fn open_pages(&self) -> Result<String> {
        let open = "SELECT count(*)::text FROM pages p JOIN spaces s ON s.id = p.space_id
                     WHERE p.trashed_at IS NULL AND s.assistant = 'open'";
        let open = self.stage.test_db.texts(open, &[]).await?;
        open.into_iter().flatten().next().context("no count")
    }

    /// Whether the model of somebody else answers now.
    async fn is_taken_over(&self, meaning: &Meaning) -> Result<bool> {
        let workspace = self.stage.world.a.id;
        let asked = meaning.query(UserId::generate(), workspace, "boiler".to_owned());
        Ok(asked
            .await
            .is_ok_and(|it| it.made_by.size().numbers() == NUMBERS))
    }
}

#[tokio::test]
async fn the_model_before_answers_until_the_new_one_has_read_everything() -> Result<()> {
    let home = Home::new().await?;
    let (stage, a) = (&home.stage, home.stage.world.a.id);
    // Two workspaces, and the second one has no open space.
    PageWorld::create(&stage.test_db, &stage.world.b).await?;
    let model = Arc::new(MockModel::new());
    let meaning = stage.started(&model).await?;
    let all = home.read().await?;
    home.provider.hold();
    meaning.try_model(home.connection.clone(), wish(MEANING));
    until(
        "the trial has begun",
        async || Ok(home.provider.held() == 1),
    )
    .await?;
    home.provider.let_go_of_all();
    home.choose(&meaning).await?;
    // Nothing of a page was sent for the trial.
    let sent = home.provider.got();
    let has = |text: &str| sent.iter().any(|got| got.body.to_string().contains(text));
    assert!(has("The boiler in the cellar"));

    until("the new one answers", async || {
        home.is_taken_over(&meaning).await
    })
    .await?;
    until("only the new one is left", async || {
        Ok(home.read().await? == [home.open_pages().await?])
    })
    .await?;
    assert_ne!(home.read().await?, all, "two spaces are closed to it");
    let text = home
        .provider
        .got()
        .iter()
        .map(|got| got.body.to_string())
        .collect::<String>();
    // Each of these pages is its title and nothing else. The made-up pages have such words as well.
    let was_sent = |title: &str| text.contains(&format!("\"{title}\""));
    assert!(was_sent("Budget") && !was_sent("Minutes") && !was_sent("Diary"));
    let readers = "SELECT role FROM meaning_models";
    until("the one before is not needed any more", async || {
        Ok(stage.test_db.texts(readers, &[]).await? == [Some("now".to_owned())])
    })
    .await?;
    // Nobody keeps the model of the server in memory now: this test has the last one.
    until("it is closed", async || {
        // The sources of the test have one, and this function.
        Ok(Arc::strong_count(&model) == 2)
    })
    .await?;

    // Back to the one of the server, and the other one is asked nothing any more.
    let asked = home.provider.got().len();
    meaning.choose_built_in(&home.root).await?;
    stage.settle(&meaning).await?;
    until("what the other one has made is gone", async || {
        Ok(home.read().await?.len() == 1)
    })
    .await?;
    let soup = meaning
        .query(UserId::generate(), a, "soup".to_owned())
        .await?;
    assert_eq!(soup.made_by.size(), Size::BUILT_IN);
    assert_eq!(home.provider.got().len(), asked);
    home.stage.end(meaning).await
}

/// It is killed in the middle, and the next one goes on: nobody is without an answer, and nothing is read twice.
#[tokio::test]
async fn a_server_that_was_stopped_while_models_are_exchanged_goes_on() -> Result<()> {
    let home = Home::new().await?;
    let stage = &home.stage;
    let workspace = stage.world.a.id;
    let meaning = stage.started(&Arc::new(MockModel::new())).await?;
    // It cannot read one page, so it is not done.
    home.provider.refuse_texts_with("Budget");
    let asked = || meaning.query(UserId::generate(), workspace, "boiler".to_owned());
    tried(&meaning, &home.connection, wish(MEANING))
        .await?
        .context("of no use")?;
    home.provider.hold();
    meaning.choose_tried(&home.root).await?;
    until("it reads the first page", async || {
        Ok(home.provider.held() == 1)
    })
    .await?;
    let answer = asked().await?;
    assert!(answer.is_of_before && answer.made_by.size() == Size::BUILT_IN);
    meaning.stop().await;
    home.provider.let_go_of_all();

    let meaning = stage.begin(Home::built_in());
    until("the new one answers", async || {
        home.is_taken_over(&meaning).await
    })
    .await?;
    until("only the new one is left", async || {
        Ok(home.read().await?.len() == 1)
    })
    .await?;
    meaning.stop().await;

    // With the switch for AI off it is the one of the server again, and what the other one has read stays.
    let config = crate::Config {
        ai: crate::Ai::Off,
        ..crate::Config::for_tests()
    };
    let asked = home.provider.got().len();
    let model = Arc::new(MockModel::new());
    let meaning = Meaning::for_tests_with(stage.db.clone(), crate::Cpu::default(), model, &config);
    stage.settle(&meaning).await?;
    assert_eq!(home.read().await?.len(), 2);
    assert_eq!(home.provider.got().len(), asked);
    home.stage.end(meaning).await
}

/// Words are found all the same. When it is back, it goes on where it was.
#[tokio::test]
async fn a_model_that_is_away_is_waited_for() -> Result<()> {
    let home = Home::new().await?;
    let meaning = home.stage.begin(ModelSource::Nowhere);
    until("there is no model", async || Ok(meaning.is_off())).await?;
    home.choose(&meaning).await?;
    until("it answers", async || home.is_taken_over(&meaning).await).await?;
    assert!(!meaning.is_off());
    until("it has read everything", async || {
        Ok(home.read().await? == [home.open_pages().await?])
    })
    .await?;

    home.provider.misbehave(Misbehaviour::Refuse(500));
    let page = home.stage.pages.child;
    let edit = "UPDATE pages SET title = 'Another title', search_version = gen_random_uuid() WHERE id = $1::uuid";
    home.stage.test_db.run(edit, &[&page.0.to_string()]).await?;
    meaning.look_again(home.stage.world.a.id);
    until("an admin sees why", async || {
        Ok(meaning.trouble().is_some())
    })
    .await?;
    assert!(matches!(meaning.trouble(), Some((_, Stuck::Provider(_)))));
    home.provider.misbehave(None);
    let behind = "SELECT count(*)::text FROM page_meaning m JOIN pages p ON p.id = m.page_id
                   WHERE m.search_version <> p.search_version";
    until("the page is read", async || {
        Ok(home.stage.test_db.texts(behind, &[]).await? == [Some("0".to_owned())])
    })
    .await?;
    assert_eq!(meaning.trouble(), None);

    // The connection is gone, and with it the way for any page.
    home.stage
        .db
        .delete_ai_connection(&home.root, home.connection.id)
        .await?;
    meaning.choose_again();
    until("there is no model again", async || Ok(meaning.is_off())).await?;
    home.stage.end(meaning).await
}

#[tokio::test]
async fn a_model_is_tried_before_it_gets_a_page() -> Result<()> {
    let home = Home::new().await?;
    let meaning = home.stage.begin(ModelSource::Nowhere);
    let fit = tried(&meaning, &home.connection, wish(MEANING))
        .await?
        .context("of no use")?;
    assert!(fit.is_unknown && fit.right >= 10 && fit.pieces_per_second > 0.0);
    let model = &fit.tried;
    assert_eq!(
        (model.size.numbers(), model.sends_size, model.longest),
        (NUMBERS, false, None)
    );
    assert!(model.least > 0.0 && model.least < 1.0, "{model:?}");

    // It is asked for fewer numbers, and reads the beginning of a text alone.
    home.provider.read_words(60);
    let fewer = Wish {
        size: Size::new(192),
        before_question: Some("question: ".to_owned()),
        ..wish(MEANING)
    };
    let fit = tried(&meaning, &home.connection, fewer)
        .await?
        .context("of no use")?;
    assert!(fit.tried.sends_size && !fit.is_unknown);
    assert!(fit.tried.longest.is_some_and(|it| it < 1_000), "{fit:?}");
    assert_eq!(fit.tried.before_question, "question: ");

    home.provider.read_words(3);
    let little = tried(&meaning, &home.connection, wish(MEANING)).await?;
    assert_eq!(little, Err(Unfit::ReadsTooLittle));
    home.provider.read_words(usize::MAX);
    home.provider.mean_nothing();
    let nothing = tried(&meaning, &home.connection, wish(MEANING)).await?;
    assert!(
        matches!(nothing, Err(Unfit::TellsNothingApart(_))),
        "{nothing:?}"
    );
    home.provider.give_numbers(7);
    let few = tried(&meaning, &home.connection, wish(MEANING)).await?;
    assert_eq!(few, Err(Unfit::Size(7)));
    let unknown = tried(&meaning, &home.connection, wish("another")).await?;
    assert!(
        matches!(unknown, Err(Unfit::Stuck(Stuck::Provider(_)))),
        "{unknown:?}"
    );

    // What is of no use cannot be chosen.
    assert!(meaning.choose_tried(&home.root).await?.is_none());
    home.stage.end(meaning).await
}
