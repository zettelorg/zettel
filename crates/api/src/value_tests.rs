use serde_json::json;

use super::*;

#[test]
fn a_number_comes_back_as_it_was_sent() {
    // A sample of all bit patterns, spread by a multiplier that visits every one of them in the end.
    let mut bits: u64 = 0x9E37_79B9_7F4A_7C15;
    for _ in 0..20_000 {
        bits = bits.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let Ok(number) = CellNumber::try_from(f64::from_bits(bits)) else {
            continue;
        };
        let sent = serde_json::to_string(&number).unwrap();
        let read: CellNumber = serde_json::from_str(&sent).unwrap();
        assert_eq!(
            f64::from(read).to_bits(),
            f64::from(number).to_bits(),
            "{sent}"
        );
    }
}

#[test]
fn what_json_cannot_say_is_no_number() {
    for wrong in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(CellNumber::try_from(wrong), Err(NotFinite));
    }
    assert!(serde_json::from_value::<CellNumber>(json!("1")).is_err());
    let zero = CellNumber::try_from(-0.0).unwrap();
    assert_eq!(serde_json::to_string(&zero).unwrap(), "0.0");
}

#[test]
fn a_text_has_lines_and_no_empty_one() {
    assert!(CellText::try_from("one\n\ttwo".to_owned()).is_ok());
    assert!(CellText::try_from(String::new()).is_err());
    assert!(CellText::try_from("a\u{0}b".to_owned()).is_err());
    assert!(CellText::try_from("a".repeat(2001)).is_err());
}

/// What was written on Windows, or pasted from there, ends its lines with two characters.
#[test]
fn a_line_ends_however_it_was_written() {
    let text = CellText::try_from("one\r\ntwo\rthree\n".to_owned()).unwrap();
    assert_eq!(text.as_str(), "one\ntwo\nthree");
}

/// A cell with a text shows something: "is not empty" would find one that looks empty otherwise.
#[test]
fn a_text_shows_something() {
    for unseen in ["\u{200b}", "\u{200b}\n\u{feff}", "\u{2060}\t\u{ad}"] {
        assert!(CellText::try_from(unseen.to_owned()).is_err(), "{unseen:?}");
    }
    // Beside something that is seen they are part of the text, as a joiner in an emoji is.
    assert!(CellText::try_from("a\u{200d}b".to_owned()).is_ok());
    // A mark by itself is seen.
    assert!(CellText::try_from("\u{301}".to_owned()).is_ok());
}

#[test]
fn white_space_around_a_text_is_removed() {
    let text = CellText::try_from(" \n one\n\ttwo \n".to_owned()).unwrap();
    assert_eq!(text.as_str(), "one\n\ttwo");
    assert!(CellText::try_from(" \n".to_owned()).is_err());
}

fn said(json: serde_json::Value) -> Result<SaidValue, serde_json::Error> {
    serde_json::from_value(json)
}

#[test]
fn a_value_is_said_in_one_plain_word() {
    for value in [
        json!(true),
        json!(2.5),
        json!("Doing"),
        json!(["Ana", "Ben"]),
        json!([]),
        json!(""),
    ] {
        let read = said(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(read).unwrap(), value);
    }
    let three = CellNumber::try_from(3.0).unwrap();
    assert_eq!(said(json!(3)).unwrap(), SaidValue::Number(three));
    assert_eq!(
        said(json!(-3)).unwrap(),
        SaidValue::Number(CellNumber::try_from(-3.0).unwrap())
    );
}

#[test]
fn whoever_sends_what_is_no_value_is_told_what_is_one() {
    for (wrong, words) in [
        (json!(null), "take the value away"),
        (json!({ "text": "Doing" }), WHAT_A_VALUE_IS),
        (json!("a".repeat(2049)), "at most 2048"),
        (json!(vec!["a"; 101]), "at most 100"),
    ] {
        let refused = said(wrong).unwrap_err().to_string();
        assert!(refused.contains(words), "{refused}");
    }
}

#[test]
fn nothing_is_said_in_two_ways() {
    let nothing = [json!(""), json!(" "), json!([])].map(|it| said(it).unwrap());
    assert!(nothing.iter().all(SaidValue::is_none));
    assert!(
        nothing
            .iter()
            .all(|it| it.listed().is_some_and(<[_]>::is_empty))
    );
    assert!(!said(json!(false)).unwrap().is_none());
    assert_eq!(
        said(json!("Ana")).unwrap().listed(),
        Some(&["Ana".to_owned()][..])
    );
    assert_eq!(said(json!(1)).unwrap().listed(), None);
}

fn read(body: serde_json::Value) -> Result<Vec<ValueEdit>, WrongField> {
    serde_json::from_value::<ChangeValues>(body).unwrap().read()
}

#[test]
fn a_property_is_set_or_changed_and_not_both() {
    let edits = read(json!({
        "values": { "Status": "Doing" },
        "add": { "Who": "me" },
        "remove": { "Who": ["Ana"] },
        "expected": { "Status": "Waiting" },
    }));
    let [status, who] = <[_; 2]>::try_from(edits.unwrap()).unwrap();
    assert_eq!(
        (status.property.as_str(), status.field()),
        ("Status", "values")
    );
    assert_eq!(status.expected, Some(SaidValue::Text("Waiting".to_owned())));
    let (add, remove) = (vec!["me".to_owned()], vec!["Ana".to_owned()]);
    assert_eq!(who.change, ValueChange::Adjust { add, remove });
    let many: ValuesByName = (0..101)
        .map(|n| (n.to_string(), SaidValue::none()))
        .collect();
    for (wrong, field) in [
        (json!({}), "values"),
        (json!({ "values": null, "add": {} }), "values"),
        (
            json!({ "values": { "Who": [] }, "add": { "Who": "me" } }),
            "values",
        ),
        (
            json!({ "values": { "Who": [] }, "expected": { "Whom": "me" } }),
            "expected",
        ),
        (json!({ "add": { "Effort": 3 } }), "add"),
        (json!({ "values": { " ": 3 } }), "values"),
        (json!({ "add": { " ": "me" } }), "add"),
        (json!({ "add": { " ": [] } }), "add"),
        (json!({ "remove": { " ": "me" } }), "remove"),
        (json!({ "values": many }), "values"),
        (json!({ "remove": many }), "remove"),
    ] {
        assert_eq!(read(wrong.clone()).unwrap_err().field, field, "{wrong}");
    }
}

/// Sent back as it is, it puts everything back that nobody has changed since.
#[test]
fn what_was_there_is_a_request() {
    let (mut were, property) = (ValuesWere::default(), PropertyId::generate());
    assert_eq!(were.clone().if_any(), None);
    were.note(property, SaidValue::none(), SaidValue::Ticked(true));
    let request: ChangeValues =
        serde_json::from_value(serde_json::to_value(were).unwrap()).unwrap();
    let [edit] = <[_; 1]>::try_from(request.read().unwrap()).unwrap();
    assert_eq!(edit.change, ValueChange::Set(SaidValue::none()));
    assert_eq!(edit.expected, Some(SaidValue::Ticked(true)));
}
