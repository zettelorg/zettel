use serde_json::json;

use super::*;
use crate::{BlockColor, BlockId, LinkHref};

fn text(text: &str) -> Inline {
    marked(text, Vec::new())
}

fn marked(text: &str, marks: Vec<Mark>) -> Inline {
    Inline::Text {
        text: text.to_owned(),
        marks,
    }
}

fn mention() -> Inline {
    Inline::Mention {
        id: None,
        user_id: UserId::generate(),
    }
}

fn page_link() -> Inline {
    Inline::PageLink {
        page_id: PageId::generate(),
    }
}

fn refused(line: Vec<Inline>) -> CommentBodyError {
    CommentBody::try_from(line).unwrap_err()
}

#[test]
fn a_comment_needs_something_that_shows() {
    use CommentBodyError::Empty;
    assert_eq!(refused(Vec::new()), Empty);
    assert_eq!(refused(vec![text("")]), Empty);
    assert_eq!(
        refused(vec![text(" \n\t\u{200b}"), Inline::LineBreak]),
        Empty
    );
    for alone in [text("x"), mention(), page_link()] {
        CommentBody::try_from(vec![alone]).unwrap();
    }
}

#[test]
fn each_limit_holds_at_its_edge_and_refuses_one_over() {
    let letters = |count: usize| vec![text(&"é".repeat(count))];
    CommentBody::try_from(letters(CommentBody::MAX_CHARS)).unwrap();
    let over = letters(CommentBody::MAX_CHARS + 1);
    assert_eq!(refused(over), CommentBodyError::TooLong);
    // In several pieces they are counted together.
    let halves = vec![text(&"a".repeat(1_500)), text(&"b".repeat(501))];
    assert_eq!(refused(halves), CommentBodyError::TooLong);

    let pieces = |count: usize| {
        let mut line = vec![text("x")];
        line.resize(count, Inline::LineBreak);
        line
    };
    CommentBody::try_from(pieces(CommentBody::MAX_PIECES)).unwrap();
    let over = pieces(CommentBody::MAX_PIECES + 1);
    assert_eq!(refused(over), CommentBodyError::TooManyPieces);

    let people = |count: usize| (0..count).map(|_| mention()).collect::<Vec<_>>();
    CommentBody::try_from(people(CommentBody::MAX_PEOPLE)).unwrap();
    let over = people(CommentBody::MAX_PEOPLE + 1);
    assert_eq!(refused(over), CommentBodyError::TooManyPeople);

    let pages = |count: usize| (0..count).map(|_| page_link()).collect::<Vec<_>>();
    CommentBody::try_from(pages(CommentBody::MAX_PAGES)).unwrap();
    let over = pages(CommentBody::MAX_PAGES + 1);
    assert_eq!(refused(over), CommentBodyError::TooManyPages);
}

/// The same person or page many times is one of them, and a link to a page counts like the page itself.
#[test]
fn people_and_pages_are_counted_once_each() {
    let ana = mention();
    let many = vec![ana; CommentBody::MAX_PEOPLE + 5];
    CommentBody::try_from(many).unwrap();

    let link = |page: PageId| {
        let href = LinkHref::page(page);
        marked("here", vec![Mark::Link { href }])
    };
    let mut line: Vec<Inline> = (0..CommentBody::MAX_PAGES).map(|_| page_link()).collect();
    let Some(Inline::PageLink { page_id }) = line.first().cloned() else {
        panic!("a link to a page");
    };
    line.push(link(page_id));
    CommentBody::try_from(line.clone()).unwrap();
    line.push(link(PageId::generate()));
    assert_eq!(refused(line), CommentBodyError::TooManyPages);
}

#[test]
fn the_text_of_a_comment_has_neither_a_colour_nor_a_comment_nor_nul() {
    let color = Mark::Color {
        text: Some(BlockColor::Rose),
        background: None,
    };
    let comment = Mark::Comment {
        thread_id: ThreadId::generate(),
    };
    let href = LinkHref::try_from("https://example.org".to_owned()).unwrap();
    let allowed = vec![
        Mark::Bold,
        Mark::Italic,
        Mark::Underline,
        Mark::Strike,
        Mark::Code,
        Mark::Link { href },
    ];
    CommentBody::try_from(vec![marked("x", allowed)]).unwrap();
    let colored = vec![marked("x", vec![Mark::Bold, color])];
    assert_eq!(refused(colored), CommentBodyError::Colored);
    let commented = vec![marked("x", vec![comment])];
    assert_eq!(refused(commented), CommentBodyError::Commented);
    assert_eq!(refused(vec![text("a\0b")]), CommentBodyError::Nul);
}

