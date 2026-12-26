use zettel_api::{WriteBody, WriteMarkdown};

use super::*;

/// `one` as often as it fits in so many bytes.
fn filled(one: &str, bytes: usize) -> String {
    vec![one; bytes / (one.len() + 1)].join(",")
}

fn paragraph(text: &str) -> String {
    format!(
        r#"{{"mode":"append","blocks":[{{"indent":0,"content":{{"type":"paragraph","text":[{text}]}}}}]}}"#
    )
}

fn blocks(blocks: &str) -> String {
    format!(r#"{{"mode":"replace","expected":null,"blocks":[{blocks}]}}"#)
}

fn table(rows: &str) -> String {
    blocks(&format!(
        r#"{{"indent":0,"content":{{"type":"table","rows":[{rows}]}}}}"#
    ))
}

/// The most that reading it takes at one moment, beside the bytes.
fn peak<T: DeserializeOwned>(json: &str) -> usize {
    let taken = allocation_counter::measure(|| drop(parse::<T>(json.as_bytes())));
    usize::try_from(taken.bytes_max).unwrap()
}

/// Requests of about so many bytes with many values in few of them.
fn hostile_blocks(size: usize) -> Vec<(&'static str, String)> {
    let mark = r#"{"type":"bold"}"#;
    let marked = |marks: String| format!(r#"{{"type":"text","text":"a","marks":[{marks}]}}"#);
    let some = marked(filled(mark, 3_000));
    let cell = r#"{"kind":"data","columns":1,"rows":1,"text":[]}"#;
    let sentence = "some words ".repeat(8);
    let sentence = format!(
        r#"{{"indent":0,"content":{{"type":"paragraph","text":[{{"type":"text","text":"{sentence}","marks":[]}}]}}}}"#
    );
    let long = "a".repeat(size);
    let long = format!(r#"{{"type":"text","text":"{long}","marks":[]}}"#);
    let breaks = filled(r#"{"type":"line_break"}"#, size);
    let empty = filled(r#"{"type":"text","text":"","marks":[]}"#, size);
    let dividers = filled(r#"{"indent":0,"content":{"type":"divider"}}"#, size);
    let cells = format!(r#"{{"cells":[{}]}}"#, filled(cell, size));
    vec![
        ("line breaks", paragraph(&breaks)),
        (
            "one letter with all marks",
            paragraph(&marked(filled(mark, size))),
        ),
        ("letters with many marks", paragraph(&filled(&some, size))),
        ("empty texts", paragraph(&empty)),
        ("dividers", blocks(&dividers)),
        ("cells", table(&cells)),
        ("rows", table(&filled(r#"{"cells":[]}"#, size))),
        ("sentences", blocks(&filled(&sentence, size))),
        ("numbers for blocks", blocks(&filled("1", size))),
        ("lists for blocks", blocks(&filled("[]", size))),
        ("nothing that is known", blocks(&filled("{}", size))),
        ("one long text", paragraph(&long)),
    ]
}

fn hostile_markdown(size: usize) -> Vec<(&'static str, String)> {
    let lines = "a\\n".repeat(size / 3);
    let pieces = filled(r#"{"old":"a","new":"b"}"#, size);
    let version = "0".repeat(64);
    vec![
        (
            "Markdown",
            format!(r#"{{"mode":"append","markdown":"{lines}"}}"#),
        ),
        (
            "pieces",
            format!(r#"{{"mode":"exchange","expected":"{version}","pieces":[{pieces}]}}"#),
        ),
    ]
}

fn expect_enough<T: DeserializeOwned>(all: Vec<(&'static str, String)>) {
    for (what, json) in all {
        let (taken, said) = (
            peak::<T>(&json) + json.len(),
            weigh_request(json.as_bytes()),
        );
        println!("{what}: {} KiB of {}", taken >> 10, said >> 10);
        assert!(taken <= said, "{what}: {taken} of {said}");
    }
}

/// Whoever claims memory before anything is read has to know what that takes at most. A list has twice the room that
/// it needs when it has just grown, so this looks at several sizes.
#[test]
fn reading_a_text_takes_no_more_than_was_claimed_for_it() {
    for size in [600 << 10, 800 << 10, 1_100 << 10] {
        expect_enough::<WriteBody>(hostile_blocks(size));
        expect_enough::<WriteMarkdown>(hostile_markdown(size));
    }
}
