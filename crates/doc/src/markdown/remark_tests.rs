use std::slice;

use zettel_api::{CommentBody, FileId, LinkHref, Mark, PageId, UserId};

use super::super::{NamedThere, Reading, parse_as};
use super::*;

fn names(page: PageId, person: UserId) -> Names {
    Names {
        pages: [(page, "Plan *B*".to_owned().try_into().unwrap())].into(),
        people: [(person, "Ana".to_owned().try_into().unwrap())].into(),
    }
}

fn read(markdown: &str, names: &Names) -> Result<Vec<Inline>, RemarkError> {
    again(markdown, names, &[])
}

/// As a comment that said `before` until now.
fn again(markdown: &str, names: &Names, before: &[Inline]) -> Result<Vec<Inline>, RemarkError> {
    let reading = Reading::Remark(NamedThere::of(before));
    remark(parse_as(markdown, names, &reading).unwrap())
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
fn a_formula_is_text_in_a_comment_on_a_line_of_its_own_and_in_one() {
    let names = names(PageId::generate(), UserId::generate());
    for markdown in ["$$x^2$$", "so $$x^2$$"] {
        assert_eq!(read(markdown, &names).unwrap(), [text(markdown)]);
    }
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
    let (page_id, file_id) = (PageId::generate(), FileId::generate());
    let names = names(page_id, UserId::generate());
    let link = || Mark::Link {
        href: LinkHref::file(file_id),
    };
    let file = |text: &str, marks: Vec<Mark>| Inline::Text {
        text: text.to_owned(),
        marks,
    };
    for line in [
        vec![Inline::PageLink { page_id }],
        vec![file("bill.pdf", vec![link()])],
        // The marks on its name are kept, on all of it and on a part.
        vec![file("bill", vec![Mark::Bold, link()])],
        vec![
            file("the ", vec![link()]),
            file("bill", vec![Mark::Italic, link()]),
        ],
    ] {
        let markdown = render_remark(&line, &names);
        assert_eq!(read(&markdown, &names).unwrap(), line, "{markdown}");
    }
    let written = format!("[**bill**](zettel:file/{})", file_id.0);
    let bold = [file("bill", vec![Mark::Bold, link()])];
    assert_eq!(read(&written, &names).unwrap(), bold);
    let page = render_remark(&[Inline::PageLink { page_id }], &names);
    let plain = format!("[Plan \\*B\\*](zettel:page/{})", page_id.0);
    assert_eq!(page, plain);
}

/// Somebody reads a comment, a page and a person in it get other names, and then the comment comes back with one word
/// changed. Nobody can tell the older names from words of its author, so they are asked.
#[test]
fn an_older_name_of_what_a_comment_names_already_is_refused_with_the_one_of_today() {
    let (page_id, user_id) = (PageId::generate(), UserId::generate());
    let mention = Inline::Mention { id: None, user_id };
    let line = |last: &str| {
        let page = Inline::PageLink { page_id };
        vec![
            mention.clone(),
            text(", see "),
            page,
            Inline::LineBreak,
            text(last),
        ]
    };
    let before = line("Today");
    let old = render_remark(&before, &names(page_id, user_id));
    let changed = old.replace("Today", "Tomorrow");
    let now = Names {
        pages: [(page_id, "Budget".to_owned().try_into().unwrap())].into(),
        people: [(user_id, "Anna Bell".to_owned().try_into().unwrap())].into(),
    };
    let refused = again(&changed, &now, &before).unwrap_err().to_string();
    let (person, page) = (user_id.0, page_id.0);
    for part in [
        "\"@Ana\"".to_owned(),
        format!("`[@Anna Bell](zettel:user/{person})`"),
        "`<!-- -->` before its `]`".to_owned(),
    ] {
        assert!(refused.contains(&part), "{part} is not in {refused}");
    }
    // With the names of today, or none, it is the comment that it was.
    for (ana, plan) in [("@Anna Bell", "Budget"), ("Anna Bell", "Budget"), ("", "")] {
        let corrected = changed.replace("[@Ana]", &format!("[{ana}]"));
        let corrected = corrected.replace("[Plan \\*B\\*]", &format!("[{plan}]"));
        assert_eq!(
            again(&corrected, &now, &before).unwrap(),
            line("Tomorrow"),
            "{corrected}"
        );
    }
    let only_the_page = changed.replace("[@Ana]", "[@Anna Bell]");
    let refused = again(&only_the_page, &now, &before).unwrap_err();
    let refused = refused.to_string();
    assert!(refused.contains("\"Plan *B*\""), "{refused}");
    let today = format!("`[Budget](zettel:page/{page})`");
    assert!(refused.contains(&today), "{refused}");
    // In a comment that does not name them yet, the same words are those of its author.
    let words = |line: &[Inline]| {
        let texts = line.iter().filter_map(|piece| match piece {
            Inline::Text { text, .. } => Some(text.as_str()),
            Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => None,
        });
        texts.collect::<String>()
    };
    let new = words(&read(&changed, &now).unwrap());
    assert!(new.contains("@Ana") && new.contains("Plan *B*"), "{new}");
}

/// Beside a link that shows the name comes another one to the same, or the name gets more words. Nothing of that is
/// dropped.
#[test]
fn new_words_on_what_a_comment_names_already_are_kept_or_refused() {
    let (page_id, user_id) = (PageId::generate(), UserId::generate());
    let names = names(page_id, user_id);
    let mention = Inline::Mention { id: None, user_id };
    let before = [mention.clone(), text(" "), Inline::PageLink { page_id }];
    let with_ids = |markdown: &str| {
        let markdown = markdown.replace("PAGE", &page_id.0.to_string());
        markdown.replace("ANA", &user_id.0.to_string())
    };
    let own = |text: &str| Inline::Text {
        text: text.to_owned(),
        marks: vec![Mark::Link {
            href: LinkHref::page(page_id),
        }],
    };
    let title = || Inline::PageLink { page_id };
    // The words of the link as they are written and as they are read.
    for (markdown, (written, words), expected) in [
        (
            "See [Plan \\*B\\*](zettel:page/PAGE), above all [the March table](zettel:page/PAGE)",
            ("the March table", "the March table"),
            vec![
                text("See "),
                title(),
                text(", above all "),
                own("the March table"),
            ],
        ),
        (
            "[@Ana, please check the sums](zettel:user/ANA)",
            ("@Ana, please check the sums", "@Ana, please check the sums"),
            vec![mention.clone(), text(", please check the sums")],
        ),
        // Its Markdown is kept as it was written.
        (
            "[Plan \\*B\\* from May](zettel:page/PAGE)",
            ("Plan \\*B\\* from May", "Plan *B* from May"),
            vec![own("Plan *B* from May")],
        ),
        // The name of today is only the beginning of it.
        (
            "[@Ana Bell](zettel:user/ANA)",
            ("@Ana Bell", "@Ana Bell"),
            vec![mention.clone(), text(" Bell")],
        ),
    ] {
        let markdown = with_ids(markdown);
        let refused = again(&markdown, &names, &before).unwrap_err().to_string();
        assert!(refused.contains(&format!("\"{words}\"")), "{refused}");
        // By the way out that it says.
        let marked = markdown.replace(&format!("[{written}]"), &format!("[{written}<!-- -->]"));
        assert_ne!(marked, markdown);
        assert_eq!(again(&marked, &names, &before).unwrap(), expected);
        // In a comment that does not name them yet, there is no older name.
        assert_eq!(read(&markdown, &names).unwrap(), expected);
    }
    let long = with_ids(&format!("[{}](zettel:page/PAGE)", "é".repeat(5_000)));
    let refused = again(&long, &names, &before).unwrap_err().to_string();
    assert!(refused.chars().count() < 600, "{refused}");
}

/// A comment can have both: the title of a page, and a link to the same page with words of its author.
#[test]
fn the_authors_own_words_on_a_link_stay_beside_the_title() {
    let page_id = PageId::generate();
    let names = names(page_id, UserId::generate());
    let own = Inline::Text {
        text: "the old plan".to_owned(),
        marks: vec![Mark::Link {
            href: LinkHref::page(page_id),
        }],
    };
    let line = vec![Inline::PageLink { page_id }, text(" or "), own.clone()];
    let markdown = render_remark(&line, &names);
    assert_eq!(again(&markdown, &names, &line).unwrap(), line, "{markdown}");
    // A link that was only words before is no title now.
    let bare = format!("[the old plan](zettel:page/{})", page_id.0);
    assert_eq!(again(&bare, &names, slice::from_ref(&own)).unwrap(), [own]);
}