/// A mention in the text of a page has an id of its own there. In a comment nothing looks at one.
#[test]
fn a_mention_in_a_comment_keeps_no_id() {
    let user_id = UserId::generate();
    let id = BlockId::try_from("m1".to_owned()).unwrap();
    let sent = vec![Inline::Mention {
        id: Some(id),
        user_id,
    }];
    let body = CommentBody::try_from(sent).unwrap();
    assert_eq!(body.as_slice(), [Inline::Mention { id: None, user_id }]);
}

/// The type is the only way in, also from JSON, and says in words why it refuses.
#[test]
fn a_body_is_read_from_json_only_if_it_is_one() {
    let good = json!([{ "type": "text", "text": "Is that the 14th?", "marks": [] }]);
    let body: CommentBody = serde_json::from_value(good.clone()).unwrap();
    assert_eq!(serde_json::to_value(&body).unwrap(), good);
    let empty = serde_json::from_value::<CommentBody>(json!([])).unwrap_err();
    let needs = "a comment needs some text, a mention or a link to a page";
    assert_eq!(empty.to_string(), needs);
    let long = json!([{ "type": "text", "text": "x".repeat(2_001), "marks": [] }]);
    let long = serde_json::from_value::<CommentBody>(long).unwrap_err();
    assert_eq!(long.to_string(), "a comment has at most 2000 characters");
}

/// Only the whole page can be named. Words of it are no target yet, and say so as any other wrong value does.
#[test]
fn a_thread_is_about_the_whole_page() {
    let page: ThreadTarget = serde_json::from_value(json!({ "on": "page" })).unwrap();
    assert_eq!(page, ThreadTarget::Page);
    assert_eq!(serde_json::to_value(page).unwrap(), json!({ "on": "page" }));
    let text = json!({ "on": "text", "start": "AQID", "end": "AQID" });
    let refused = serde_json::from_value::<ThreadTarget>(text).unwrap_err();
    assert!(
        refused.to_string().contains("unknown variant `text`"),
        "{refused}"
    );
}

#[test]
fn an_anchor_is_read_from_its_two_columns_and_written_with_the_same_word() {
    let quote = || CommentQuote::try_from("next Tuesday".to_owned()).ok();
    let all = [
        ThreadAnchor::Page,
        ThreadAnchor::Text { quote: quote() },
        ThreadAnchor::Text { quote: None },
        ThreadAnchor::Detached { quote: quote() },
        ThreadAnchor::Detached { quote: None },
    ];
    for anchor in all {
        let json = serde_json::to_value(&anchor).unwrap();
        assert_eq!(json["kind"], anchor.kind());
        assert!(ThreadAnchor::KINDS.contains(&anchor.kind()));
        let quote = match &anchor {
            ThreadAnchor::Page => None,
            ThreadAnchor::Text { quote } | ThreadAnchor::Detached { quote } => quote.clone(),
        };
        assert_eq!(ThreadAnchor::from_row(anchor.kind(), quote), Ok(anchor));
    }
    let unknown = ThreadAnchor::from_row("margin", None).unwrap_err();
    assert_eq!(unknown.to_string(), "\"margin\" is not a ThreadAnchor");
}

#[test]
fn a_quote_is_one_line_of_at_most_200_characters() {
    CommentQuote::try_from("é".repeat(200)).unwrap();
    for wrong in [String::new(), "é".repeat(201), "two\nlines".to_owned()] {
        assert!(CommentQuote::try_from(wrong).is_err());
    }
}

#[test]
fn the_state_of_a_thread_has_the_words_of_the_database() {
    for state in ThreadState::ALL {
        let json = serde_json::to_value(state).unwrap();
        assert_eq!(json, state.as_str());
    }
    assert_eq!(ThreadStatus::Open.state(), ThreadState::Open);
}
