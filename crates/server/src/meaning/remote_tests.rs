//! A model of somebody else that answers, and one that does not.

use zettel_ai_mock::{MEANING, Misbehaviour, MockModels, NUMBERS, Spoiled};
use zettel_api::{AiConnectionId, AiProvider, AiReach};
use zettel_db::assistant::StoredConnection;
use zettel_db::meaning::{PageReader, PageReaders};
use zettel_embed_mock::MockModel;
use zettel_meaning::{Size, cut};
use zettel_test_support::fixtures::AssistantWorld;
use zettel_test_support::until;

use super::super::reader::{Here, Reader, Standing};
use super::super::tests::Stage;
use super::*;
use crate::assistant::way::WaysForPages;
use crate::{Config, Cpu};

pub(in crate::meaning) fn connection(provider: &MockModels) -> StoredConnection {
    let address = |raw: String| raw.try_into().unwrap();
    StoredConnection {
        id: AiConnectionId::generate(),
        name: "At home".to_owned().try_into().unwrap(),
        provider: AiProvider::Compatible,
        address: address(provider.address()),
        origin: address(provider.origin()),
        key: None,
        models: Vec::new(),
        reach: AiReach::MadeByAdmins,
        person_daily_tokens: 1,
        workspace_daily_tokens: 1,
    }
}

/// As it is at the moment.
async fn tried(endpoint: &Endpoint) -> TriedModel {
    let mut tried = TriedModel {
        model: MEANING.to_owned().try_into().unwrap(),
        series: uuid::Uuid::now_v7(),
        size: Size::new(NUMBERS).unwrap(),
        sends_size: false,
        before_question: "question: ".to_owned(),
        before_page: "page: ".to_owned(),
        longest: Some(200),
        least: 0.5,
        sample: Vec::new(),
        english_alone: false,
    };
    let text = [sample::text(&tried.before_page)];
    let numbers = endpoint
        .vectors(MEANING, &text, None, FOR_THE_FIRST)
        .await
        .unwrap();
    tried.sample = sample::store(tried.made_by(), &numbers[0]).unwrap();
    tried
}

/// A model that an admin has chosen, and a page that may go to it.
struct Chosen {
    stage: Stage,
    provider: MockModels,
    theirs: Arc<Theirs>,
}

impl Chosen {
    async fn new() -> Self {
        let stage = Stage::new().await.unwrap();
        let provider = MockModels::start_without_a_key().await.unwrap();
        let ways = WaysForPages::of(&Config::for_tests()).unwrap();
        let connection = connection(&provider);
        let endpoint = ways.to_try(&connection);
        let tried = tried(endpoint.as_ref().unwrap()).await;
        let connection = (connection.id.0.to_string(), provider.origin());
        let add = "INSERT INTO ai_connections (id, name, provider, address, origin, reach, person_daily_tokens, workspace_daily_tokens)
                   VALUES ($1::uuid, 'At home', 'compatible', $2 || '/v1', $2, 'made_by_admins', 1, 1)";
        stage
            .test_db
            .run(add, &[&connection.0, &connection.1])
            .await
            .unwrap();
        let choose = "INSERT INTO meaning_models (series, connection_id, model, numbers, sends_numbers, before_question, before_page,
                                                  least, sample, english_alone)
                      VALUES ($1::uuid, $2::uuid, 'made-up-meaning', 256, FALSE, '', '', 0.5, '\\x01', FALSE)";
        let series = tried.series.to_string();
        stage
            .test_db
            .run(choose, &[&series, &connection.0])
            .await
            .unwrap();
        AssistantWorld::open(&stage.test_db, stage.pages.team.id)
            .await
            .unwrap();
        let background = (TaskTracker::new(), CancellationToken::new());
        let theirs = Theirs::new(stage.db.clone(), tried, endpoint, background);
        Self {
            theirs: Arc::new(theirs),
            stage,
            provider,
        }
    }

    fn page(&self) -> (WorkspaceId, PageId) {
        (self.stage.world.a.id, self.stage.pages.child)
    }

    async fn read(&self, texts: &[&str]) -> Result<Vec<Reading>, Refused> {
        self.theirs.read(self.page(), &said(texts)).await
    }

    async fn ask(&self, text: &str) -> Result<QueryVector, NotUnderstood> {
        self.theirs.query(text.to_owned(), ()).await
    }

    /// The texts of each request after the first one, which was for the trial.
    fn sent(&self) -> Vec<Vec<String>> {
        let got = self.provider.got().into_iter().skip(1);
        let texts = got.map(|got| serde_json::from_value(got.body["input"].clone()).unwrap());
        texts.collect()
    }

    async fn end(self) {
        self.stage.test_db.close().await.unwrap();
    }
}

