use serde_json::json;
use zettel_ai_mock::{KEY, MODEL, Misbehaviour, MockModels, Step};

use super::*;
use crate::took::{Meter, Piece};
use crate::{Address, Endpoint, Protocol, ProviderKey, Trouble};

const BOTH: [Protocol; 2] = [Protocol::Claude, Protocol::Compatible];

fn endpoint(provider: &MockModels, protocol: Protocol) -> Endpoint {
    let address = match protocol {
        Protocol::Claude => provider.origin(),
        Protocol::Compatible => provider.address(),
    };
    let address = Address::parse(&address).unwrap();
    let key = ProviderKey::new(KEY.to_owned());
    Endpoint::new(protocol, &address, Some(key)).unwrap()
}

fn tools() -> Vec<Tool> {
    let of = |field: &str, kind: &str| json!({ "type": "object", "properties": { field: { "type": kind } } });
    vec![
        Tool {
            name: "search_pages",
            about: "Finds pages.",
            input: of("words", "string"),
        },
        Tool {
            name: "read_page",
            about: "Reads a page.",
            input: of("page", "integer"),
        },
    ]
}

fn chat<'a>(said: &'a [Said<'a>], tools: &'a [Tool]) -> Chat<'a> {
    Chat {
        model: MODEL,
        system: Some("You answer from pages."),
        said,
        tools,
        calls: Calls::Allowed,
        most_tokens: 4_000,
    }
}

fn result(call: &Call, text: &str) -> [CallResult; 1] {
    [CallResult {
        id: call.id.clone(),
        text: text.to_owned(),
        went: Went::Well,
    }]
}

/// From the question over two calls to the answer, as whoever runs the tools does it.
#[tokio::test]
async fn a_model_looks_things_up_and_answers_in_both_protocols() {
    let provider = MockModels::start().await.unwrap();
    let tools = tools();
    for protocol in BOTH {
        let endpoint = endpoint(&provider, protocol);
        let mut nothing = |piece: Piece<'_>| {
            assert!(
                !matches!(piece, Piece::Text(_)),
                "something is said before anything was looked up"
            );
        };
        let earlier = [Said::Question("Who?"), Said::Answer("Ana.")];
        let question = Said::Question("When is the rent due?");
        let asked = [earlier[0], earlier[1], question];
        let first = endpoint.chat(&chat(&asked, &tools), &mut nothing).await;
        let first = first.unwrap();
        assert_eq!(first.end, End::Calls);
        let [search] = first.calls() else {
            panic!("{first:?}");
        };
        assert_eq!(search.name, "search_pages");
        assert_eq!(search.input, json!({ "words": "When is the rent due?" }));

        let found = result(search, "[[s7]] Rent");
        let mut said = asked.to_vec();
        said.extend([Said::Round(&first.round), Said::Results(&found)]);
        let second = endpoint.chat(&chat(&said, &tools), &mut nothing).await;
        let second = second.unwrap();
        assert_eq!(second.calls()[0].input, json!({ "page": 7 }));

        let read = result(&second.calls()[0], "[[s7]] Rent\n\nOn the third.");
        said.extend([Said::Round(&second.round), Said::Results(&read)]);
        let mut pieces = Vec::new();
        let mut hear = |piece: Piece<'_>| {
            if let Piece::Text(text) = piece {
                pieces.push(text.to_owned());
            }
        };
        let last = endpoint.chat(&chat(&said, &tools), &mut hear).await;
        let last = last.unwrap();
        assert_eq!(last.end, End::Done);
        assert_eq!(last.text(), "Your page says: On the third. [[s7]]");
        assert!(pieces.len() > 2, "{pieces:?}");
        assert_eq!(pieces.concat(), last.text());
        let used = last.used.unwrap();
        assert_eq!((used.input, used.cached, used.output), (9, 0, 4));

        // The next one begins with all that this one had, so that a provider can keep it.
        let got = provider.got();
        let before = got[got.len() - 2].body["messages"].as_array().unwrap();
        let now = got[got.len() - 1].body["messages"].as_array().unwrap();
        assert_eq!(now[..before.len()], before[..], "{protocol:?}");
        assert_eq!(
            got[got.len() - 1].body["tools"],
            got[got.len() - 2].body["tools"]
        );
    }
}

#[tokio::test]
async fn a_model_that_may_call_nothing_answers() {
    let provider = MockModels::start().await.unwrap();
    let tools = tools();
    for protocol in BOTH {
        let said = [Said::Question("When?")];
        let chat = Chat {
            calls: Calls::NotNow,
            ..chat(&said, &tools)
        };
        let heard = endpoint(&provider, protocol).chat(&chat, &mut |_| {}).await;
        assert_eq!(heard.unwrap().end, End::Done, "{protocol:?}");
        assert!(provider.got().pop().unwrap().body["tools"].is_array());
    }
}

/// Providers refuse a request that says which tool is to be called and names none.
#[tokio::test]
async fn whoever_has_no_tools_says_nothing_of_them() {
    let provider = MockModels::start().await.unwrap();
    for protocol in BOTH {
        let said = [Said::Question("When?")];
        let chat = Chat {
            calls: Calls::NotNow,
            ..chat(&said, &[])
        };
        let heard = endpoint(&provider, protocol).chat(&chat, &mut |_| {}).await;
        assert_eq!(heard.unwrap().end, End::Done, "{protocol:?}");
        let body = provider.got().pop().unwrap().body;
        assert!(body["tools"].is_null() && body["tool_choice"].is_null());
    }
}

