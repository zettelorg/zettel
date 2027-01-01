//! A model of somebody else that answers, and one that does not.

use zettel_ai_mock::{MEANING, Misbehaviour, MockModels, NUMBERS};
use zettel_api::{AiConnectionId, AiProvider, AiReach};
use zettel_db::assistant::StoredConnection;
use zettel_meaning::{Size, cut};

use super::*;
use crate::Config;
use crate::assistant::way::WaysForPages;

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
        .vectors(MEANING, &text, None, FOR_PAGES)
        .await
        .unwrap();
    tried.sample = sample::store(tried.made_by(), &numbers[0]).unwrap();
    tried
}

async fn theirs(provider: &MockModels) -> Arc<Theirs> {
    let ways = WaysForPages::of(&Config::for_tests()).unwrap();
    let endpoint = ways.to_try(&connection(provider));
    let tried = tried(endpoint.as_ref().unwrap()).await;
    let background = (TaskTracker::new(), CancellationToken::new());
    Arc::new(Theirs::new(tried, endpoint, background))
}

fn said(texts: &[&str]) -> Vec<Said> {
    let said = texts.iter().map(|it| cut(it, []).next().unwrap().said());
    said.collect()
}

/// The texts of each request after the first one, which was for the trial.
fn sent(provider: &MockModels) -> Vec<Vec<String>> {
    let got = provider.got().into_iter().skip(1);
    let texts = got.map(|got| serde_json::from_value(got.body["input"].clone()).unwrap());
    texts.collect()
}

#[tokio::test]
async fn it_reads_pages_and_questions_each_with_what_stands_in_front() {
    let provider = MockModels::start_without_a_key().await.unwrap();
    let theirs = theirs(&provider).await;
    let readings = theirs
        .read(&said(&["The boiler", "A garden"]))
        .await
        .unwrap();
    let query = theirs.query("boiler".to_owned(), ()).await.unwrap();
    let near = |reading: &Result<Read, NoVector>| match reading {
        Ok(Read::Whole(passage)) => query.cosine(passage).unwrap(),
        other => panic!("{other:?}"),
    };
    assert!(near(&readings[0]) > near(&readings[1]));
    let sample = sample::text("page: ");
    assert_eq!(
        sent(&provider),
        [
            // Nobody knows yet what is behind the name.
            vec![
                "page: The boiler".to_owned(),
                "page: A garden".to_owned(),
                sample
            ],
            vec!["question: boiler".to_owned()],
        ]
    );
    assert!(theirs.is_too_long(&said(&[&"long ".repeat(50)])[0]));
    assert!(!theirs.is_too_long(&said(&["short"])[0]));
    assert_eq!(theirs.trouble(), None);
}

/// Nothing that it says is mixed with what was stored before.
#[tokio::test]
async fn another_model_under_the_same_name_is_noticed() {
    let provider = MockModels::start_without_a_key().await.unwrap();
    let theirs = theirs(&provider).await;
    provider.exchange();
    let why = theirs.read(&said(&["The boiler"])).await.unwrap_err();
    assert_eq!(why, Stuck::OtherModel);
    assert_eq!(theirs.trouble().unwrap().1, Stuck::OtherModel);
    let asked = theirs.query("boiler".to_owned(), ()).await;
    assert!(matches!(asked, Err(NotUnderstood::Away)));
    assert_eq!(sent(&provider).len(), 1, "it is left alone");

    let provider = MockModels::start_without_a_key().await.unwrap();
    let theirs = self::theirs(&provider).await;
    provider.give_numbers(128);
    let why = theirs.read(&said(&["The boiler"])).await.unwrap_err();
    assert_eq!(why, Stuck::OtherSize(128));
}

#[tokio::test]
async fn it_is_left_alone_for_as_long_as_it_asks_and_then_goes_on() {
    let provider = MockModels::start_without_a_key().await.unwrap();
    let theirs = theirs(&provider).await;
    let wait = || theirs.rests_until().unwrap() - Instant::now();
    provider.misbehave(Misbehaviour::Refuse(429));
    theirs.read(&said(&["The boiler"])).await.unwrap_err();
    assert!(
        wait() > Duration::from_secs(6),
        "it has asked for seven seconds"
    );
    provider.misbehave(Misbehaviour::Nonsense);
    for _ in 0..3 {
        theirs.read(&said(&["The boiler"])).await.unwrap_err();
    }
    assert!(wait() > REST * 7, "each time longer");
    provider.misbehave(None);
    theirs.read(&said(&["The boiler"])).await.unwrap();
    assert!(theirs.rests_until().is_none() && theirs.trouble().is_none());
}

/// Nobody knows which of several texts is to blame, and a server that refuses everything is no reason to leave pages out.
#[tokio::test]
async fn a_text_that_is_refused_is_left_out_and_the_others_are_read() {
    let provider = MockModels::start_without_a_key().await.unwrap();
    let theirs = theirs(&provider).await;
    provider.refuse_texts_with("boiler");
    let readings = theirs
        .read(&said(&["The boiler", "A garden"]))
        .await
        .unwrap();
    assert!(matches!(readings[0], Err(NoVector::Failed(_))));
    assert!(matches!(readings[1], Ok(Read::Whole(_))));
    assert!(theirs.trouble().is_none());

    provider.misbehave(Misbehaviour::Refuse(500));
    theirs.read(&said(&["A garden"])).await.unwrap_err();
    assert!(theirs.trouble().is_some());

    // What it says can have the text in it.
    let (_, stuck) = theirs.trouble().unwrap();
    assert!(!stuck.to_string().contains("not with the key"), "{stuck}");
}

#[tokio::test]
async fn a_model_is_loaded_before_somebody_asks_and_not_for_everybody_anew() {
    let provider = MockModels::start_without_a_key().await.unwrap();
    let theirs = theirs(&provider).await;
    for _ in 0..3 {
        theirs.wake();
    }
    zettel_test_support::until("it was asked", async || Ok(sent(&provider).len() == 1))
        .await
        .unwrap();
    theirs.query("boiler".to_owned(), ()).await.unwrap();
    theirs.wake();
    theirs.tasks.close();
    theirs.tasks.wait().await;
    assert_eq!(sent(&provider).len(), 2);
}

/// A model that has to be loaded first answers after everybody has given up, and is there for the next one.
#[tokio::test]
async fn a_question_goes_on_when_nobody_waits_for_it_and_pages_wait_for_it() {
    let provider = MockModels::start_without_a_key().await.unwrap();
    let theirs = theirs(&provider).await;
    provider.hold();
    {
        let mut asked = std::pin::pin!(theirs.query("boiler".to_owned(), ()));
        zettel_test_support::until("it is asked", async || {
            let _: Result<_, _> = timeout(Duration::ZERO, asked.as_mut()).await;
            Ok(provider.held() == 1)
        })
        .await
        .unwrap();
    }
    assert_eq!(*theirs.questions.borrow(), 1);
    let pieces = said(&["The boiler"]);
    let mut pages = std::pin::pin!(theirs.read(&pieces));
    assert!(timeout(Duration::ZERO, pages.as_mut()).await.is_err());
    assert_eq!(provider.held(), 1);
    provider.let_go_of_all();
    pages.await.unwrap();
    assert_eq!(*theirs.questions.borrow(), 0);
    assert!(theirs.course().looked_at.is_some());
}
