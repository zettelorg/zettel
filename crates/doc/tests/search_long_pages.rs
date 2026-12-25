//! Pages that run into the limits of Postgres, searched the way a caller does.

// `cfg(test)` tells clippy that the helpers are test code too.
#[cfg(test)]
mod support;

use support::{Vector, block, relaxedly, search, strictly};
use zettel_doc::search::{Coverage, LastWord, SnippetWidth, confirm_match, index_page};

/// Whether each input finds the page, by the procedure in the module docs.
fn find<'i>(text: &str, inputs: impl IntoIterator<Item = &'i str>) -> Vec<bool> {
    let page = index_page("A title", [block(text)]);
    let vector = Vector::parse(page.tsvector.as_str());
    let is_found = |input| {
        let query = search(input, LastWord::Complete)?;
        if page.coverage == Coverage::Full {
            return Some(strictly(&query, &vector));
        }
        let body = [block(text)];
        let confirm = || confirm_match("A title", &body, &query, SnippetWidth::default());
        Some(relaxedly(&query, &vector) && confirm().is_some())
    };
    inputs
        .into_iter()
        .map(|input| is_found(input) == Some(true))
        .collect()
}

#[test]
fn late_addresses_in_a_long_list_are_found() {
    let hosts: String = (0..300)
        .map(|n| {
            format!(
                "192.168.{}.{} host-{n}.lan.example.com up\n",
                n / 200,
                n % 200
            )
        })
        .collect();
    let page = index_page("Hosts", [block(&hosts)]);
    assert_eq!(page.coverage, Coverage::Full);
    assert_eq!(
        find(
            &hosts,
            [
                "192.168.1.99",
                "\"192.168.1.99\"",
                "host-299.lan.example.com",
                "lan.example.com",
                "\"192.168.1.99 host-299\"",
                "192.168.2.1",
            ]
        ),
        [true, true, true, true, true, false]
    );
}

#[test]
fn compounds_after_the_last_position_are_found_directly() {
    let text = format!(
        "{} 192.168.7.9 2026-12-25 wiki.example.com",
        "word ".repeat(20_000)
    );
    let page = index_page("A title", [block(&text)]);
    assert_eq!(page.coverage, Coverage::PhrasesLimited);
    let vector = Vector::parse(page.tsvector.as_str());
    for input in ["192.168.7.9", "2026/12/25", "wiki.example.com"] {
        let query = search(input, LastWord::Complete).unwrap();
        assert!(strictly(&query, &vector), "{input}");
    }
}

#[test]
fn sequences_after_the_last_position_are_found_and_confirmed() {
    let filler = "word ".repeat(20_000);
    let text = format!("{filler} the annual report 東京都庁 京都 都内");
    assert_eq!(
        find(
            &text,
            [
                "\"annual report\"",
                "\"report annual\"",
                "東京都庁",
                "京都内",
                "word -\"annual report\""
            ]
        ),
        [true, false, true, false, false]
    );
}

#[test]
fn long_text_without_spaces_is_found_to_the_end() {
    let filler: String = ('\u{4E00}'..'\u{9000}').collect();
    let text = format!("{filler}。東京都庁");
    assert_eq!(find(&text, ["東京都庁", "東京庁"]), [true, false]);
}

#[test]
fn common_words_do_not_limit_a_page() {
    let text = format!("{} call the printer", "the and of it ".repeat(1_000));
    let page = index_page("A title", [block(&text)]);
    assert_eq!(page.coverage, Coverage::Full);
    assert_eq!(
        find(&text, ["\"the printer\"", "\"a printer\""]),
        [true, false]
    );
}
