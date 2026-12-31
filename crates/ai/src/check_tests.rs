use std::time::Duration;

use zettel_ai_mock::{FORGETFUL, KEY, MODEL, Misbehaviour, MockModels, WITHOUT_TOOLS};

use super::*;
use crate::{Address, ProviderKey, Trouble};

const BOTH: [Protocol; 2] = [Protocol::Claude, Protocol::Compatible];

fn endpoint(provider: &MockModels, protocol: Protocol, key: Option<&str>) -> Endpoint {
    let address = match protocol {
        Protocol::Claude => provider.origin(),
        Protocol::Compatible => provider.address(),
    };
    let address = Address::parse(&address).unwrap();
    let key = key.map(|key| ProviderKey::new(key.to_owned()));
    Endpoint::new(protocol, &address, key).unwrap()
}

#[tokio::test]
async fn a_model_shows_what_it_can_do() {
    let provider = MockModels::start().await.unwrap();
    for protocol in BOTH {
        let endpoint = endpoint(&provider, protocol, Some(KEY));
        let models = endpoint.models().await.unwrap();
        let names: Vec<_> = models.iter().map(|it| it.name.as_str()).collect();
        assert_eq!(names, [FORGETFUL, MODEL, WITHOUT_TOOLS]);
        let long = |known: LongText| match protocol {
            // It says how much its models read.
            Protocol::Claude => LongText::NotTried,
            Protocol::Compatible => known,
        };
        for (model, uses_tools, long_text) in [
            (MODEL, UsesTools::Yes, long(LongText::Kept)),
            (WITHOUT_TOOLS, UsesTools::No, long(LongText::Kept)),
            (FORGETFUL, UsesTools::Yes, long(LongText::Forgotten)),
        ] {
            let context = context_of(&models, model);
            assert_eq!(context.is_some(), protocol == Protocol::Claude);
            let expected = Checked {
                answer: Ok(()),
                uses_tools,
                long_text,
            };
            for any in [0, 7] {
                let checked = check(&endpoint, model, context, any).await;
                assert_eq!(checked, expected, "{protocol:?} {model}");
            }
        }
        let checked = check(&endpoint, "no-such-model", None, 0).await;
        let broken = checked.answer.unwrap_err();
        assert_eq!(broken.trouble, Trouble::ModelUnknown, "{protocol:?}");
        assert_eq!(broken.said.as_deref(), Some("there is no such model"));
        assert_eq!(checked.uses_tools, UsesTools::Unknown);
    }
}

/// What gets there, in both protocols. The SDK has a test of its own in `claude_tests.rs`.
#[tokio::test]
async fn a_provider_gets_no_more_than_it_needs() {
    let provider = MockModels::start().await.unwrap();
    for protocol in BOTH {
        let endpoint = endpoint(&provider, protocol, Some(KEY));
        endpoint.models().await.unwrap();
        check(&endpoint, MODEL, None, 0).await.answer.unwrap();
    }
    let needed = [
        "accept",
        "anthropic-version",
        "authorization",
        "content-length",
        "content-type",
        "host",
        "user-agent",
    ];
    let got = provider.got();
    assert!(got.len() > 6);
    for request in got {
        for (name, value) in &request.headers {
            assert!(needed.contains(&name.as_str()), "{name}: {value:?}");
        }
        assert_eq!(request.headers["user-agent"], "zettel");
        let all = format!("{request:?}").to_lowercase();
        for telling in [std::env::consts::OS, "rust", "stainless"] {
            assert!(!all.contains(telling), "{telling}: {}", request.route);
        }
    }
}

#[tokio::test]
async fn a_key_is_asked_for_where_one_is_needed() {
    let (paid, home) = (
        MockModels::start().await.unwrap(),
        MockModels::start_without_a_key().await.unwrap(),
    );
    for protocol in BOTH {
        for key in [None, Some("another-key-0123456789")] {
            let broken = endpoint(&paid, protocol, key).models().await.unwrap_err();
            assert_eq!(broken.trouble, Trouble::KeyRefused, "{protocol:?} {key:?}");
        }
        let endpoint = endpoint(&home, protocol, None);
        assert_eq!(endpoint.models().await.unwrap().len(), 3);
        check(&endpoint, MODEL, None, 0).await.answer.unwrap();
    }
    let sent = home.got();
    assert!(
        sent.iter()
            .all(|it| !it.headers.contains_key("authorization"))
    );
}

#[tokio::test]
async fn whatever_a_provider_does_there_is_an_end_and_a_word_for_it() {
    let (provider, elsewhere) = (
        MockModels::start().await.unwrap(),
        MockModels::start().await.unwrap(),
    );
    let redirect = Misbehaviour::Redirect(format!("{}/chat/completions", elsewhere.address()));
    for (how, trouble) in [
        (Misbehaviour::Refuse(400), Trouble::Refused),
        (Misbehaviour::Refuse(402), Trouble::NoCredit),
        (Misbehaviour::Refuse(429), Trouble::Busy),
        (Misbehaviour::Refuse(500), Trouble::Refused),
        (redirect, Trouble::BadAnswer),
        (Misbehaviour::Nonsense, Trouble::BadAnswer),
        (Misbehaviour::BreakOff, Trouble::NotReached),
        (Misbehaviour::Endless, Trouble::BadAnswer),
        (Misbehaviour::LongLine, Trouble::BadAnswer),
    ] {
        provider.misbehave(how.clone());
        for protocol in BOTH {
            let endpoint = endpoint(&provider, protocol, Some(KEY));
            let checked = check(&endpoint, MODEL, None, 0);
            let checked = tokio::time::timeout(Duration::from_secs(60), checked);
            let broken = checked.await.unwrap().answer.unwrap_err();
            assert_eq!(broken.trouble, trouble, "{protocol:?} {how:?}");
            let said = format!("{broken:?} {broken} {endpoint:?}");
            assert!(!said.contains(KEY), "{said}");
        }
    }
    assert!(elsewhere.got().is_empty(), "a redirect was followed");
}

