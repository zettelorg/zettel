use super::*;
use crate::search::SearchIn;

fn literal(input: &str, last_word: LastWord) -> String {
    match parse_query(input, last_word) {
        ParsedQuery::Search(query) => {
            without_volumes(query.to_tsquery(SearchIn::WholePage).as_str())
        }
        ParsedQuery::Nothing(reason) => format!("{reason:?}"),
    }
}

/// Leaves out the operands for further positions, which every word of a sequence has.
fn without_volumes(literal: &str) -> String {
    let mut out = String::new();
    for part in literal.split(" | ") {
        match part.split_once("~':*") {
            Some((_, rest)) if !out.is_empty() => out.push_str(rest),
            _ if out.is_empty() => out.push_str(part),
            _ => {
                out.push_str(" | ");
                out.push_str(part);
            }
        }
    }
    out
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
    assert_eq!(submitted("\"Running fast\""), "(('running') <1> ('fast'))");
    assert_eq!(submitted("“running”"), "('running')");
    assert_eq!(
        submitted("\"東京都 tower\""),
        "(('東京') <1> ('京都') <2> ('tower'))"
    );
}

#[test]
fn sequences_look_at_all_positions_of_a_word() {
    let ParsedQuery::Search(query) = parse_query("\"11 12\"", LastWord::InProgress) else {
        panic!("a query");
    };
    assert_eq!(
        query.to_tsquery(SearchIn::Titles).as_str(),
        "(('11':A | '11~':*A) <1> ('12':A | '12~':*A))"
    );
}

#[test]
fn compounds_are_one_word_or_a_sequence() {
    assert_eq!(submitted("12.14"), "('12.14' | (('12') <1> ('14')))");
    assert_eq!(
        submitted("10.0.0.1"),
        "('10.0.0.1' | (('10') <1> ('0') <1> ('0') <1> ('1')))"
    );
    assert_eq!(
        submitted("wi-fi"),
        "(('wifi' | '~wifi') | (('wi' | '+wi') <1> ('fi' | '+fi')))"
    );
    assert_eq!(submitted("東京都"), "(('東京') <1> ('京都'))");
}

#[test]
fn quoted_compounds_are_not_joined_unless_digits_keep_them_apart() {
    assert_eq!(submitted("\"wi-fi\""), "(('wi') <1> ('fi'))");
    assert_eq!(submitted("11 -wi-fi"), "('11') & !(('wi') <1> ('fi'))");
    assert_eq!(submitted("\"12.14\""), "('12.14' | (('12') <1> ('14')))");
}

#[test]
fn single_characters_of_unspaced_scripts_are_prefixes() {
    assert_eq!(submitted("犬"), "('犬':*)");
    assert_eq!(submitted("3月"), "(('3') <1> '月':*)");
}

#[test]
fn dashes_exclude_only_directly_before_a_word() {
    assert_eq!(submitted("11 -running"), "('11') & !('running')");
    assert_eq!(submitted("11 -\"12 13\""), "('11') & !(('12') <1> ('13'))");
    assert_eq!(submitted("11 --12"), "('11') & ('12')");
    assert_eq!(submitted("11 - 12"), "('11') & ('12')");
    assert_eq!(submitted("11-12"), "('11.12' | (('11') <1> ('12')))");
}

#[test]
fn the_last_word_is_a_prefix_while_it_is_typed() {
    assert_eq!(
        typing("11 runn"),
        "('11') & (('runn':* | '~runn' | '+runn':*))"
    );
    assert_eq!(typing("11 12 "), "('11') & ('12')");
    assert_eq!(typing("\"11 12"), "(('11') <1> '12':*)");
    assert_eq!(typing("\"11 12\""), "(('11') <1> ('12'))");
    assert_eq!(typing("11 -12"), "('11') & !('12')");
    assert_eq!(
        typing("10.0.12"),
        "('10.0.12':* | (('10') <1> ('0') <1> '12':*))"
    );
}

#[test]
fn an_unfinished_single_letter_is_ignored_next_to_other_words() {
    assert_eq!(typing("11 n"), "('11')");
    assert_eq!(typing("\"11 n"), "('11')");
    assert_eq!(typing("11_n"), "(('11n':* | '+11n':*) | ('11'))");
    assert_eq!(typing("n"), "('n')");
    assert_eq!(submitted("11 n"), "('11') & ('n')");
}

#[test]
fn a_single_digit_is_never_ignored() {
    assert_eq!(typing("11 5"), "('11') & ('5')");
    assert_eq!(typing("\"11 5"), "(('11') <1> ('5'))");
    assert_eq!(typing("5"), "('5')");
}

#[test]
fn unspaced_scripts_can_be_typed_character_by_character() {
    // Thai: the vowel and tone of the last character may still be missing.
    assert_eq!(typing("11 ที่น"), "('11') & ('ที่น':*)");
    assert_eq!(typing("東京都"), "(('東京') <1> '京都':*)");
    assert_eq!(submitted("東京"), "('東京')");
    // Korean: ㄱ is the start of the next syllable.
    assert_eq!(typing("학교ㄱ"), typing("학교"));
    assert_eq!(typing("11 ㄱ"), "('11')");
    assert_eq!(typing("ㄱ"), "('ᄀ':*)");
}

#[test]
fn filler_words_count_only_alone_or_quoted() {
    assert_eq!(submitted("how to 11"), "('11')");
    assert_eq!(submitted("\"how to\" 11"), "(('how') <1> ('to')) & ('11')");
    assert_eq!(
        submitted("to-do 11"),
        "(('todo' | '~todo') | (('to' | '+to') <1> ('do' | '+do'))) & ('11')"
    );
    assert_eq!(submitted("to do"), "(('to' | '+to')) & (('do' | '+do'))");
    assert_eq!(typing("11 of"), "('11') & (('of':* | '+of':*))");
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
        submitted("11' | !12:*A \\ <2> 13"),
        "('11') & (('12') <1> ('a')) & ('2') & ('13')"
    );
}

#[test]
fn titles_can_be_searched_alone() {
    let ParsedQuery::Search(query) = parse_query("11 -12 13", LastWord::InProgress) else {
        panic!("a query");
    };
    assert_eq!(
        query.to_tsquery(SearchIn::Titles).as_str(),
        "('11':A) & ('13':*A) & !('12':A)"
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

#[test]
fn only_plain_words_look_inside_names() {
    // Words with a stem find parts by it, and all others by the part itself.
    assert_eq!(submitted("java"), "(('java' | '~java'))");
    assert_eq!(submitted("db"), "(('db' | '+db'))");
    assert_eq!(typing("jav"), "(('jav':* | '~jav' | '+jav':*))");
    assert_eq!(
        submitted("\"db\" -java -\"ui\""),
        "('db') & !('java') & !('ui')"
    );
    assert_eq!(typing("\"jav"), "('jav':*)");
    assert_eq!(submitted("12 東京"), "('12') & ('東京')");
}
