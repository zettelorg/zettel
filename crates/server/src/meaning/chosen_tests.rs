//! Another model is chosen while people search, on a real database and with a model over the network.

use std::sync::Arc;

use anyhow::{Context as _, Result};
use zettel_ai_mock::{MEANING, Misbehaviour, MockModels, NUMBERS, Spoiled};
use zettel_api::{AiConnectionId, AiModelName, AiReach, UserId};
use zettel_db::assistant::{NewKey, StoredConnection, WantedConnection};
use zettel_db::{ClientInfo, InstanceAdmin, SecretHash, SessionSecret};
use zettel_embed_mock::MockModel;
use zettel_meaning::Size;
use zettel_test_support::fixtures::{AssistantWorld, Bodies, PageWorld, Tree, paragraph};
use zettel_test_support::until;

use super::reader::Reader;
use super::remote::tests::connection;
use super::tests::Stage;
use super::trial::{Fit, Fits, Trial, Unfit, Wish, Words};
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
    let fits = tried_both(meaning, connection, wish).await?;
    Ok(fits.map(|fits| fits.fit))
}

/// The same, with what it finds with fewer numbers.
async fn tried_both(
    meaning: &Meaning,
    connection: &StoredConnection,
    wish: Wish,
) -> Result<Result<Fits, Unfit>> {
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

fn trouble(meaning: &Meaning) -> Option<(time::OffsetDateTime, Stuck)> {
    match meaning.shared.readers.now()? {
        Reader::Here(_) => None,
        Reader::Theirs(theirs) => theirs.trouble(),
    }
}

pub(super) async fn root(stage: &Stage) -> Result<InstanceAdmin> {
    let secret = SessionSecret::parse(&stage.world.instance_admin.session_token);
    let secret = SecretHash::of(&secret.context("not a secret")?);
    let root = stage
        .db
        .principal_by_session(&secret, ClientInfo::default());
    let root = root.await?.and_then(|it| it.instance_admin());
    root.context("no admin of the server")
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
        let root = root(&stage).await?;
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
        self.choose_tried(meaning).await
    }

    /// As the route does it.
    async fn choose_tried(&self, meaning: &Meaning) -> Result<()> {
        let Trial::Done(outcome) = meaning.trial() else {
            anyhow::bail!("nothing was tried");
        };
        let Fits { fit, .. } = outcome.result.as_ref().map_err(Clone::clone)?;
        let chosen = Some((&outcome.connection, &fit.tried));
        self.stage.db.choose_page_reader(&self.root, chosen).await?;
        meaning.choose_again();
        Ok(())
    }

    /// How many pages each model has read, the one with the most first.
    async fn read(&self) -> Result<Vec<String>> {
        let counts =
            "SELECT count(*)::text FROM page_meaning GROUP BY made_by ORDER BY count(*) DESC";
        let counts = self.stage.test_db.texts(counts, &[]).await?;
        Ok(counts.into_iter().flatten().collect())
    }

    /// Every text that the model of somebody else got.
    fn sent(&self) -> Vec<String> {
        let got = self.provider.got().into_iter();
        let texts = got.filter_map(|got| got.body["input"].as_array().cloned());
        let texts = texts.flatten();
        texts
            .filter_map(|text| text.as_str().map(str::to_owned))
            .collect()
    }

    /// The model of somebody else has read everything that it may, and nothing else is stored.
    async fn until_it_alone_is_left(&self) -> Result<()> {
        until("only the new one is left", async || {
            Ok(self.read().await? == [self.open_pages().await?])
        })
        .await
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
    tried(&meaning, &home.connection, wish(MEANING))
        .await?
        .context("it is of no use")?;
    // Nothing of a page was sent for the trial: each of these is its title and nothing else.
    let sent = home.sent();
    assert!(
        sent.iter()
            .any(|it| it.contains("The boiler in the cellar"))
    );
    let pages = "SELECT title FROM pages";
    for title in stage.test_db.texts(pages, &[]).await?.into_iter().flatten() {
        assert!(!sent.contains(&title), "{title}");
    }
    home.choose_tried(&meaning).await?;

    until("the new one answers", async || {
        home.is_taken_over(&meaning).await
    })
    .await?;
    home.until_it_alone_is_left().await?;
    assert_ne!(home.read().await?, all, "two spaces are closed to it");
    let sent = home.sent();
    let was_sent = |title: &str| sent.iter().any(|it| it == title);
    assert!(was_sent("Budget") && !was_sent("Minutes") && !was_sent("Diary"));
    let readers = "SELECT model FROM meaning_models";
    until("the one before is not needed any more", async || {
        Ok(stage.test_db.texts(readers, &[]).await? == [Some(MEANING.to_owned())])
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
    stage.db.choose_page_reader(&home.root, None).await?;
    meaning.choose_again();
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
    let asked = || meaning.query(UserId::generate(), workspace, "boiler".to_owned());
    tried(&meaning, &home.connection, wish(MEANING))
        .await?
        .context("of no use")?;
    home.provider.hold();
    home.choose_tried(&meaning).await?;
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
    until(
        "an admin sees why",
        async || Ok(trouble(&meaning).is_some()),
    )
    .await?;
    assert!(matches!(trouble(&meaning), Some((_, Stuck::Provider(_)))));
    home.provider.misbehave(None);
    let behind = "SELECT count(*)::text FROM page_meaning m JOIN pages p ON p.id = m.page_id
                   WHERE m.search_version <> p.search_version";
    until("the page is read", async || {
        Ok(home.stage.test_db.texts(behind, &[]).await? == [Some("0".to_owned())])
    })
    .await?;
    assert_eq!(trouble(&meaning), None);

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
    assert!(
        fit.words == Words::Tried && fit.right >= 10 && fit.for_a_piece > std::time::Duration::ZERO
    );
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
    assert!(fit.tried.sends_size && fit.words == Words::Entered);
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

    home.stage.end(meaning).await
}

/// A page with a piece that the model fails at is read without it in the end, after a few tries. Everything else is there long before.
#[tokio::test]
async fn one_piece_keeps_neither_its_page_nor_any_other_from_being_read() -> Result<()> {
    let home = Home::new().await?;
    let page = home.stage.pages.child;
    let lines = ["First", "Poison", "Last"].map(|it| it.to_owned() + &" and more".repeat(60));
    let blocks: Vec<_> = lines.iter().map(|it| paragraph(it)).collect();
    let bodies = Bodies::new(&home.stage.test_db, &home.stage.world.a).await?;
    bodies.write(page, &blocks).await?;
    home.provider.spoil(Some(("Poison", Spoiled::Null)));
    let meaning = home.stage.begin(ModelSource::Nowhere);
    home.choose(&meaning).await?;
    home.until_it_alone_is_left().await?;
    let (passages, _) = home.stage.counts_by(&meaning, page).await?;
    assert_eq!(passages, 2);
    let first = home
        .sent()
        .into_iter()
        .filter(|it| it.contains("Last and more"));
    assert!(first.count() <= 2, "what was read is not read again");

    // What fails for a moment is there afterwards.
    home.provider.spoil(Some(("Poison", Spoiled::Refused(502))));
    let edit =
        "UPDATE pages SET title = 'Other', search_version = gen_random_uuid() WHERE id = $1::uuid";
    home.stage.test_db.run(edit, &[&page.0.to_string()]).await?;
    let count = home.sent().len();
    meaning.look_again(home.stage.world.a.id);
    until("it has failed once", async || Ok(home.sent().len() > count)).await?;
    home.provider.spoil(None);
    until("all of it is read", async || {
        Ok(home.stage.counts_by(&meaning, page).await?.0 == 3)
    })
    .await?;
    home.stage.end(meaning).await
}

/// A program hangs at a title, and with it at every piece of a long page. All others are read, and in the end this one is as well.
#[tokio::test]
async fn a_page_at_which_the_model_always_fails_is_tried_a_few_times_only() -> Result<()> {
    let home = Home::new().await?;
    let page = home.stage.pages.child;
    let lines = (0..40).map(|n| paragraph(&format!("Line {n} {}", "and more ".repeat(100))));
    let bodies = Bodies::new(&home.stage.test_db, &home.stage.world.a).await?;
    bodies.write(page, &lines.collect::<Vec<_>>()).await?;
    home.provider.spoil(Some(("Budget", Spoiled::Null)));
    let meaning = home.stage.begin(ModelSource::Nowhere);
    home.choose(&meaning).await?;
    home.until_it_alone_is_left().await?;
    assert_eq!(home.stage.counts_by(&meaning, page).await?, (0, 0));
    let sent = home.sent();
    let of_it = sent.iter().filter(|it| it.contains("and more")).count();
    assert!(of_it < 60, "{of_it} texts for a page of forty");
    home.stage.end(meaning).await
}

/// A long page goes there in many requests, and somebody closes its space after the first one.
#[tokio::test]
async fn a_page_whose_space_is_closed_is_read_no_further() -> Result<()> {
    let home = Home::new().await?;
    let page = home.stage.pages.child;
    let lines = (0..40).map(|n| paragraph(&format!("Line {n} {}", "and more ".repeat(100))));
    let bodies = Bodies::new(&home.stage.test_db, &home.stage.world.a).await?;
    bodies.write(page, &lines.collect::<Vec<_>>()).await?;
    let meaning = home.stage.begin(ModelSource::Nowhere);
    tried(&meaning, &home.connection, wish(MEANING))
        .await?
        .context("of no use")?;
    home.provider.hold();
    home.choose_tried(&meaning).await?;
    let of_the_page = || {
        home.sent()
            .iter()
            .filter(|it| it.contains("and more"))
            .count()
    };
    until("the first lines are sent", async || {
        // One at a time, and whoever is held has been written down: so nothing of the page is let go.
        if home.provider.held() == 1 && of_the_page() == 0 {
            home.provider.let_go();
        }
        Ok(of_the_page() > 0)
    })
    .await?;
    let count = of_the_page();
    let close = "UPDATE spaces SET assistant = 'closed' WHERE id = $1::uuid";
    let space = home.stage.pages.team.id.0.to_string();
    home.stage.test_db.run(close, &[&space]).await?;
    home.provider.let_go_of_all();
    until("nothing waits any more", async || Ok(meaning.is_settled())).await?;
    assert!(count < 40, "{count}");
    assert_eq!(of_the_page(), count);
    home.stage.end(meaning).await
}

/// The one before answers as long as it is not stored that the new one is done. That is tried until it goes well.
#[tokio::test]
async fn a_change_that_cannot_be_stored_is_tried_again() -> Result<()> {
    let home = Home::new().await?;
    let stage = &home.stage;
    let meaning = stage.started(&Arc::new(MockModel::new())).await?;
    for sql in [
        "CREATE TABLE shut (is_shut BOOLEAN)",
        "INSERT INTO shut VALUES (TRUE)",
        "CREATE FUNCTION keep_out() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
           IF EXISTS (SELECT 1 FROM shut) THEN RAISE 'as the test wants it' USING ERRCODE = 'P0001'; END IF;
           RETURN COALESCE(NEW, OLD); END $$",
        "CREATE TRIGGER keep_out BEFORE INSERT ON meaning_done FOR EACH ROW EXECUTE FUNCTION keep_out()",
        "CREATE TRIGGER keep_in BEFORE DELETE ON page_meaning FOR EACH ROW EXECUTE FUNCTION keep_out()",
    ] {
        stage.test_db.run(sql, &[]).await?;
    }
    home.choose(&meaning).await?;
    let open = home.open_pages().await?;
    until("the new one has read everything", async || {
        Ok(home.read().await?.last() == Some(&open) && home.read().await?.len() == 2)
    })
    .await?;
    let workspace = stage.world.a.id;
    let asked = meaning
        .query(UserId::generate(), workspace, "boiler".to_owned())
        .await?;
    assert!(asked.is_of_before);
    stage.test_db.run("DELETE FROM shut", &[]).await?;
    until("the new one answers", async || {
        home.is_taken_over(&meaning).await
    })
    .await?;
    home.until_it_alone_is_left().await?;
    home.stage.end(meaning).await
}

/// Somebody has given a model a name of their own, and so nobody knows what it wants to read in front of a text.
#[tokio::test]
async fn a_model_that_nobody_knows_is_tried_with_the_words_of_known_ones() -> Result<()> {
    let home = Home::new().await?;
    let meaning = home.stage.begin(ModelSource::Nowhere);
    let fit = tried(&meaning, &home.connection, wish(MEANING))
        .await?
        .context("of no use")?;
    assert_eq!(
        (fit.tried.before_question.as_str(), fit.words),
        ("", Words::Tried)
    );
    home.provider
        .want_in_front("search_query: ", "search_document: ");
    let fit = tried(&meaning, &home.connection, wish(MEANING))
        .await?
        .context("of no use")?;
    assert_eq!(fit.tried.before_question, "search_query: ");
    assert_eq!(fit.tried.before_page, "search_document: ");
    assert_eq!(fit.words, Words::Tried);
    // Whoever says what they want gets that, and is told when it is of no use.
    let entered = Wish {
        before_question: Some("ask: ".to_owned()),
        ..wish(MEANING)
    };
    let entered = tried(&meaning, &home.connection, entered).await?;
    assert!(
        matches!(entered, Err(Unfit::TellsNothingApart(_))),
        "{entered:?}"
    );
    home.stage.end(meaning).await
}

/// With so many numbers not all pages fit into the memory. Nobody finds that out by themselves.
#[tokio::test]
async fn fewer_numbers_are_offered_where_all_pages_are_compared_only_so() -> Result<()> {
    let home = Home::new().await?;
    let meaning = home.stage.begin(ModelSource::Nowhere);
    home.provider.give_numbers(4_096);
    // Without words in front, so that it is about the numbers alone.
    let wish = || Wish {
        before_question: Some(String::new()),
        ..wish(MEANING)
    };
    let few = tried_both(&meaning, &home.connection, wish())
        .await?
        .context("of no use")?;
    assert_eq!((few.fit.tried.size.numbers(), few.fewer), (4_096, None));

    let tree = Tree::new(&home.stage.test_db, &home.stage.world.a);
    tree.many(home.stage.pages.root, 1_800).await?;
    let pages = home.stage.db.most_pages_for_a_model().await?;
    assert!(pages > 1_800 && pages < 1_900, "{pages}");
    let many = tried_both(&meaning, &home.connection, wish())
        .await?
        .context("of no use")?;
    let fewer = many.fewer.context("nothing else was tried")?;
    let most = many.fit.tried.size;
    let compared = |size| meaning.shared.pages_compared(size);
    assert!(compared(most) < pages && compared(fewer.tried.size) >= pages);
    assert_eq!(fewer.tried.size.numbers(), 1_024);
    assert!(fewer.tried.sends_size && fewer.right >= 10 && fewer.id != many.fit.id);
    // Whoever says how many gets so many.
    let asked = Wish {
        size: Size::new(2_048),
        ..wish()
    };
    let asked = tried_both(&meaning, &home.connection, asked)
        .await?
        .context("of no use")?;
    assert_eq!((asked.fit.tried.size.numbers(), asked.fewer), (2_048, None));
    home.stage.end(meaning).await
}
