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

/// A link with an address of its own, of so many characters.
fn linked(letter: &str, chars: usize) -> Inline {
    let start = format!("https://example.org/{letter}/");
    let href = format!("{start}{}", "x".repeat(chars - start.len()));
    let href = LinkHref::try_from(href).unwrap();
    marked(letter, vec![Mark::Link { href }])
}

fn bytes(line: &[Inline]) -> usize {
    serde_json::to_vec(line).unwrap().len()
}

/// Whatever pieces a line is sent in, the body is the line in its one form: a text is cut at each end of a line,
/// neighbours with the same marks are one piece, and marks are in their order, each once.
#[test]
fn a_body_is_the_line_in_its_one_form() {
    let sent = vec![
        marked("one\r\ntwo", vec![Mark::Italic, Mark::Bold, Mark::Bold]),
        text(""),
        marked(" three\r", vec![Mark::Bold, Mark::Italic]),
        text("\nfour"),
        text(" five"),
    ];
    let strong = || vec![Mark::Bold, Mark::Italic];
    let body = CommentBody::try_from(sent.clone()).unwrap();
    let one_form = [
        marked("one", strong()),
        Inline::LineBreak,
        marked("two three", strong()),
        Inline::LineBreak,
        text("four five"),
    ];
    assert_eq!(body.as_slice(), one_form);
    assert_eq!(body.as_slice(), crate::line::canonical_line(&sent));
}

/// The limits are counted on the one form, in which each end of a line is a piece. So a text of few characters
/// can be too many pieces, and is refused where it is read and not later.
#[test]
fn the_ends_of_lines_in_a_text_are_pieces() {
    let lines = |count: usize| vec![text(&"line\n".repeat(count))];
    let body = CommentBody::try_from(lines(100)).unwrap();
    assert_eq!(body.as_slice().len(), CommentBody::MAX_PIECES);
    assert_eq!(refused(lines(101)), CommentBodyError::TooManyPieces);
    let words = "a comment has at most 200 pieces, and each end of a line is one";
    assert_eq!(CommentBodyError::TooManyPieces.to_string(), words);
    // Pieces that are one in the end are still too many to send.
    let letters = vec![text("x"); CommentBody::MAX_PIECES + 1];
    assert_eq!(refused(letters), CommentBodyError::TooManyPieces);
}

/// The addresses of links, the marks and the mentions are stored with the text, and all of it has one limit.
#[test]
fn a_body_is_limited_by_its_bytes_as_json() {
    let mut line: Vec<Inline> = (0..7).map(|n| linked(&n.to_string(), 2_000)).collect();
    line.push(linked("7", 100));
    let room = CommentBody::MAX_BYTES - bytes(&line);
    assert!((1..1_900).contains(&room), "{room}");
    line.pop();
    line.push(linked("7", 100 + room));
    assert_eq!(bytes(&line), CommentBody::MAX_BYTES);
    CommentBody::try_from(line.clone()).unwrap();
    line.pop();
    line.push(linked("7", 101 + room));
    assert_eq!(refused(line), CommentBodyError::TooLarge);
    let words =
        "a comment has at most 16384 bytes as JSON, with its marks and the addresses of its links";
    assert_eq!(CommentBodyError::TooLarge.to_string(), words);
    // What JSON writes with more letters than one counts as it is written.
    let bells = |count: usize| vec![text(&"\u{7}".repeat(count))];
    CommentBody::try_from(bells(CommentBody::MAX_CHARS)).unwrap();
    let links = vec![linked("a", 2_000), linked("b", 2_000), linked("c", 500)];
    let many = [bells(CommentBody::MAX_CHARS - 3), links].concat();
    assert_eq!(refused(many), CommentBodyError::TooLarge);
}

/// What was taken once is taken again as the same body, from its pieces and from its JSON, at every edge. So what
/// is stored of a comment is never refused when it is read.
#[test]
fn a_body_reads_as_itself_again() {
    let mut largest: Vec<Inline> = (0..7).map(|n| linked(&n.to_string(), 2_000)).collect();
    let room = CommentBody::MAX_BYTES - bytes(&largest) - bytes(&[linked("7", 100)]) + 1;
    largest.push(linked("7", 100 + room));
    let user_id = UserId::generate();
    let id = BlockId::try_from("m1".to_owned()).ok();
    let lines = [
        vec![text(&"line\n".repeat(100))],
        vec![text(&"é".repeat(CommentBody::MAX_CHARS))],
        vec![
            text("a\rb"),
            text("\nc\"\\\u{202e}"),
            Inline::Mention { id, user_id },
        ],
        vec![text("x"); CommentBody::MAX_PIECES],
        largest,
    ];
    for line in lines {
        let body = CommentBody::try_from(line).unwrap();
        let pieces: Vec<Inline> = body.clone().into();
        assert_eq!(CommentBody::try_from(pieces).unwrap(), body);
        let json = serde_json::to_string(&body).unwrap();
        assert!(json.len() <= CommentBody::MAX_BYTES, "{}", json.len());
        assert_eq!(serde_json::from_str::<CommentBody>(&json).unwrap(), body);
    }
}

/// A comment that cannot be read is no comment with an empty text: it says what it is.
#[test]
fn what_a_comment_says_is_text_or_cannot_be_read() {
    let text: CommentBody =
        serde_json::from_value(json!([{ "type": "text", "text": "Yes.", "marks": [] }])).unwrap();
    let said = CommentSaid::Text { text };
    let json = json!({ "kind": "text", "text": [{ "type": "text", "text": "Yes.", "marks": [] }] });
    assert_eq!(serde_json::to_value(&said).unwrap(), json);
    let unreadable = serde_json::to_value(CommentSaid::Unreadable).unwrap();
    assert_eq!(unreadable, json!({ "kind": "unreadable" }));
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

/// A thread is about the whole page, or about the words between two places in its text.
#[test]
fn a_thread_is_about_the_whole_page_or_about_words_of_it() {
    let page: ThreadTarget = serde_json::from_value(json!({ "on": "page" })).unwrap();
    assert_eq!(page, ThreadTarget::Page);
    assert_eq!(serde_json::to_value(page).unwrap(), json!({ "on": "page" }));
    let sent = json!({ "on": "text", "start": "000105", "end": "00010b00" });
    let text: ThreadTarget = serde_json::from_value(sent.clone()).unwrap();
    let ThreadTarget::Text { start, end } = &text else {
        panic!("{text:?}");
    };
    assert_eq!(start.bytes(), [0, 1, 5]);
    assert_eq!(end.bytes(), [0, 1, 11, 0]);
    assert_eq!(serde_json::to_value(text).unwrap(), sent);
}

/// A place in the text is some bytes as hex digits, and at most 64 of them. What they mean is for the page's
/// document to say.
#[test]
fn a_place_in_the_text_is_whole_bytes_in_lower_case_hex() {
    let read = |digits: &str| DocAnchor::try_from(digits.to_owned());
    assert!(read("00").is_ok());
    assert!(read(&"ab".repeat(64)).is_ok());
    for wrong in ["", "0", "000", "0G", "AB", "0x00", " 00", &"ab".repeat(65)] {
        assert!(read(wrong).is_err(), "{wrong:?}");
    }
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