#[tokio::test]
async fn each_end_is_told_from_the_others() {
    let provider = MockModels::start().await.unwrap();
    for protocol in BOTH {
        for (step, end, text) in [
            (Step::Say("All of it".to_owned()), End::Done, "All of it"),
            (Step::CutOff("Half of".to_owned()), End::CutOff, "Half of"),
            (Step::Decline, End::Declined, ""),
        ] {
            provider.script([step]);
            let said = [Said::Question("When?")];
            let heard = endpoint(&provider, protocol)
                .chat(&chat(&said, &[]), &mut |_| {})
                .await
                .unwrap();
            assert_eq!((heard.end, heard.text()), (end, text), "{protocol:?}");
        }
    }
}

/// What came before the failure was heard, and is no answer.
#[tokio::test]
async fn an_answer_that_breaks_off_was_heard_and_fails() {
    let provider = MockModels::start().await.unwrap();
    for (how, trouble) in [
        (Misbehaviour::BreakOff, Trouble::NotReached),
        (Misbehaviour::Refuse(413), Trouble::TooLong),
        (Misbehaviour::Refuse(429), Trouble::Busy),
        (Misbehaviour::Nonsense, Trouble::BadAnswer),
    ] {
        provider.misbehave(how.clone());
        for protocol in BOTH {
            let said = [Said::Question("When?")];
            let endpoint = endpoint(&provider, protocol);
            let heard = endpoint.chat(&chat(&said, &[]), &mut |_| {}).await;
            assert_eq!(heard.unwrap_err().trouble, trouble, "{protocol:?} {how:?}");
        }
    }
}

/// The kind of a connection was changed while a question was being answered.
#[tokio::test]
async fn what_one_kind_of_provider_wrote_goes_on_to_the_other() {
    let provider = MockModels::start().await.unwrap();
    let tools = tools();
    for (from, to) in [(BOTH[0], BOTH[1]), (BOTH[1], BOTH[0])] {
        let asked = [Said::Question("When?")];
        let first = endpoint(&provider, from);
        let first = first
            .chat(&chat(&asked, &tools), &mut |_| {})
            .await
            .unwrap();
        let found = result(&first.calls()[0], "Nothing was found.");
        let said = [asked[0], Said::Round(&first.round), Said::Results(&found)];
        let next = endpoint(&provider, to);
        let next = next.chat(&chat(&said, &tools), &mut |_| {}).await.unwrap();
        assert_eq!(next.end, End::Done, "{from:?} to {to:?}");
        let body = provider.got().pop().unwrap().body.to_string();
        assert!(body.contains("search_pages") && body.contains(&first.calls()[0].id));
    }
}

#[test]
fn nothing_of_what_was_said_is_shown_by_debug() {
    let call = Call {
        id: "1".to_owned(),
        name: "search_pages".to_owned(),
        input: json!({ "words": "a secret" }),
    };
    let round = Round {
        text: "a secret".to_owned(),
        calls: vec![call.clone()],
        native: Native::Compatible(compatible::Extra::default()),
    };
    let shown = format!("{:?} {round:?}", result(&call, "a secret"));
    assert!(!shown.contains("secret"), "{shown}");
    assert_eq!(round.weight(), 40);
}

/// A model on which an answer as long as a question may have is too long. The check asks for less, and says that it works.
#[tokio::test]
async fn a_model_that_writes_less_answers_with_as_much_as_it_may() {
    let provider = MockModels::start().await.unwrap();
    for most in [8_192, 1_500] {
        provider.misbehave(Misbehaviour::AtMost(most));
        for protocol in BOTH {
            let said = [Said::Question("When?")];
            let chat = Chat {
                most_tokens: 16_000,
                ..chat(&said, &[])
            };
            let heard = endpoint(&provider, protocol).chat(&chat, &mut |_| {}).await;
            let heard = heard.unwrap();
            assert_eq!(
                (heard.end, heard.most_tokens),
                (End::Done, most),
                "{protocol:?}"
            );
        }
    }
}

/// It began to answer and broke, before anybody saw a word: what it had read is paid for.
#[tokio::test]
async fn what_a_call_took_is_known_also_when_nothing_was_shown() {
    let provider = MockModels::start().await.unwrap();
    for (how, has_begun) in [
        (Misbehaviour::FailInside, true),
        (Misbehaviour::BreakOff, true),
        (Misbehaviour::Refuse(429), false),
    ] {
        provider.misbehave(how.clone());
        for protocol in BOTH {
            let meter = Meter::default();
            let said = [Said::Question("When?")];
            let mut hear = |piece: Piece<'_>| meter.hear(piece);
            let endpoint = endpoint(&provider, protocol);
            let broken = endpoint.chat(&chat(&said, &[]), &mut hear).await;
            assert!(broken.is_err());
            assert_eq!(meter.took(100).is_some(), has_begun, "{protocol:?} {how:?}");
        }
    }
}

#[test]
fn thinking_weighs_as_much_as_what_is_shown() {
    let of = |extra| Round {
        text: "On the third.".to_owned(),
        calls: Vec::new(),
        native: Native::Compatible(extra),
    };
    let thought = compatible::Extra::thinking("x".repeat(3_000));
    assert_eq!(of(thought).weight(), 3_013);
}
