//! Properties of the search analyzer that must hold for any input.

use std::ops::ControlFlow;

use proptest::prelude::*;

use super::lexeme::Lexeme;
use super::matcher::Matcher;
use super::query::{Operand, Phrase, Step};
use super::testing::block;
use super::token::MAX_WORD_BYTES;
use super::{
    Block, Emphasis, LastWord, PageToken, ParsedQuery, SearchQuery, Segment, SnippetWidth,
    build_snippet, kin_tokens, page_tokens, parse_query, stem_tokens, title_words,
};

/// Few words, so that sequences of them come up by chance.
const VOCABULARY: &[&str] = &[
    "run",
    "running",
    "runs",
    "Café",
    "user_name",
    "username",
    "getUserName",
    "user",
    "name",
    "wi-fi",
    "wifi",
    "10.0.0.1",
    "10.0.0.12",
    "10",
    "0",
    "1",
    "2026-12-25",
    "12",
    "東京都",
    "東京",
    "都",
    "학교에서",
    "학교",
    "ที่นี่",
    "the",
    "to-do",
    "todo",
    "a",
    "don't",
    "Jon's",
    "книга",
    "книги",
];

/// Any text, with more of what is likely to cause trouble than chance would give.
fn any_text() -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        any::<String>(),
        "[ '\"\\\\:*&|!<>()~%_,.\\-\u{0}\n]{1,6}",
        "['’ʼ][a-zA-Z]{0,3}",
        "[a-zA-Z0-9]{1,8}",
        "[\u{300}-\u{345}\u{200B}-\u{200D}\u{AD}\u{FE0F}\u{FEFF}]{1,3}",
        "[ぁ-ヿ一-龥ｦ-ﾟ가-힣ᄀ-ᇿ]{1,5}",
        "[ก-๛က-႟ក-៿]{1,5}",
        "[а-яёґΆ-ώء-ٟא-ת\u{591}-\u{5C7}]{1,8}",
    ];
    prop::collection::vec(piece, 0..12).prop_map(|pieces| pieces.concat())
}

/// A word as people write it, of at least two letters.
fn word() -> impl Strategy<Value = String> {
    prop_oneof![
        4 => "[a-zA-Z]{2,10}",
        2 => "[a-zA-ZàâäçéèêëïîôöùûüßñøåæœÀÉÖŁłđ]{2,10}",
        1 => "[a-z]{2,6}(\\.|_|-|/|')[a-z]{2,6}",
        1 => "[a-z]{1,4}[0-9]{1,4}",
        1 => "[0-9]{1,3}(\\.[0-9]{1,3}){1,3}|20[0-9]{2}(-|/)[0-9]{2}(-|/)[0-9]{2}",
        1 => "[a-z]{2,5}([A-Z][a-z]{1,5}){1,3}",
        1 => "[А-Яа-яёйії]{2,10}",
        1 => "[Α-ΡΣ-Ωα-ωάέήίόύώ]{2,10}",
        1 => "[ا-غف-ي]{2,8}",
        2 => "[ぁ-んァ-ヶ一-龥]{2,6}",
        1 => "[가-힣]{2,5}",
        1 => "[ก-ฮ]{2,8}",
    ]
}

fn words() -> impl Strategy<Value = Vec<String>> {
    prop::collection::vec(word(), 1..12)
}

/// Some words, and the bounds of a stretch of them.
fn words_and_stretch() -> impl Strategy<Value = (Vec<String>, usize, usize)> {
    words().prop_flat_map(|words| {
        let count = words.len();
        (Just(words), 0..count)
            .prop_flat_map(move |(words, from)| (Just(words), Just(from), from + 1..=count))
    })
}

fn search(input: &str, last_word: LastWord) -> Option<SearchQuery> {
    match parse_query(input, last_word) {
        ParsedQuery::Search(query) => Some(query),
        ParsedQuery::Nothing(_) => None,
    }
}

/// Whether reading `text` finds all that `query` asks for, and nothing that it excludes.
fn matches(query: &SearchQuery, text: &str) -> bool {
    let mut is_found = vec![false; query.required.len() + query.excluded.len()];
    let phrases = query.required.iter().chain(&query.excluded);
    Matcher::new(phrases).scan([(0, false, text)], |_, matches| {
        for found in matches {
            is_found[found.phrase] = true;
        }
        ControlFlow::Continue(())
    });
    let (required, excluded) = is_found.split_at(query.required.len());
    required.iter().all(|is_found| *is_found) && !excluded.contains(&true)
}