fn said(texts: &[&str]) -> Vec<Said> {
    let said = texts.iter().map(|it| cut(it, []).next().unwrap().said());
    said.collect()
}

fn is_whole(reading: &Reading) -> bool {
    matches!(reading, Reading::Whole(_))
}

fn is_stuck<T>(read: Result<T, Refused>) -> Option<Stuck> {
    match read {
        Err(Refused::Stuck(stuck)) => Some(stuck),
        Ok(_) | Err(Refused::NotWanted | Refused::NotThisPage | Refused::Database(_)) => None,
    }
}

#[tokio::test]
async fn it_reads_pages_and_questions_each_with_what_stands_in_front() {
    let chosen = Chosen::new().await;
    let readings = chosen.read(&["The boiler", "A garden"]).await.unwrap();
    let query = chosen.ask("boiler").await.unwrap();
    let near = |reading: &Reading| match reading {
        Reading::Whole(passage) => query.cosine(passage).unwrap(),
        other @ (Reading::TooLong | Reading::LeftOut(_) | Reading::Failed | Reading::NotAsked) => {
            panic!("{other:?}")
        }
    };
    assert!(near(&readings[0]) > near(&readings[1]));
    let sample = sample::text("page: ");
    let pages = [
        "page: The boiler".to_owned(),
        "page: A garden".to_owned(),
        sample,
    ];
    let question = vec!["question: boiler".to_owned(), pages[2].clone()];
    assert_eq!(chosen.sent(), [pages.to_vec(), question]);
    assert!(chosen.theirs.is_too_long(&said(&[&"long ".repeat(50)])[0]));
    assert!(!chosen.theirs.is_too_long(&said(&["short"])[0]));
    assert_eq!(chosen.theirs.trouble(), None);
    chosen.end().await;
}

/// A question is compared with what is stored, a moment after the model has answered well as at any other time.
#[tokio::test]
async fn another_model_answers_no_question() {
    let chosen = Chosen::new().await;
    chosen.ask("boiler").await.unwrap();
    chosen.provider.exchange();
    let asked = chosen.ask("boiler").await;
    assert!(
        matches!(asked, Err(NotUnderstood::Stuck(Stuck::OtherModel))),
        "{asked:?}"
    );
    chosen.end().await;
}

/// On a graphics card no two answers are quite the same. That is no other model, and another one is noticed all the same.
#[tokio::test]
async fn a_model_whose_answers_differ_a_little_is_still_the_same() {
    let chosen = Chosen::new().await;
    chosen.provider.tremble();
    let mut seen = Vec::new();
    for _ in 0..20 {
        let readings = chosen.read(&["The boiler"]).await.unwrap();
        let Reading::Whole(vector) = &readings[0] else {
            panic!("{readings:?}");
        };
        assert!(!seen.contains(vector), "the same numbers twice");
        seen.push(vector.clone());
    }
    chosen.provider.exchange();
    let why = is_stuck(chosen.read(&["The boiler"]).await);
    assert_eq!(why, Some(Stuck::OtherModel));
    chosen.end().await;
}

/// A program that hangs at a title hangs at every piece of its page.
#[tokio::test]
async fn a_page_at_which_it_fails_again_and_again_is_left_for_later() {
    let chosen = Chosen::new().await;
    chosen.provider.spoil(Some(("boiler", Spoiled::Hangs)));
    chosen.theirs.look_at().await.unwrap();
    let before = chosen.sent().len();
    let texts: Vec<String> = (0..8).map(|n| format!("The boiler {n}")).collect();
    let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
    let readings = chosen.read(&texts).await.unwrap();
    let failed = |it: &&Reading| matches!(it, Reading::Failed);
    assert_eq!(readings.iter().filter(failed).count(), TOO_MANY);
    assert!(matches!(readings[TOO_MANY..], [Reading::NotAsked, ..]));
    // All at once, then whether it is there, and each of three with the same question after it.
    assert_eq!(chosen.sent().len() - before, 2 + 2 * TOO_MANY);
    chosen.end().await;
}

/// Nothing that it says is mixed with what was stored before, also if it has answered well a moment ago.
#[tokio::test]
async fn another_model_under_the_same_name_is_noticed_before_anything_is_stored() {
    let chosen = Chosen::new().await;
    assert!(is_whole(&chosen.read(&["The boiler"]).await.unwrap()[0]));
    chosen.provider.exchange();
    let why = is_stuck(chosen.read(&["A garden"]).await);
    assert_eq!(why, Some(Stuck::OtherModel));
    assert_eq!(chosen.theirs.trouble().unwrap().1, Stuck::OtherModel);
    let count = chosen.sent().len();
    assert!(matches!(
        chosen.ask("boiler").await,
        Err(NotUnderstood::Away)
    ));
    assert_eq!(chosen.sent().len(), count, "it is left alone");
    chosen.provider.give_numbers(128);
    let why = is_stuck(chosen.read(&["The boiler"]).await);
    assert_eq!(why, Some(Stuck::OtherSize(128)));
    chosen.end().await;
}

