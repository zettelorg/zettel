use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::*;

fn piece(old: &str, new: &str) -> TextExchange {
    TextExchange {
        old: old.to_owned(),
        new: new.to_owned(),
        all: false,
    }
}

/// What a request without files means.
fn meant_by(said: WriteMarkdown) -> Result<MarkdownWrite, WrongField> {
    match AndFiles::<MarkdownWrite>::try_from(said) {
        Ok(AndFiles { change, files }) => {
            assert_eq!(files, []);
            Ok(change)
        }
        Err(WrongBody::Field(wrong)) => Err(wrong),
        Err(item @ WrongBody::Item { .. }) => panic!("no file was sent: {item:?}"),
    }
}

fn heading(text: &str) -> HeadingWords {
    HeadingWords::try_from(text.to_owned()).unwrap()
}

/// Every mode, and none, with every way to give or leave out the three fields that go with it: there are 32. What is
/// said is one change, or a field that is wrong and that was sent, or the one that is missing.
#[test]
fn whatever_is_said_is_one_change_or_one_wrong_field() {
    let modes = [
        None,
        Some(WriteMode::Append),
        Some(WriteMode::Replace),
        Some(WriteMode::Exchange),
    ];
    let mut wrong = BTreeSet::new();
    let mut count = 0;
    for mode in modes {
        for number in 0..8_u32 {
            let is_said = |bit: u32| number & (1 << bit) != 0;
            let (has_text, has_pieces, has_heading) = (is_said(0), is_said(1), is_said(2));
            let said = WriteMarkdown {
                mode,
                markdown: has_text.then(|| "text".to_owned()),
                heading: has_heading.then(|| heading("# Milk")),
                pieces: has_pieces.then(|| piece("a", "b")).into_iter().collect(),
                files: Vec::new(),
                expected: None,
            };
            let is_right = match (mode, has_text, has_pieces) {
                (Some(WriteMode::Append), true, false) => true,
                // Nothing else goes under a heading.
                (None, true, false) => has_heading,
                (Some(WriteMode::Replace), true, false)
                | (Some(WriteMode::Exchange) | None, false, true) => !has_heading,
                _ => false,
            };
            match meant_by(said.clone()) {
                Ok(write) => {
                    assert!(is_right, "{said:?}");
                    let again = WriteMarkdown::from(write.clone());
                    let meant = if has_text {
                        WriteMode::Append
                    } else {
                        WriteMode::Exchange
                    };
                    assert_eq!(again.mode, Some(mode.unwrap_or(meant)));
                    assert_eq!(meant_by(again), Ok(write));
                    count += 1;
                }
                Err(WrongField { field, message }) => {
                    assert!(!is_right, "{said:?}: {message}");
                    let sent = serde_json::to_value(&said).unwrap();
                    let is_missing = message.starts_with("say ");
                    assert_eq!(sent[field].is_null(), is_missing, "{said:?}: {field}");
                    wrong.insert((field, is_missing));
                }
            }
        }
    }
    assert_eq!(count, 6);
    let fields = [
        ("heading", false),
        ("markdown", false),
        ("markdown", true),
        ("mode", true),
        ("pieces", false),
        ("pieces", true),
    ];
    assert_eq!(wrong, BTreeSet::from(fields));
}

/// Nobody can say what is meant by a text alone, and a wrong guess would take away a whole page.
#[test]
fn a_text_without_a_mode_is_told_the_three_words() {
    let said = serde_json::from_value::<WriteMarkdown>(json!({ "markdown": "x" })).unwrap();
    let wrong = meant_by(said).unwrap_err();
    assert_eq!(wrong.field, "mode");
    for word in ["`append`", "`replace`", "`exchange`"] {
        assert!(wrong.message.contains(word), "{wrong}");
    }
}

#[test]
fn what_a_program_leaves_out_may_be_null_or_not_there() {
    let read = |body: Value| meant_by(serde_json::from_value::<WriteMarkdown>(body).unwrap());
    let exchange = MarkdownWrite::Exchange {
        pieces: vec![piece("a", "b")],
        expected: None,
    };
    let pieces = json!([{ "old": "a", "new": "b", "all": null }]);
    let nulls = json!({ "mode": null, "markdown": null, "heading": null, "pieces": pieces, "files": null, "expected": null });
    assert_eq!(read(nulls), Ok(exchange.clone()));
    let bare = json!({ "pieces": [{ "old": "a", "new": "b" }] });
    assert_eq!(read(bare), Ok(exchange));
    // An empty text is a text: this empties the page. An empty list of pieces says nothing.
    let empty = json!({ "mode": "replace", "markdown": "", "pieces": [] });
    let emptied = MarkdownWrite::Replace {
        markdown: String::new(),
        expected: None,
    };
    assert_eq!(read(empty), Ok(emptied));
    let nothing = json!({ "mode": "exchange", "pieces": [] });
    assert_eq!(read(nothing).unwrap_err().field, "pieces");
}

