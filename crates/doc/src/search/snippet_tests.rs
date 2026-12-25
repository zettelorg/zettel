use super::*;
use crate::search::{BlockKind, LastWord, ParsedQuery, parse_query};

fn query(input: &str) -> SearchQuery {
    match parse_query(input, LastWord::InProgress) {
        ParsedQuery::Search(query) => query,
        ParsedQuery::Nothing(reason) => panic!("{input}: {reason:?}"),
    }
}

fn block(text: &str) -> Block<'_> {
    Block {
        kind: BlockKind::Text,
        text,
    }
}

/// The text with highlights in brackets.
fn show_segments(segments: &[Segment]) -> String {
    segments
        .iter()
        .map(|segment| match segment.emphasis {
            Emphasis::Plain => segment.text.clone(),
            Emphasis::Highlighted => format!("[{}]", segment.text),
        })
        .collect()
}

/// The snippet with ellipses at elided edges.
fn show(snippet: &Snippet) -> String {
    let mark = |edge| if edge == Edge::Elided { "…" } else { "" };
    let text = show_segments(&snippet.segments);
    format!("{}{text}{}", mark(snippet.start), mark(snippet.end))
}

fn snippet(text: &str, input: &str, width: usize) -> String {
    show(&build_snippet(
        &[block(text)],
        &query(input),
        SnippetWidth::new(width),
    ))
}

#[test]
fn highlights_the_original_text() {
    for (text, input, expected) in [
        ("Two CAFÉS here", "cafe", "Two [CAFÉS] here"),
        ("Die Straße.", "strasse", "Die [Straße]."),
        ("He runs, was running", "run ", "He [runs], was [running]"),
        (
            "He runs, was running",
            "\"running\"",
            "He runs, was [running]",
        ),
        ("Jon’s don’t", "jon dont", "[Jon]’s [don’t]"),
        (
            "a full-text full text",
            "full-text",
            "a [full-text] [full text]",
        ),
        ("今日は東京都へ", "東京都", "今日は[東京都]へ"),
        ("ｶﾞｷの犬", "犬 ガキ", "[ｶﾞｷ]の[犬]"),
        ("犬小屋", "犬", "[犬]小屋"),
        ("search runs", "search -runs", "[search] runs"),
        ("the user_name", "username", "the [user_name]"),
        ("the username", "user_name", "the [username]"),
        ("call getUserName", "name", "call [getUserName]"),
        ("my wifi", "wi-fi", "my [wifi]"),
        ("at 10.0.0.12.", "10.0.0.1", "at [10.0.0.12]."),
        ("วันที่\u{200B}นี่", "ที่นี่", "วัน[ที่\u{200B}นี่]"),
    ] {
        assert_eq!(snippet(text, input, 200), expected, "{input}");
    }
}

#[test]
fn prefers_the_window_with_the_most_different_words() {
    let filler = "lorem ipsum dolor sit amet ".repeat(10);
    let text = format!("alpha alpha alpha {filler} alpha near beta {filler}");
    assert_eq!(
        snippet(&text, "alpha beta", 40),
        "…amet  [alpha] near [beta] lorem ipsum…"
    );
}

#[test]
fn starts_at_the_beginning_without_a_match() {
    let text = "One two three four five six seven eight nine ten";
    assert_eq!(
        snippet(text, "missing", 40),
        "One two three four five six seven eight…"
    );
    assert_eq!(snippet("", "missing", 40), "");
}

#[test]
fn uses_the_whole_width_at_the_end_of_the_text() {
    let text = "One two three four five six seven eight nine ten";
    assert_eq!(
        snippet(text, "ten ", 40),
        "…three four five six seven eight nine [ten]"
    );
}

#[test]
fn cuts_unspaced_text_between_characters() {
    assert_eq!(
        snippet(&"かな".repeat(100), "東京", 40),
        format!("{}…", "かな".repeat(20))
    );
    assert_eq!(
        snippet(&"👩‍👩‍👧".repeat(30), "x", 42),
        format!("{}…", "👩‍👩‍👧".repeat(8))
    );
}

#[test]
fn clips_a_phrase_longer_than_the_snippet() {
    let words = "word ".repeat(30);
    assert_eq!(
        snippet(&words, &format!("\"{words}\""), 40),
        "[word word word word word word word word]…"
    );
}

#[test]
fn highlights_titles() {
    let show = |title, input| show_segments(&highlight_title(title, &query(input)));
    assert_eq!(show("😀 Größe: 東京", "grosse 東"), "😀 [Größe]: [東]京");
    assert_eq!(show("Größe", "missing"), "Größe");
    assert_eq!(show("", "missing"), "");
}

#[test]
fn phrases_do_not_match_across_blocks() {
    let body = ["full", "text and", "full text"].map(block);
    let snippet = build_snippet(&body, &query("\"full text\""), SnippetWidth::default());
    assert_eq!(show(&snippet), "full\ntext and\n[full text]");
}

#[test]
fn reads_a_bounded_part_of_the_page() {
    let filler = "lorem ipsum ".repeat(6_000);
    let early = build_snippet(&[block(&filler)], &query("needle"), SnippetWidth::new(40));
    assert_eq!(show(&early), "lorem ipsum lorem ipsum lorem ipsum…");
    let late = format!("{filler}needle");
    assert_eq!(snippet(&late, "needle", 40), show(&early));
}

#[test]
fn confirmed_matches_show_where_they_are() {
    let filler = "lorem ipsum ".repeat(50_000);
    let body = [block(&filler), block("a sharp needle here"), block(&filler)];
    let confirm = |input| {
        let width = SnippetWidth::new(40);
        confirm_match("Haystack", &body, &query(input), width).map(|found| show(&found))
    };
    assert_eq!(
        confirm("haystack \"sharp needle\"").as_deref(),
        Some("…ipsum \na [sharp needle] here\nlorem ipsum…")
    );
    assert_eq!(confirm("\"needle sharp\""), None);
    assert_eq!(confirm("needle -\"sharp needle\""), None);
    assert!(confirm("needle -\"needle sharp\"").is_some());
}
