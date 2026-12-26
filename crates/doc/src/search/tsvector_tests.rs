use super::*;

fn body(text: &str) -> [Block<'_>; 1] {
    [Block {
        kind: BlockKind::Text,
        text,
    }]
}

#[test]
fn weights_and_positions_follow_the_page() {
    let page = index_page(
        "Running shoes",
        [
            Block {
                kind: BlockKind::Heading,
                text: "Run",
            },
            Block {
                kind: BlockKind::Text,
                text: "東京 run",
            },
        ],
    );
    assert_eq!(
        page.tsvector.as_str(),
        "'~run':1A 'running':1A '~shoe':2A 'shoes':2A 'run':4B,8 '東京':6 '京':7"
    );
    assert_eq!(page.coverage, Coverage::Full);
}

#[test]
fn an_empty_page_is_an_empty_vector() {
    assert_eq!(index_page("", body(" … ")).tsvector.as_str(), "");
}

#[test]
fn words_past_the_position_limit_are_found_but_not_in_phrases() {
    let mut text: String = (0..20_000).map(|n| format!("w{} ", n % 5_000)).collect();
    text.push_str("last");
    let page = index_page("", body(&text));
    assert_eq!(page.coverage, Coverage::PhrasesLimited);
    assert!(page.tsvector.as_str().ends_with(" 'last':16383"));
    assert!(page.tsvector.as_str().contains("'w1':2,5002,10002,15002 "));
}

#[test]
fn every_position_of_a_repeated_word_is_kept() {
    let page = index_page("", body(&"the word ".repeat(300)));
    assert_eq!(page.coverage, Coverage::Full);
    assert!(page.tsvector.as_str().contains(",509,511 'the~1':513,515,"));
}

#[test]
fn compounds_are_indexed_in_one_word_too() {
    let page = index_page("", body("user_name getUserName 10.0.0.1"));
    assert_eq!(
        page.tsvector.as_str(),
        "'user':1 '~usernam':1 'username':1 'name':2 '~getusernam':3 'getusername':3 '~get':3 '+get':3 \
         '~user':3 '+user':3 '~name':3 '+name':3 \
         '10':4 '10.0.0.1':4 '0':5,6 '1':7"
    );
}

#[test]
fn oversized_pages_keep_the_title_and_the_beginning() {
    let text: String = (0..200_000).map(|n| format!("word{n} ")).collect();
    let page = index_page("Title", body(&text));
    assert_eq!(page.coverage, Coverage::WordsMissing);
    assert!(
        page.tsvector
            .as_str()
            .starts_with("'~titl':1A 'title':1A 'word0':3 ")
    );
    assert!(!page.tsvector.as_str().contains("'word199999'"));
}
