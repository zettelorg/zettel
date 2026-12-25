//! Properties of the search analyzer that must hold for any input.

// `cfg(test)` tells clippy that the helpers are test code too.
#[cfg(test)]
mod support;

use proptest::prelude::*;
use support::{Query, Vector, finds, search, vector};
use zettel_doc::search::{
    Block, BlockKind, Emphasis, LastWord, SearchIn, SnippetWidth, build_snippet, highlight,
    index_page, title_key,
};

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

/// `word` without its last characters, keeping at least two.
fn beginning(word: &str) -> String {
    let count = word.chars().count();
    word.chars().take((count / 2).max(2)).collect()
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 1_000,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn any_input_gives_well_formed_literals(title in any_text(), text in any_text()) {
        let blocks = [BlockKind::Heading, BlockKind::Text].map(|kind| Block { kind, text: &text });
        Vector::parse(index_page(&title, blocks).tsvector.as_str());
        for last_word in [LastWord::InProgress, LastWord::Complete] {
            if let Some(query) = search(&text, last_word) {
                Query::parse(query.to_tsquery(SearchIn::WholePage).as_str());
                let titles = query.to_tsquery(SearchIn::Titles);
                Query::parse(&titles.as_str().replace(":*A", ":*").replace(":A", ""));
            }
        }
    }

    #[test]
    fn snippets_of_any_input_are_consistent(
        text in any_text(),
        input in any_text(),
        width in 0_usize..300,
    ) {
        let Some(query) = search(&input, LastWord::InProgress) else {
            return Ok(());
        };
        let width = width.clamp(SnippetWidth::MIN, SnippetWidth::MAX);
        let snippet = build_snippet(&text, &query, SnippetWidth::new(width));
        prop_assert!(text.contains(snippet.text));
        prop_assert!(snippet.text.chars().count() <= width);
        prop_assert!(snippet.highlights.iter().all(|range| range.start < range.end));
        prop_assert!(snippet.highlights.is_sorted_by(|a, b| a.end < b.start));
        let joined: String = snippet.segments().iter().map(|segment| segment.text).collect();
        prop_assert_eq!(joined, snippet.text);
        if !highlight(&text, &query).is_empty() {
            prop_assert!(!snippet.highlights.is_empty());
        }
    }

    #[test]
    fn title_keys_are_stable_and_safe_in_patterns(title in any_text()) {
        let key = title_key(&title);
        prop_assert_eq!(title_key(key.as_str()), key.clone());
        prop_assert!(!key.as_str().contains(['%', '_', '\\', '\'', '\0']));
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
        let text = format!("{} {excluded}", words.join(" "));
        prop_assert!(!finds(&input, LastWord::Complete, &text));
    }

    #[test]
    fn what_matches_is_highlighted((words, from, _) in words_and_stretch()) {
        let text = words.join(", ");
        let query = search(&words[from], LastWord::InProgress).expect("a query");
        let snippet = build_snippet(&text, &query, SnippetWidth::default());
        let segments = snippet.segments();
        let highlighted = segments.iter().filter(|s| s.emphasis == Emphasis::Highlighted);
        let mut count = 0;
        for segment in highlighted {
            count += 1;
            prop_assert!(finds(&words[from], LastWord::InProgress, segment.text));
        }
        prop_assert!(count > 0);
    }
}

#[test]
fn oversized_pages_stay_within_the_limits() {
    let distinct: String = (0..200_000).map(|n| format!("word{n} ")).collect();
    let ideographs: String = ('\u{4E00}'..'\u{9FFF}')
        .cycle()
        .step_by(7)
        .take(300_000)
        .collect();
    let marks = format!("a{}", "\u{1D165}".repeat(100_000));
    for text in [distinct, ideographs, "x".repeat(3_000_000), marks] {
        vector(&text);
    }
}