#[tokio::test]
async fn it_is_left_alone_for_as_long_as_it_asks_and_then_goes_on() {
    let chosen = Chosen::new().await;
    let wait = || chosen.theirs.rests_until().unwrap() - Instant::now();
    chosen.provider.misbehave(Misbehaviour::Refuse(429));
    assert!(is_stuck(chosen.read(&["The boiler"]).await).is_some());
    assert!(
        wait() > Duration::from_secs(6),
        "it has asked for seven seconds"
    );
    // An answer ends the rest that it has asked for, which would hide how long the next ones are.
    chosen.provider.misbehave(None);
    chosen.read(&["The boiler"]).await.unwrap();
    chosen.provider.misbehave(Misbehaviour::Nonsense);
    for _ in 0..4 {
        assert!(is_stuck(chosen.read(&["The boiler"]).await).is_some());
    }
    assert!(wait() > REST * 5, "each time longer");
    chosen.provider.misbehave(None);
    chosen.read(&["The boiler"]).await.unwrap();
    assert!(chosen.theirs.rests_until().is_none() && chosen.theirs.trouble().is_none());
    chosen.end().await;
}

/// It was chosen a moment ago, and the one before still reads: how far that one is says nothing about it.
#[tokio::test]
async fn a_reader_knows_whether_it_is_the_one_that_was_chosen() {
    let chosen = Chosen::new().await;
    let PageReader::Theirs(stored) = chosen.stage.db.page_readers().await.unwrap().now else {
        panic!("none is stored");
    };
    let of = |tried: TriedModel| {
        let mut model = stored.clone();
        model.tried = tried;
        PageReader::Theirs(model)
    };
    let another = TriedModel {
        series: uuid::Uuid::now_v7(),
        ..chosen.theirs.tried.clone()
    };
    let (this, another) = (of(chosen.theirs.tried.clone()), of(another));
    let theirs = Reader::Theirs(Arc::clone(&chosen.theirs));
    let here = Reader::Here(Here {
        model: Arc::new(MockModel::new()),
        cpu: Cpu::default(),
        rests: false,
    });
    let built_in = PageReader::BuiltIn;
    for (reader, now, is_ai_on, standing) in [
        (&here, &built_in, true, Standing::BesideFormer),
        (&here, &this, true, Standing::Former),
        // Nothing goes to the other one, so nobody waits for it, and no other one answers.
        (&here, &this, false, Standing::Alone),
        (&here, &built_in, false, Standing::Alone),
        (&theirs, &this, true, Standing::BesideFormer),
        (&theirs, &another, true, Standing::Former),
        (&theirs, &built_in, true, Standing::Former),
    ] {
        let mut stored = PageReaders {
            now: now.clone(),
            earlier: vec![PageReader::BuiltIn],
        };
        assert_eq!(reader.standing(&stored, is_ai_on), standing, "{now:?}");
        stored.earlier.clear();
        assert_ne!(reader.standing(&stored, is_ai_on), Standing::BesideFormer);
    }
    chosen.end().await;
}

/// Several people search at the moment when it goes away.
#[tokio::test]
async fn requests_that_fail_together_are_one_failure() {
    let chosen = Chosen::new().await;
    chosen.provider.hold();
    chosen.provider.misbehave(Misbehaviour::Refuse(402));
    let asked = futures_util::future::join_all((0..8).map(|_| chosen.ask("boiler")));
    let all_are_held = until("all are asked", async || Ok(chosen.provider.held() == 8));
    let let_go = async {
        all_are_held.await.unwrap();
        chosen.provider.let_go_of_all();
    };
    let (asked, ()) = tokio::join!(asked, let_go);
    assert!(asked.iter().all(Result::is_err));
    assert_eq!(chosen.theirs.course().failures, 1);
    // The next one is another.
    assert!(is_stuck(chosen.read(&["The boiler"]).await).is_some());
    assert_eq!(chosen.theirs.course().failures, 2);
    chosen.end().await;
}

/// A question that had to wait for the model says nothing about how many pieces of pages are too many.
#[tokio::test]
async fn a_slow_question_makes_no_page_slower() {
    let chosen = Chosen::new().await;
    let at_once = chosen.theirs.at_once();
    chosen.theirs.has_answered(2, SLOW * 3);
    chosen.theirs.has_answered(1, SLOW * 3);
    assert_eq!(chosen.theirs.at_once(), at_once);
    chosen.theirs.has_answered(at_once + 1, SLOW * 3);
    assert!(chosen.theirs.at_once() < at_once);
    chosen.end().await;
}

