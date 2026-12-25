use super::*;
use crate::search::SearchIn;

fn literal(input: &str, last_word: LastWord) -> String {
    match parse_query(input, last_word) {
        ParsedQuery::Search(query) => query.to_tsquery(SearchIn::WholePage).into_string(),
        ParsedQuery::Nothing(reason) => format!("{reason:?}"),
    }
}

fn submitted(input: &str) -> String {
    literal(input, LastWord::Complete)
}

fn typing(input: &str) -> String {
    literal(input, LastWord::InProgress)
}

#[test]
fn plain_words_match_any_inflection() {
    assert_eq!(
        submitted("Running fast"),
        "(('running' | 'run' | '~run')) & (('fast' | '~fast'))"
    );
}

#[test]
fn quoted_words_match_as_typed_and_in_sequence() {
    assert_eq!(submitted("\"Running fast\""), "('running' <1> 'fast')");
    assert_eq!(submitted("“running”"), "('running')");
    assert_eq!(
        submitted("\"東京都 tower\""),
        "('東京' <1> '京都' <2> 'tower')"
    );
}

#[test]
fn compounds_are_phrases() {
    assert_eq!(submitted("v2.14"), "('v2' <1> '14')");
    assert_eq!(submitted("東京都"), "('東京' <1> '京都')");
}

#[test]
fn single_characters_of_unspaced_scripts_are_prefixes() {
    assert_eq!(submitted("犬"), "('犬':*)");
    assert_eq!(submitted("3月"), "('3' <1> '月':*)");
}

#[test]
fn dashes_exclude_only_directly_before_a_word() {
    assert_eq!(submitted("v1 -running"), "('v1') & !('running')");
    assert_eq!(submitted("v1 -\"v2 v3\""), "('v1') & !('v2' <1> 'v3')");
    assert_eq!(submitted("v1 --v2"), "('v1') & ('v2')");
    assert_eq!(submitted("v1 - v2"), "('v1') & ('v2')");
    assert_eq!(submitted("v1-v2"), "('v1' <1> 'v2')");
}

#[test]
fn the_last_word_is_a_prefix_while_it_is_typed() {
    assert_eq!(typing("v1 runn"), "('v1') & (('runn':* | '~runn'))");
    assert_eq!(typing("v1 v2 "), "('v1') & ('v2')");
    assert_eq!(typing("\"v1 v2"), "('v1' <1> 'v2':*)");
    assert_eq!(typing("\"v1 v2\""), "('v1' <1> 'v2')");
    assert_eq!(typing("v1 -v2"), "('v1') & !('v2')");
}

#[test]
fn an_unfinished_single_letter_is_ignored_next_to_other_words() {
    assert_eq!(typing("v1 n"), "('v1')");
    assert_eq!(typing("\"v1 n"), "('v1')");
    assert_eq!(typing("n"), "('n')");
    assert_eq!(submitted("v1 n"), "('v1') & ('n')");
}

#[test]
fn filler_words_count_only_alone_or_quoted() {
    assert_eq!(submitted("how to v1"), "('v1')");
    assert_eq!(submitted("\"how to\" v1"), "('how' <1> 'to') & ('v1')");
    assert_eq!(submitted("to do"), "('to') & ('do')");
    assert_eq!(typing("v1 of"), "('v1') & ('of':*)");
}

#[test]
fn inputs_without_a_wanted_word_are_nothing_to_search() {
    for input in ["", "  ", "\"", "\"\"", "-", "-\"", "&|!():*'\\ <->", "🎉"] {
        assert_eq!(submitted(input), "NoWords", "{input}");
    }
    assert_eq!(submitted("-draft -\"to do\""), "OnlyExclusions");
}

#[test]
fn syntax_of_postgres_has_no_meaning() {
    assert_eq!(
        submitted("v1' | !v2:*A \\ <2> v3"),
        "('v1') & ('v2' <1> 'a') & ('2') & ('v3')"
    );
}

#[test]
fn titles_can_be_searched_alone() {
    let ParsedQuery::Search(query) = parse_query("v1 -v2 v3", LastWord::InProgress) else {
        panic!("a query");
    };
    assert_eq!(
        query.to_tsquery(SearchIn::Titles).as_str(),
        "('v1':A) & ('v3':*A) & !('v2':A)"
    );
}

#[test]
fn long_queries_are_shortened_but_exclusions_never_are() {
    let words: String = (0..100).map(|n| format!("w{n} ")).collect();
    let ParsedQuery::Search(query) = parse_query(&words, LastWord::Complete) else {
        panic!("a query");
    };
    assert_eq!(query.required.len(), MAX_WORDS);

    let ParsedQuery::Search(query) =
        parse_query(&format!("v1 -\"{words}\" v2"), LastWord::Complete)
    else {
        panic!("a query");
    };
    assert_eq!((query.required.len(), query.excluded.len()), (1, 0));
}
