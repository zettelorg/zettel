use super::*;
use crate::search::{LastWord, ParsedQuery, parse_query};

fn query(input: &str) -> SearchQuery {
    match parse_query(input, LastWord::InProgress) {
        ParsedQuery::Search(query) => query,
        ParsedQuery::Nothing(reason) => panic!("{input}: {reason:?}"),
    }
}

/// The text with highlights in brackets and ellipses at elided edges.
fn show(snippet: &Snippet<'_>) -> String {
    let mark = |edge| if edge == Edge::Elided { "…" } else { "" };
    let text: String = snippet
        .segments()
        .iter()
        .map(|segment| match segment.emphasis {
            Emphasis::Plain => segment.text.to_owned(),
            Emphasis::Highlighted => format!("[{}]", segment.text),
        })
        .collect();
    format!("{}{text}{}", mark(snippet.start), mark(snippet.end))
}

fn snippet(text: &str, input: &str, width: usize) -> String {
    show(&build_snippet(
        text,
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
    let text = "かな".repeat(100);
    let snippet = build_snippet(&text, &query("東京"), SnippetWidth::new(40));
    assert_eq!(snippet.text, "かな".repeat(20));
    let family = "👩‍👩‍👧".repeat(30);
    let snippet = build_snippet(&family, &query("x"), SnippetWidth::new(42));
    assert_eq!(snippet.text, "👩‍👩‍👧".repeat(8));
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
    let title = "Größe: 東京";
    assert_eq!(highlight(title, &query("grosse 東")), [0..7, 9..12]);
}