/// The same, decided by what is indexed for a page.
fn is_indexed(query: &SearchQuery, page: &[PageToken]) -> bool {
    let is_at = |step: &Step, start: u32| {
        let position = start + u32::try_from(step.offset).unwrap();
        let mut here = page.iter().filter(|token| token.position == position);
        here.any(|token| {
            step.operands.iter().any(|operand| match operand {
                // What has a stem is there under several names, by how surely it is a form of the word.
                Operand::Whole(Lexeme::Stem(stem)) => stem_tokens(stem).contains(&token.lexeme),
                Operand::Whole(Lexeme::Kin(kin)) => kin_tokens(kin).contains(&token.lexeme),
                Operand::Whole(lexeme) => token.lexeme == lexeme.stored(),
                Operand::Prefix(lexeme) => token.lexeme.starts_with(&lexeme.stored()),
            })
        })
    };
    let has = |phrase: &Phrase| {
        page.iter().any(|token| {
            phrase.steps.iter().all(|step| is_at(step, token.position))
                || phrase
                    .joined
                    .iter()
                    .any(|joined| is_at(joined, token.position))
        })
    };
    query.required.iter().all(has) && !query.excluded.iter().any(has)
}

/// Whether searching for `input` finds a text.
fn finds(input: &str, last_word: LastWord, text: &str) -> bool {
    search(input, last_word).is_some_and(|query| matches(&query, text))
}

