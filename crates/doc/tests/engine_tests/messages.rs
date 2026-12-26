//! The messages of y-websocket, against frames that y-protocols made.

use zettel_doc::engine::{
    Awareness, AwarenessEntry, AwarenessUpdate, DocEngine, MAX_SAFE_INTEGER, Message, MessageError,
    MessageLimits, MessagePart, WireError,
};

use crate::crafted::Bytes;
use crate::documents::{apply, client, empty, loaded};
use crate::fixtures::Fixture;
use crate::plain_text::PlainText as _;

fn decode(frame: &[u8]) -> Result<Message<'_>, MessageError> {
    Message::decode(frame, &MessageLimits::default())
}

#[test]
fn every_message_is_read_and_written_as_the_browser_does() {
    let fixture = Fixture::load("messages");
    let state = r#"{"user":{"name":"Ünï 🔥"},"cursor":null}"#.to_owned();
    let present = AwarenessEntry::new(client(9), 1, Some(state)).unwrap();
    let gone = AwarenessEntry::new(client(9), 2, None).unwrap();
    let awareness = |entry| {
        Message::Awareness(AwarenessUpdate {
            entries: vec![entry],
        })
    };
    for (name, expected) in [
        ("update", Message::Update(fixture.one("edit"))),
        ("awareness", awareness(present)),
        ("awareness-gone", awareness(gone)),
    ] {
        let frame = fixture.one(name);
        assert_eq!(decode(frame).unwrap(), expected, "{name}");
        assert_eq!(expected.encode(), frame, "{name}");
    }
}

/// The sync steps of y-websocket carry merged differences, which do not tell who deleted what.
#[test]
fn sync_steps_are_refused() {
    let fixture = Fixture::load("messages");
    for (name, step) in [("step-1", 0), ("step-2", 1)] {
        let what = "sync message";
        let expected = WireError::UnknownTag { what, tag: step };
        assert_eq!(decode(fixture.one(name)), Err(expected.into()));
    }
}

/// A new page view sends its state vector and gets what it lacks.
#[test]
fn a_difference_brings_a_browser_up_to_date() {
    let fixture = Fixture::load("messages");
    let server = loaded(Some(fixture.one("full")), &[]);
    let mut browser = empty(2);
    let difference = server.diff(&browser.state_vector().unwrap()).unwrap();
    let _ = apply(&mut browser, &difference);
    assert_eq!(browser.tree().unwrap().plain_text(), "hi");
    assert_eq!(browser.state_vector().unwrap(), fixture.one("state-vector"));
}

#[test]
fn our_own_messages_pass_through() {
    let frame = [100, b'{', b'}'];
    let message = decode(&frame).unwrap();
    assert_eq!(
        message,
        Message::Other {
            kind: 100,
            body: b"{}"
        }
    );
    assert_eq!(message.encode(), frame);
}

#[test]
fn a_message_must_end_where_it_says() {
    let fixture = Fixture::load("messages");
    for name in ["update", "awareness"] {
        let mut frame = fixture.one(name).to_vec();
        for len in 0..frame.len() {
            assert!(decode(&frame[..len]).is_err(), "{name} cut to {len}");
        }
        frame.push(0);
        let error = decode(&frame).unwrap_err();
        assert_eq!(error, WireError::TrailingBytes(1).into(), "{name}");
    }
    let unknown = decode(&[0, 3, 0]).unwrap_err();
    assert!(matches!(
        unknown,
        MessageError::Malformed(WireError::UnknownTag { tag: 3, .. })
    ));
}

