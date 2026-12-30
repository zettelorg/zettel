use zettel_api::{CommentBody, FileId, PageId, UserId};

use super::super::parse;
use super::*;

fn names(page: PageId, person: UserId) -> Names {
    Names {
        pages: [(page, "Plan *B*".to_owned().try_into().unwrap())].into(),
        people: [(person, "Ana".to_owned().try_into().unwrap())].into(),
    }
}

fn read(markdown: &str, names: &Names) -> Result<Vec<Inline>, RemarkError> {
    remark(parse(markdown, names).unwrap())
}

fn text(text: &str) -> Inline {
    Inline::Text {
        text: text.to_owned(),
        marks: Vec::new(),
    }
}

#[test]
fn paragraphs_are_lines_of_a_comment_and_names_are_people_and_pages() {
    let (page_id, user_id) = (PageId::generate(), UserId::generate());
    let names = names(page_id, user_id);
    let markdown = format!(
        "Is **that** right, [@Ana](zettel:user/{})?\\\nSee\n\n[Plan \\*B\\*](zettel:page/{})\n\nThanks",
        user_id.0, page_id.0
    );
    let bold = Inline::Text {
        text: "that".to_owned(),
        marks: vec![Mark::Bold],
    };
    let line = [
        text("Is "),
        bold,
        text(" right, "),
        Inline::Mention { id: None, user_id },
        text("?"),
        Inline::LineBreak,
        text("See"),
        Inline::LineBreak,
        Inline::PageLink { page_id },
        Inline::LineBreak,
        text("Thanks"),
    ];
    let read = read(&markdown, &names).unwrap();
    assert_eq!(CommentBody::try_from(read).unwrap().as_slice(), line);
}

#[test]
fn what_no_comment_has_is_named_and_not_left_out() {
    let nobody = Names::default();
    let file = FileId::generate().0;
    for (markdown, what) in [
        ("# Title".to_owned(), "a heading"),
        ("Yes:\n\n- one\n- two".to_owned(), "a list"),
        ("- [ ] do it".to_owned(), "a list"),
        ("> said".to_owned(), "a quote"),
        ("```\ncode\n```".to_owned(), "a block of code"),
        ("a\n\n---".to_owned(), "a line across it"),
        ("|a|\n|-|\n|b|".to_owned(), "a table"),
        (format!("![x](zettel:file/{file})"), "a picture"),
        (
            "[x](https://example.org \"embed\")".to_owned(),
            "shown as a card",
        ),
        (
            "see [x](https://example.org \"more\") there".to_owned(),
            "the title behind",
        ),
        (
            "see [x](javascript:alert(1)) there".to_owned(),
            "the address",
        ),
    ] {
        let refused = read(&markdown, &nobody).unwrap_err().to_string();
        assert!(refused.contains(what), "{markdown:?}: {refused}");
    }
}

/// Such a paragraph is a block on a page, and a piece of the line here.
#[test]
fn what_is_alone_in_a_comment_comes_back_as_it_was() {
    let page_id = PageId::generate();
    let names = names(page_id, UserId::generate());
    let file = Inline::Text {
        text: "bill.pdf".to_owned(),
        marks: vec![Mark::Link {
            href: LinkHref::file(FileId::generate()),
        }],
    };
    for line in [vec![Inline::PageLink { page_id }], vec![file]] {
        let markdown = render_remark(&line, &names);
        assert_eq!(read(&markdown, &names).unwrap(), line, "{markdown}");
    }
    let page = render_remark(&[Inline::PageLink { page_id }], &names);
    let plain = format!("[Plan \\*B\\*](zettel:page/{})", page_id.0);
    assert_eq!(page, plain);
}