/// `word` without its last characters, keeping at least two. A single digit after a separator is
/// left out, since digits are matched as typed.
fn beginning(word: &str) -> String {
    let count = word.chars().count();
    let beginning: String = word.chars().take((count / 2).max(2)).collect();
    match beginning.char_indices().nth_back(1) {
        Some((at, '.' | '-' | '/')) if beginning.ends_with(char::is_numeric) => {
            beginning[..at].to_owned()
        }
        _ => beginning,
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 1_000,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn any_input_can_be_indexed_and_searched(title in any_text(), text in any_text()) {
        let tokens = page_tokens(&title, [text.as_str()], [block(&text)]).collect::<Vec<_>>();
        prop_assert!(tokens.is_sorted_by_key(|token| token.position));
        for token in &tokens {
            prop_assert!(!token.lexeme.trim_start_matches(['~', '+', '=', '^']).is_empty());
            prop_assert!(!token.lexeme.contains(['\'', '\\', ' ', '\0']), "{:?}", token.lexeme);
        }
        for last_word in [LastWord::InProgress, LastWord::Complete] {
            for term in search(&text, last_word).iter().flat_map(SearchQuery::terms) {
                prop_assert!(!term.words.is_empty());
            }
        }
    }

    #[test]
    fn titles_have_the_words_that_pages_are_indexed_by(title in any_text()) {
        let tokens = page_tokens(&title, [], []).collect::<Vec<_>>();
        let is_indexed = |text: &str, at: usize| {
            tokens.iter().any(|token| token.lexeme == text && token.position as usize == at + 1)
        };
        let title = title_words(&title);
        for (at, word) in title.words.iter().enumerate() {
            prop_assert!(is_indexed(word.text(), at));
        }
        for joined in &title.joined {
            prop_assert!(is_indexed(&joined.text, joined.words.start));
        }
    }

    #[test]
    fn snippets_of_any_input_are_consistent(
        texts in prop::collection::vec(any_text(), 0..4),
        input in any_text(),
        width in 0_usize..300,
    ) {
        let Some(query) = search(&input, LastWord::InProgress) else {
            return Ok(());
        };
        let width = width.clamp(SnippetWidth::MIN, SnippetWidth::MAX);
        let body: Vec<Block<'_>> = texts.iter().map(|text| block(text)).collect();
        let snippet = build_snippet(&body, &query, SnippetWidth::new(width));
        let shown: String = snippet.segments.iter().map(|segment| segment.text.as_str()).collect();
        let page = texts.iter().filter(|text| !text.is_empty()).map(String::as_str).collect::<Vec<_>>().join("\n");
        prop_assert!(page.contains(&shown));
        prop_assert!(shown.chars().count() <= width);
        prop_assert!(snippet.segments.iter().all(|segment| !segment.text.is_empty()));
        prop_assert!(snippet.segments.is_sorted_by(|a, b| a.emphasis != b.emphasis));
    }

    #[test]
    fn reading_a_page_agrees_with_its_index(
        page in prop::collection::vec(prop::sample::select(VOCABULARY), 1..30),
        input in prop::collection::vec(prop::sample::select(VOCABULARY), 1..5),
        marks in prop::collection::vec(prop::sample::select(&["", "", "-", "\"", "-\""][..]), 5),
        last_word in prop::sample::select(&[LastWord::InProgress, LastWord::Complete][..]),
    ) {
        let input: Vec<String> = marks.iter().zip(input).map(|(mark, word)| format!("{mark}{word}")).collect();
        let Some(query) = search(&input.join(" "), last_word) else {
            return Ok(());
        };
        let text = page.join(" ");
        prop_assert_eq!(matches(&query, &text), is_indexed(&query, &page_tokens(&text, [], []).collect::<Vec<_>>()));
    }

    #[test]
    fn words_of_a_page_find_it((words, from, to) in words_and_stretch()) {
        let text = words.join(" ");
        let input = words[from..to].join(" ");
        prop_assert!(finds(&input, LastWord::Complete, &text));
        prop_assert!(finds(&input.to_lowercase(), LastWord::Complete, &text));
        let quoted = format!("\"{input}\"");
        prop_assert!(finds(&quoted, LastWord::Complete, &text));
    }

    #[test]
    fn a_page_is_found_while_its_words_are_typed((words, from, to) in words_and_stretch()) {
        let text = words.join(" ");
        let mut typed = words[from..to].to_vec();
        if let Some(last) = typed.last_mut() {
            *last = beginning(last);
        }
        let input = typed.join(" ");
        prop_assert!(finds(&input, LastWord::InProgress, &text), "{input:?}");
        let quoted = format!("\"{input}");
        prop_assert!(finds(&quoted, LastWord::InProgress, &text), "{quoted:?}");
    }

    #[test]
    fn an_excluded_word_hides_pages_with_it(words in words(), excluded in word()) {
        let input = format!("title -\"{excluded}\"");
        let text = format!("title {} {excluded}", words.join(" "));
        prop_assert!(!finds(&input, LastWord::Complete, &text));
    }

    #[test]
    fn quotes_and_exclusions_do_not_look_inside_names(
        first in "[a-z]{2,6}",
        second in "[A-Z][a-z]{1,6}",
    ) {
        let name = format!("{first}{second}");
        for part in [&first, &second] {
            prop_assert!(finds(part, LastWord::Complete, &name));
            prop_assert!(finds(&part[..2], LastWord::InProgress, &name));
            let quoted = format!("\"{part}\"");
            prop_assert!(!finds(&quoted, LastWord::Complete, &name));
            let excluded = format!("title -{part}");
            let text = format!("title {name}");
            prop_assert!(finds(&excluded, LastWord::Complete, &text));
        }
    }

    #[test]
    fn what_matches_is_highlighted((words, from, _) in words_and_stretch()) {
        let text = words.join(", ");
        let query = search(&words[from], LastWord::InProgress).expect("a query");
        let snippet = build_snippet(&[block(&text)], &query, SnippetWidth::default());
        let is_highlighted = |segment: &&Segment| segment.emphasis == Emphasis::Highlighted;
        let highlighted: Vec<_> = snippet.segments.iter().filter(is_highlighted).collect();
        prop_assert!(!highlighted.is_empty());
        for segment in highlighted {
            prop_assert!(finds(&words[from], LastWord::InProgress, &segment.text));
        }
    }
}

/// After each key, also when the word so far reads like a contraction that it does not become: `an't` is one word, and
/// `an'tqlwq` is two.
#[test]
fn a_word_with_an_apostrophe_is_found_after_every_key() {
    for word in [
        "an'tqlwq",
        "an’tqlwq",
        "can't",
        "CAN’T",
        "couldn't've",
        "rock'n'roll",
        "rock'n'table",
        "l'heure",
        "l’semaine",
        "O'Brien",
        "o'reilly",
        "dogs'",
        "dogs’",
    ] {
        let page = format!("the plan {word} for today");
        for (end, c) in word.char_indices() {
            let typed = &word[..end + c.len_utf8()];
            for input in [
                typed.to_owned(),
                format!("\"{typed}"),
                format!("\"plan {typed}"),
            ] {
                assert!(finds(&input, LastWord::InProgress, &page), "{input}");
            }
            let compound = format!("wi-{typed}");
            let page = format!("wi-{word}");
            assert!(finds(&compound, LastWord::InProgress, &page), "{compound}");
        }
    }
}

#[test]
fn words_without_end_are_cut() {
    let marks = format!("a{}", "\u{1D165}".repeat(100_000));
    let compound = "a.".repeat(100_000);
    let name = "aB".repeat(100_000);
    for text in ["x".repeat(3_000_000), marks, compound, name] {
        for token in page_tokens(&text, [], []) {
            assert!(token.lexeme.len() <= MAX_WORD_BYTES + 1);
        }
    }
}