/// They go with every change of the text, and are enough by themselves to add something. That a page is emptied for them has
/// to be said.
#[test]
fn files_go_with_a_text_or_alone_to_the_end() {
    let read = |mut body: Value| {
        body["files"] = json!([{ "url": "https://example.org/a.png" }]);
        let said = serde_json::from_value::<WriteMarkdown>(body).unwrap();
        AndFiles::<MarkdownWrite>::try_from(said).map_err(|wrong| wrong.field())
    };
    let alone = MarkdownWrite::append(String::new());
    let pieces = json!([{ "old": "a", "new": "![a](file:0)" }]);
    for (body, change) in [
        (json!({}), alone.clone()),
        (json!({ "mode": "append" }), alone),
        (
            json!({ "mode": "replace", "markdown": "x" }),
            MarkdownWrite::Replace {
                markdown: "x".to_owned(),
                expected: None,
            },
        ),
        (
            json!({ "pieces": pieces }),
            MarkdownWrite::Exchange {
                pieces: vec![piece("a", "![a](file:0)")],
                expected: None,
            },
        ),
    ] {
        let read = read(body.clone()).unwrap();
        assert_eq!((read.change, read.files.len()), (change, 1), "{body}");
    }
    let empties = read(json!({ "mode": "replace" }));
    assert_eq!(empties, Err("markdown".to_owned()));
    let nothing = read(json!({ "mode": "exchange" }));
    assert_eq!(nothing, Err("pieces".to_owned()));
    let many = vec![json!({ "url": "https://example.org/a.png" }); SentFile::MAX_FILES + 1];
    let many = serde_json::from_value::<WriteMarkdown>(json!({ "files": many }));
    assert!(many.unwrap_err().to_string().contains("at most 10 files"));
    let many = vec![json!({ "old": "a", "new": "b" }); TextExchange::MAX_PIECES + 1];
    let many = serde_json::from_value::<WriteMarkdown>(json!({ "pieces": many }));
    assert!(many.unwrap_err().to_string().contains("at most 50 pieces"));
}

#[test]
fn a_heading_is_taken_to_the_letter_and_says_something() {
    let read = |text: &str| HeadingWords::try_from(text.to_owned());
    // Not composed: the page may have it as it is here.
    for text in ["## Milk ", "Cafe\u{301}", "a\nb"] {
        assert_eq!(read(text).unwrap().as_str(), text);
    }
    for (text, is_fine) in [
        ("x".repeat(10_000), true),
        ("x".repeat(10_001), false),
        (" \n".to_owned(), false),
        (String::new(), false),
    ] {
        assert_eq!(read(&text).is_ok(), is_fine);
    }
}

#[test]
fn blocks_are_added_somewhere_or_take_the_place_of_all() {
    let read = |body: Value| {
        BodyWrite::try_from(serde_json::from_value::<WriteBody>(body).unwrap())
            .map_err(|wrong| wrong.field)
    };
    let (blocks, expected) = (Vec::new(), None);
    let append = |under| BodyWrite::Append {
        blocks: Vec::new(),
        under,
        expected: None,
    };
    assert_eq!(
        read(json!({ "mode": "append", "blocks": [], "expected": null })),
        Ok(append(None))
    );
    let under = json!({ "mode": "append", "blocks": [], "heading": "Milk" });
    assert_eq!(read(under), Ok(append(Some(heading("Milk")))));
    let all = json!({ "mode": "replace", "blocks": [], "heading": null });
    assert_eq!(read(all), Ok(BodyWrite::Replace { blocks, expected }));
    let nowhere = json!({ "mode": "replace", "blocks": [], "heading": "Milk" });
    assert_eq!(read(nowhere), Err("heading"));
    for bad in [
        json!({ "blocks": [] }),
        json!({ "mode": "exchange", "blocks": [] }),
    ] {
        assert!(
            serde_json::from_value::<WriteBody>(bad.clone()).is_err(),
            "{bad}"
        );
    }
}