#[test]
fn a_message_must_not_be_too_large_for_its_kind() {
    let limits = MessageLimits {
        update_bytes: 4,
        awareness_bytes: 2,
        other_bytes: 1,
    };
    for (kind, part, max) in [
        (&[0, 2][..], MessagePart::Update, 4),
        (&[1], MessagePart::Awareness, 2),
    ] {
        let frame = |len: usize| {
            let bytes = Bytes::default().raw(kind).uint(len as u64);
            bytes.raw(&vec![0; len]).0
        };
        let too_large = Message::decode(&frame(max + 1), &limits).unwrap_err();
        let bytes = max + 1;
        let what = part;
        assert_eq!(too_large, MessageError::TooLarge { what, bytes, max });
        let largest = frame(max);
        let fits = Message::decode(&largest, &limits);
        assert!(!matches!(fits, Err(MessageError::TooLarge { .. })));
    }
    assert!(Message::decode(&[100, 1], &limits).is_ok());
    let too_large = Message::decode(&[100, 1, 1], &limits).unwrap_err();
    let what = MessagePart::Other;
    let (bytes, max) = (2, 1);
    assert_eq!(too_large, MessageError::TooLarge { what, bytes, max });
}

fn states(entries: &[(u64, u64, &str)]) -> Vec<u8> {
    let count = Bytes::default().uint(entries.len() as u64);
    let entries = entries.iter().fold(count, |bytes, (client, clock, state)| {
        bytes.uints([*client, *clock]).text(state)
    });
    entries.0
}

/// Browsers call `JSON.parse` on every state they get, and one that fails breaks them all.
#[test]
fn a_state_that_browsers_cannot_read_is_refused() {
    for state in ["", "{", "{}x", "1", "\"a\"", "[]", "undefined"] {
        let error = AwarenessUpdate::decode(&states(&[(1, 1, state)])).unwrap_err();
        assert!(matches!(error, WireError::InvalidJson(_)), "{state}");
        assert!(AwarenessEntry::new(client(1), 1, Some(state.to_owned())).is_err());
    }
    let too_large = AwarenessEntry::new(client(1), MAX_SAFE_INTEGER + 1, None);
    assert_eq!(too_large, Err(WireError::NumberTooLarge));
    let twice = states(&[(1, 1, "{}"), (1, 2, "{}")]);
    assert_eq!(
        AwarenessUpdate::decode(&twice),
        Err(WireError::DuplicateClient(1))
    );
    // It says there are 2^50 clients, and then nothing.
    let huge = Bytes::default().uint(1 << 50).0;
    assert_eq!(
        AwarenessUpdate::decode(&huge),
        Err(WireError::UnexpectedEnd)
    );
}

#[test]
fn the_newest_state_of_each_client_counts() {
    let entry = |id, clock, state: Option<&str>| {
        AwarenessEntry::new(client(id), clock, state.map(str::to_owned)).unwrap()
    };
    let mut present = Awareness::default();
    assert!(!present.apply(entry(1, 5, None)), "nobody was there");
    assert!(present.apply(entry(1, 5, Some(r#"{"a":1}"#))));
    assert!(!present.apply(entry(1, 5, Some(r#"{"a":2}"#))), "not newer");
    assert!(!present.apply(entry(1, 4, None)), "older");
    assert!(present.apply(entry(2, 1, Some("{}"))));
    assert_eq!(present.everyone().entries.len(), 2);

    // Leaving needs no newer clock, by the rules of y-protocols, and a state that was still under
    // way does not bring anybody back.
    assert!(present.apply(entry(1, 5, None)));
    assert!(!present.apply(entry(1, 5, Some(r#"{"a":1}"#))));
    assert!(!present.apply(entry(1, 6, None)), "nobody was there");
    let farewell = present.remove(client(2)).unwrap();
    assert_eq!(farewell.entries, [entry(2, 1, None)]);
    assert_eq!(present.remove(client(2)), None);
    assert!(!present.apply(entry(2, 1, Some("{}"))));
    assert_eq!(present.everyone(), AwarenessUpdate::default());
    assert!(
        present.apply(entry(2, 2, Some("{}"))),
        "back with a newer one"
    );
    assert_eq!(present.everyone().entries.len(), 1);
}
