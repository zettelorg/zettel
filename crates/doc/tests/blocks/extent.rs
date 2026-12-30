//! How much a change is about.

use proptest::prelude::*;
use zettel_api::{
    Block, BlockContent, FileId, ImageAlign, Inline, LinkHref, LongLines, Mark, TodoState, UserId,
};
use zettel_doc::blocks::Extent;

use crate::generate::any_blocks;
use crate::support::{block, page_id, paragraph};

fn page(lines: &[&str]) -> Vec<Block> {
    let blocks = lines.iter().enumerate();
    blocks
        .map(|(index, line)| block(&format!("b{index}"), 0, paragraph(line)))
        .collect()
}

#[test]
fn every_kind_of_change_is_counted() {
    let have = page(&["one", "two words", "three", "four"]);
    let same = Extent {
        blocks: 4,
        ..Extent::default()
    };
    assert_eq!(Extent::between(&have, &have), same);

    let mut corrected = have.clone();
    corrected[1].content = paragraph("two swords");
    let one = Extent { changed: 1, ..same };
    assert_eq!(Extent::between(&have, &corrected), one);
    corrected[1].content = paragraph("two");
    let word_gone = Extent {
        letters_gone: " words".len(),
        ..one
    };
    assert_eq!(Extent::between(&have, &corrected), word_gone);

    let mut moved = have.clone();
    moved.swap(0, 1);
    assert_eq!(Extent::between(&have, &moved), Extent { moved: 1, ..same });

    let new = [have.as_slice(), &page(&["five"])[..0]].concat();
    assert_eq!(Extent::between(&have, &new), same);
    let mut longer = have.clone();
    longer.push(block("new", 0, paragraph("five")));
    assert_eq!(Extent::between(&have, &longer), Extent { new: 1, ..same });

    let all_gone = Extent {
        gone: 4,
        letters_gone: "onetwo wordsthreefour".len(),
        ..same
    };
    assert_eq!(Extent::between(&have, &[]), all_gone);
}

#[test]
fn an_indent_and_a_link_are_changes_without_letters() {
    let link = Inline::PageLink { page_id: page_id() };
    let text = |link: Option<Inline>| BlockContent::Paragraph {
        text: link.into_iter().collect(),
    };
    let have = [
        block("a", 0, paragraph("x")),
        block("b", 0, text(Some(link))),
    ];
    let mut want = have.clone();
    want[1].content = text(None);
    let changed = Extent {
        blocks: 2,
        changed: 1,
        ..Extent::default()
    };
    let without_the_link = Extent {
        things_gone: 1,
        ..changed
    };
    assert_eq!(Extent::between(&have, &want), without_the_link);
    let mut deeper = have.clone();
    deeper[1] = block("b", 1, have[1].content.clone());
    let formatted = Extent {
        formatted: 1,
        ..changed
    };
    assert_eq!(Extent::between(&have, &deeper), formatted);
}

/// The words stay in all of these, and somebody has to be told all the same.
#[test]
fn a_comment_that_goes_and_a_link_that_leads_elsewhere_are_said() {
    let marked = |marks: Vec<Mark>| {
        let text = "Pay here".to_owned();
        vec![block(
            "a",
            0,
            BlockContent::Paragraph {
                text: vec![Inline::Text { text, marks }],
            },
        )]
    };
    let link = |href: &str| Mark::Link {
        href: LinkHref::try_from(href.to_owned()).unwrap(),
    };
    let comment = Mark::Comment {
        thread_id: crate::support::thread("t1"),
    };
    let changed = Extent {
        blocks: 1,
        changed: 1,
        ..Extent::default()
    };

    let have = marked(vec![link("https://bank.example"), comment.clone()]);
    let evil = marked(vec![link("https://bank.evil"), comment]);
    let elsewhere = Extent {
        led_elsewhere: 1,
        ..changed
    };
    assert_eq!(Extent::between(&have, &evil), elsewhere);
    let bold = marked(vec![Mark::Bold, link("https://bank.example")]);
    let uncommented = Extent {
        comments_gone: 1,
        ..changed
    };
    let expected = Extent {
        formatted: 1,
        ..uncommented
    };
    assert_eq!(Extent::between(&have, &bold), expected);
    // A link that only comes or goes leads nobody astray.
    let plain = marked(vec![]);
    let expected = Extent {
        things_gone: 1,
        ..uncommented
    };
    assert_eq!(Extent::between(&have, &plain), expected);
    assert_eq!(Extent::between(&plain, &evil).led_elsewhere, 0);
    let page = |id| vec![block("a", 0, BlockContent::PageLink { page_id: id })];
    let other = zettel_api::PageId(uuid::Uuid::now_v7());
    assert_eq!(Extent::between(&page(page_id()), &page(other)), elsewhere);
}

/// A search leaves out lines that are this long. Whoever takes one away has to say so.
#[test]
fn all_letters_count_however_long_the_text() {
    let code = |text: String| BlockContent::Code {
        language: None,
        long_lines: LongLines::default(),
        text,
    };
    let long = "x".repeat(3 << 20);
    let have = vec![
        block("a", 0, code(long.clone())),
        block("b", 0, paragraph("two")),
    ];
    let extent = Extent::between(&have, &have[1..]);
    assert_eq!((extent.gone, extent.letters_gone), (1, long.len()));
    let image = BlockContent::Image {
        file_id: None,
        alt: "A cat".to_owned(),
        width: None,
        align: ImageAlign::default(),
    };
    let have = vec![block("a", 0, image)];
    assert_eq!(Extent::between(&have, &[]).letters_gone, 5);
}