/// The mock is on this machine. By the name `localhost` it is found through the lookup, whose addresses the door
/// for providers has looked at.
#[tokio::test]
async fn a_provider_that_was_entered_by_a_name_is_reached_through_the_door() {
    let provider = MockModels::start().await.unwrap();
    for protocol in BOTH {
        let numbered = match protocol {
            Protocol::Claude => provider.origin(),
            Protocol::Compatible => provider.address(),
        };
        let named = numbered.replacen("127.0.0.1", "localhost", 1);
        assert_ne!(named, numbered);
        let address = Address::parse(&named).unwrap();
        let key = ProviderKey::new(KEY.to_owned());
        let endpoint = Endpoint::new(protocol, &address, Some(key)).unwrap();
        check(&endpoint, MODEL, None, 0).await.answer.unwrap();
    }
    assert!(!provider.got().is_empty());
}

/// An answer that sends on is the answer, wherever it sends: to another machine of the own network, or to where a
/// cloud gives out the credentials of this one. Nothing goes there, so the trouble is the answer and not a
/// connection that came to nothing.
#[tokio::test]
async fn a_provider_that_sends_on_is_not_followed_into_the_network() {
    let (provider, elsewhere) = (
        MockModels::start().await.unwrap(),
        MockModels::start().await.unwrap(),
    );
    for to in [
        format!("{}/chat/completions", elsewhere.address()),
        format!("{}/v1/messages", elsewhere.origin()),
        "http://169.254.169.254/latest/meta-data/".to_owned(),
        "http://[fd00:ec2::254]/latest/meta-data/".to_owned(),
    ] {
        provider.misbehave(Misbehaviour::Redirect(to.clone()));
        for protocol in BOTH {
            let endpoint = endpoint(&provider, protocol, Some(KEY));
            let checked = check(&endpoint, MODEL, None, 0);
            let checked = tokio::time::timeout(Duration::from_secs(60), checked);
            let broken = checked.await.unwrap().answer.unwrap_err();
            assert_eq!(broken.trouble, Trouble::BadAnswer, "{protocol:?} {to}");
        }
    }
    assert!(elsewhere.got().is_empty(), "a redirect was followed");
}

#[tokio::test]
async fn a_failure_in_the_middle_is_one() {
    let provider = MockModels::start().await.unwrap();
    provider.misbehave(Misbehaviour::FailInside);
    for (protocol, trouble) in [
        (Protocol::Claude, Trouble::Busy),
        (Protocol::Compatible, Trouble::BadAnswer),
    ] {
        let endpoint = endpoint(&provider, protocol, Some(KEY));
        let broken = check(&endpoint, MODEL, None, 0).await.answer.unwrap_err();
        assert_eq!(broken.trouble, trouble);
        assert_eq!(broken.said.as_deref(), Some("too many ask"));
    }
}

#[tokio::test]
async fn an_older_program_gets_the_name_that_it_knows() {
    let provider = MockModels::start().await.unwrap();
    provider.misbehave(Misbehaviour::OnlyMaxTokens);
    let endpoint = endpoint(&provider, Protocol::Compatible, Some(KEY));
    check(&endpoint, MODEL, None, 0).await.answer.unwrap();
    let asked = provider.got();
    let [first, second, third, ..] = asked.as_slice() else {
        panic!("{asked:?}");
    };
    assert_eq!(first.body["max_completion_tokens"], 2_000);
    assert!(first.body["stream_options"].is_object());
    assert!(second.body["stream_options"].is_null());
    assert_eq!(third.body["max_tokens"], 2_000);
    assert!(third.body["max_completion_tokens"].is_null());
}

#[tokio::test]
async fn nobody_there_is_said_as_that() {
    // A port that was free a moment ago.
    let address = MockModels::start().await.unwrap().address();
    for protocol in BOTH {
        let address = Address::parse(&address).unwrap();
        let endpoint = Endpoint::new(protocol, &address, None).unwrap();
        let broken = endpoint.models().await.unwrap_err();
        assert_eq!(broken, Trouble::NotReached.into(), "{protocol:?}");
    }
}

/// It would be in the header of every request.
#[test]
fn a_key_that_cannot_be_sent_is_refused_at_once() {
    let address = Address::parse("https://api.example.org/v1").unwrap();
    for protocol in BOTH {
        let key = ProviderKey::new("two\nlines".to_owned());
        let refused = Endpoint::new(protocol, &address, Some(key)).unwrap_err();
        assert_eq!(refused, Trouble::KeyRefused.into(), "{protocol:?}");
    }
}
