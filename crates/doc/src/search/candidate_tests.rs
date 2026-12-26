use super::*;
use crate::search::testing::{self, block};
use crate::search::{Coverage, Edge, Emphasis, LastWord, index_page};

fn query(input: &str) -> SearchQuery {
    testing::query(input, LastWord::Complete)
}

fn check(query: &SearchQuery) -> Box<CandidateSearch<'_>> {
    match query.limited_pages() {
        LimitedPages::Check(search) => search,
        LimitedPages::Strict => panic!("nothing to check for {query:?}"),
    }
}

/// Checks one page on its own.
fn confirm(input: &str, title: &str, body: &[Block<'_>]) -> Confirmation<()> {
    let query = query(input);
    let mut search = check(&query);
    search.confirm(Candidate::new(()), title, body, SnippetWidth::new(40))
}

#[test]
fn queries_say_how_to_search_limited_pages() {
    let is_strict = |input| matches!(query(input).limited_pages(), LimitedPages::Strict);
    assert!(is_strict("annual report"));
    assert!(is_strict("東京"));
    for input in ["\"annual report\"", "wi-fi", "東京都", "report -draft"] {
        assert!(!is_strict(input), "{input}");
    }
}

#[test]
fn the_query_ignores_order() {
    let query = query("5.14 \"13 14\" -15 -\"16 17\"");
    assert_eq!(
        check(&query).tsquery().as_str(),
        "('5.14' | ('5' & '14')) & ('13' & '14') & !('15')"
    );
}

#[test]
fn a_confirmed_page_shows_where_it_matches() {
    let filler = "lorem ipsum ".repeat(50_000);
    let body = [block(&filler), block("a sharp needle here"), block(&filler)];
    let Confirmation::Confirmed(result) = confirm("haystack \"sharp needle\"", "Haystack", &body)
    else {
        panic!("a match");
    };
    let highlighted: Vec<_> = result
        .snippet
        .segments
        .iter()
        .filter(|segment| segment.emphasis == Emphasis::Highlighted)
        .map(|segment| segment.text.as_str())
        .collect();
    assert_eq!(highlighted, ["sharp needle"]);
    assert_eq!(result.snippet.start, Edge::Elided);
    assert_eq!(
        confirm("\"needle sharp\"", "", &body),
        Confirmation::Rejected
    );
    assert_eq!(
        confirm("needle -\"sharp needle\"", "", &body),
        Confirmation::Rejected
    );
}

#[test]
fn exclusions_reach_words_missing_from_the_index() {
    let mut text: String = (0..200_000).map(|n| format!("word{n} ")).collect();
    text.push_str("secret");
    let body = [block(&text)];
    let page = index_page("Title", body);
    assert_eq!(page.coverage, Coverage::WordsMissing);
    assert!(!page.tsvector.as_str().contains("'secret'"));
    assert_eq!(
        confirm("word1 -secret", "Title", &body),
        Confirmation::Rejected
    );
}

#[test]
fn a_search_reads_a_limited_amount_and_says_so() {
    let page = "needle and sharp ".repeat(CandidateSearch::MAX_BYTES / 4 / 17);
    let body = [block(&page)];
    let query = query("\"sharp needle\" -missing");
    let mut search = check(&query);
    let mut confirm = |row| search.confirm(Candidate::new(row), "", &body, SnippetWidth::default());
    for row in 0..4 {
        assert!(matches!(confirm(row), Confirmation::Confirmed(result) if result.row == row));
    }
    // A few bytes are left, but not a page. After that nothing is read at all.
    assert_eq!(confirm(4), Confirmation::Unchecked(Candidate(4)));
    assert_eq!(confirm(5), Confirmation::Unchecked(Candidate(5)));
    assert_eq!(search.completeness(), Completeness::LimitReached);
    assert_eq!(check(&query).completeness(), Completeness::Complete);
}

#[test]
fn a_page_beyond_the_limit_is_confirmed_by_its_beginning_only() {
    let filler = "word ".repeat(CandidateSearch::MAX_BYTES / 5 + 1);
    let early = format!("sharp needle {filler}");
    let late = format!("{filler} sharp needle");
    let confirmed = confirm("\"sharp needle\"", "", &[block(&early)]);
    assert!(matches!(confirmed, Confirmation::Confirmed(_)));
    let unchecked = Confirmation::Unchecked(Candidate(()));
    assert_eq!(confirm("\"sharp needle\"", "", &[block(&late)]), unchecked);
    // The unread end could contain an excluded word.
    assert_eq!(
        confirm("\"sharp needle\" -x", "", &[block(&early)]),
        unchecked
    );
}