fn linked(text: &str, href: &str) -> Inline {
    let href = LinkHref::try_from(href.to_owned()).unwrap();
    let (text, marks) = (text.to_owned(), vec![Mark::Link { href }]);
    Inline::Text { text, marks }
}

fn plain(text: &str) -> Inline {
    let (text, marks) = (text.to_owned(), Vec::new());
    Inline::Text { text, marks }
}

/// Whoever approves a change sees only this. So whatever is not said has to mean that there is only more text.
#[test]
fn everything_that_is_no_text_is_said() {
    let line = |text: Vec<Inline>| BlockContent::Paragraph { text };
    let mention = |user: u128| Inline::Mention {
        id: None,
        user_id: UserId(uuid::Uuid::from_u128(user)),
    };
    let file = |file: u128| Some(FileId(uuid::Uuid::from_u128(file)));
    let image = |id| BlockContent::Image {
        file_id: file(id),
        alt: "A cat".to_owned(),
        width: None,
        align: ImageAlign::default(),
    };
    let todo = |state| BlockContent::Todo {
        text: vec![plain("paid")],
        state,
    };
    let struck = Inline::Text {
        text: "do this".to_owned(),
        marks: vec![Mark::Strike],
    };
    let (a, b) = ("https://a.example", "https://b.example");
    let changed = Extent {
        blocks: 1,
        changed: 1,
        ..Extent::default()
    };
    let formatted = Extent {
        formatted: 1,
        ..changed
    };
    for (what, have, want, expected) in [
        (
            "more text",
            line(vec![plain("one")]),
            line(vec![plain("one two")]),
            changed,
        ),
        (
            "a link on words that were there",
            line(vec![plain("here")]),
            line(vec![linked("here", a)]),
            Extent {
                links_new: 1,
                ..changed
            },
        ),
        (
            "two links that change places",
            line(vec![linked("one", a), plain(" "), linked("two", b)]),
            line(vec![linked("one", b), plain(" "), linked("two", a)]),
            Extent {
                led_elsewhere: 1,
                ..changed
            },
        ),
        (
            "a link that goes",
            line(vec![linked("here", a)]),
            line(vec![plain("here")]),
            Extent {
                things_gone: 1,
                ..changed
            },
        ),
        (
            "another person",
            line(vec![mention(1), plain(" pays")]),
            line(vec![mention(2), plain(" pays")]),
            Extent {
                others_named: 1,
                ..changed
            },
        ),
        (
            "a person who goes",
            line(vec![mention(1), plain(" pays")]),
            line(vec![plain(" pays")]),
            Extent {
                things_gone: 1,
                ..changed
            },
        ),
        (
            "another picture",
            image(1),
            image(2),
            Extent {
                files_exchanged: 1,
                ..changed
            },
        ),
        (
            "a tick",
            todo(TodoState::Open),
            todo(TodoState::Done),
            formatted,
        ),
        (
            "struck out",
            line(vec![plain("do this")]),
            line(vec![struck.clone()]),
            formatted,
        ),
        (
            "struck out no more, with more text",
            line(vec![struck]),
            line(vec![plain("do this now")]),
            formatted,
        ),
        (
            "another kind",
            line(vec![plain("one")]),
            BlockContent::Quote {
                text: vec![plain("one")],
            },
            formatted,
        ),
    ] {
        let (have, want) = ([block("a", 0, have)], [block("a", 0, want)]);
        assert_eq!(Extent::between(&have, &want), expected, "{what}");
    }
    // What goes with a whole block, and what comes with one.
    let have = vec![
        block("a", 0, line(vec![mention(1), mention(2)])),
        block("b", 0, image(1)),
        block("c", 0, paragraph("x")),
    ];
    let gone = Extent::between(&have, &have[2..]);
    assert_eq!((gone.gone, gone.things_gone), (2, 3));
    let come = Extent::between(
        &have[2..],
        &[have[2].clone(), block("d", 0, line(vec![linked("x", a)]))],
    );
    assert_eq!((come.new, come.links_new), (1, 1));
}

fn letters(blocks: &[Block]) -> usize {
    let all = Extent::between(blocks, &[]);
    all.letters_gone
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(500))]

    #[test]
    fn the_numbers_add_up(have in any_blocks(), want in any_blocks()) {
        let extent = Extent::between(&have, &want);
        prop_assert_eq!(extent.blocks, have.len());
        prop_assert_eq!(extent.blocks - extent.gone + extent.new, want.len());
        prop_assert!(extent.changed + extent.moved + extent.gone <= extent.blocks);
        prop_assert!(extent.letters_gone <= letters(&have));
        // Nobody is told that nothing goes when some of the text does.
        let is_shorter = letters(&want) < letters(&have);
        prop_assert!(!is_shorter || extent.letters_gone > 0);
        let nothing = Extent { blocks: have.len(), ..Extent::default() };
        prop_assert_eq!(Extent::between(&have, &have), nothing);
    }
}