/// Whatever a model does with one text, it is there for the others, and for whoever asks something.
#[tokio::test]
async fn a_text_that_it_fails_at_is_to_blame_and_not_the_model() {
    let chosen = Chosen::new().await;
    chosen.read(&["The boiler"]).await.unwrap();
    for how in [
        Spoiled::Null,
        Spoiled::TooFew,
        Spoiled::Hangs,
        Spoiled::Refused(500),
        Spoiled::Refused(502),
        Spoiled::Refused(504),
        Spoiled::Refused(400),
    ] {
        chosen.provider.spoil(Some(("boiler", how)));
        let readings = chosen.read(&["The boiler", "A garden"]).await.unwrap();
        assert!(
            matches!(readings[0], Reading::Failed),
            "{how:?} {readings:?}"
        );
        assert!(is_whole(&readings[1]), "{how:?}");
        let alone = chosen.read(&["The boiler"]).await.unwrap();
        assert!(matches!(alone[0], Reading::Failed), "{how:?}");
        assert!(chosen.theirs.rests_until().is_none() && chosen.theirs.trouble().is_none());
        chosen.ask("garden").await.unwrap();
    }
    // A question that it fails at keeps nobody else from asking.
    chosen.provider.spoil(Some(("boiler", Spoiled::Null)));
    chosen.ask("boiler").await.unwrap_err();
    chosen.theirs.tasks.close();
    chosen.theirs.tasks.wait().await;
    chosen.ask("garden").await.unwrap();

    // It refuses everything: then it is not the text.
    chosen.provider.misbehave(Misbehaviour::Refuse(500));
    assert!(is_stuck(chosen.read(&["A garden"]).await).is_some());
    let (_, stuck) = chosen.theirs.trouble().unwrap();
    // What it says can have the text in it.
    assert!(!stuck.to_string().contains("not with the key"), "{stuck}");
    chosen.end().await;
}

/// The server need not have heard of it: the database is asked before each request.
#[tokio::test]
async fn nothing_goes_there_from_the_moment_on_that_nobody_wants_it() {
    let chosen = Chosen::new().await;
    chosen.read(&["The boiler"]).await.unwrap();
    let space = chosen.stage.pages.team.id.0.to_string();
    let close = "UPDATE spaces SET assistant = 'closed' WHERE id = $1::uuid";
    chosen.stage.test_db.run(close, &[&space]).await.unwrap();
    let count = chosen.sent().len();
    let closed = chosen.read(&["A garden"]).await;
    assert!(matches!(closed, Err(Refused::NotThisPage)), "{closed:?}");
    assert_eq!(chosen.sent().len(), count);
    chosen.ask("garden").await.unwrap();

    let gone = "DELETE FROM meaning_models";
    chosen.stage.test_db.run(gone, &[]).await.unwrap();
    let count = chosen.sent().len();
    assert!(matches!(
        chosen.read(&["A garden"]).await,
        Err(Refused::NotWanted)
    ));
    assert!(matches!(
        chosen.ask("garden").await,
        Err(NotUnderstood::NotWanted)
    ));
    chosen.theirs.look_at().await.unwrap_err();
    assert_eq!(chosen.sent().len(), count);
    chosen.end().await;
}

#[tokio::test]
async fn a_model_is_loaded_before_somebody_asks_and_not_for_everybody_anew() {
    let chosen = Chosen::new().await;
    for _ in 0..3 {
        chosen.theirs.wake();
    }
    until("it was asked", async || Ok(chosen.sent().len() == 1))
        .await
        .unwrap();
    chosen.ask("boiler").await.unwrap();
    chosen.theirs.wake();
    chosen.theirs.tasks.close();
    chosen.theirs.tasks.wait().await;
    assert_eq!(chosen.sent().len(), 2);
    chosen.end().await;
}

/// A model that has to be loaded first answers after everybody has given up, and is there for the next one.
#[tokio::test]
async fn a_question_goes_on_when_nobody_waits_for_it_and_pages_wait_for_it() {
    let chosen = Chosen::new().await;
    chosen.provider.hold();
    {
        let mut asked = std::pin::pin!(chosen.ask("boiler"));
        until("it is asked", async || {
            let _: Result<_, _> = timeout(Duration::ZERO, asked.as_mut()).await;
            Ok(chosen.provider.held() == 1)
        })
        .await
        .unwrap();
    }
    assert_eq!(*chosen.theirs.questions.borrow(), 1);
    {
        let mut pages = std::pin::pin!(chosen.read(&["The boiler"]));
        assert!(timeout(Duration::ZERO, pages.as_mut()).await.is_err());
        assert_eq!(chosen.provider.held(), 1);
        chosen.provider.let_go_of_all();
        pages.await.unwrap();
    }
    assert_eq!(*chosen.theirs.questions.borrow(), 0);
    chosen.end().await;
}
