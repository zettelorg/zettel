//! Asking what texts mean, over a real connection.

use std::time::Duration;

use serde_json::json;
use zettel_ai_mock::{KEY, MEANING, Misbehaviour, MockModels, NUMBERS};

use crate::{Address, Endpoint, Protocol, ProviderKey, Trouble};

const LIMIT: Duration = Duration::from_secs(20);

fn endpoint(provider: &MockModels, protocol: Protocol) -> Endpoint {
    let address = Address::parse(&provider.address()).unwrap();
    let key = ProviderKey::new(KEY.to_owned());
    Endpoint::new(protocol, &address, Some(key)).unwrap()
}

fn texts() -> Vec<String> {
    ["the boiler", "a garden", "the boiler"]
        .map(str::to_owned)
        .to_vec()
}

#[tokio::test]
async fn a_model_gives_numbers_for_each_text_in_its_place() {
    let provider = MockModels::start().await.unwrap();
    let endpoint = endpoint(&provider, Protocol::Compatible);
    let vectors = endpoint
        .vectors(MEANING, &texts(), None, LIMIT)
        .await
        .unwrap();
    assert_eq!(
        vectors.iter().map(Vec::len).collect::<Vec<_>>(),
        [NUMBERS; 3]
    );
    assert_eq!(vectors[0], vectors[2]);
    assert_ne!(vectors[0], vectors[1]);
    let fewer = endpoint
        .vectors(MEANING, &texts(), Some(32), LIMIT)
        .await
        .unwrap();
    assert_eq!(fewer[1].len(), 32);

    // And it was told nothing else.
    let got = provider.got();
    assert_eq!(got[0].route, "POST /v1/embeddings");
    let told = json!({ "model": MEANING, "input": texts(), "encoding_format": "float" });
    assert_eq!(got[0].body, told);
    assert_eq!(got[1].body["dimensions"], 32);
    let mut headers: Vec<&str> = got[0].headers.keys().map(|name| name.as_str()).collect();
    headers.sort_unstable();
    let expected = [
        "accept",
        "authorization",
        "content-length",
        "content-type",
        "host",
        "user-agent",
    ];
    assert_eq!(headers, expected);
}

#[tokio::test]
async fn whatever_comes_in_place_of_numbers_has_a_word_for_it() {
    let provider = MockModels::start().await.unwrap();
    let endpoint = endpoint(&provider, Protocol::Compatible);
    for (how, trouble) in [
        (Misbehaviour::Refuse(429), Trouble::Busy),
        (Misbehaviour::Refuse(500), Trouble::Refused),
        (Misbehaviour::Nonsense, Trouble::BadAnswer),
        (Misbehaviour::BreakOff, Trouble::NotReached),
        (Misbehaviour::Endless, Trouble::BadAnswer),
    ] {
        provider.misbehave(how.clone());
        let broken = endpoint.vectors(MEANING, &texts(), None, LIMIT).await;
        let broken = broken.unwrap_err();
        assert_eq!(broken.trouble, trouble, "{how:?}");
        let wait = (trouble == Trouble::Busy).then_some(Duration::from_secs(7));
        assert_eq!(broken.wait, wait);
        assert!(!format!("{broken:?}").contains(KEY));
    }
    provider.misbehave(Misbehaviour::Hang);
    let soon = Duration::from_millis(50);
    let broken = endpoint.vectors(MEANING, &texts(), None, soon).await;
    assert_eq!(broken.unwrap_err().trouble, Trouble::NotReached);
    provider.misbehave(None);
    let unknown = endpoint.vectors("another", &texts(), None, LIMIT).await;
    assert_eq!(unknown.unwrap_err().trouble, Trouble::ModelUnknown);
}

#[tokio::test]
async fn whoever_speaks_as_claude_does_has_no_such_model_and_is_asked_nothing() {
    let provider = MockModels::start().await.unwrap();
    let endpoint = endpoint(&provider, Protocol::Claude);
    let broken = endpoint.vectors(MEANING, &texts(), None, LIMIT).await;
    assert_eq!(broken.unwrap_err().trouble, Trouble::BadAnswer);
    assert!(provider.got().is_empty());
}
