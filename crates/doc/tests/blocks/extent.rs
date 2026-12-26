//! How much a change is about.

use proptest::prelude::*;
use zettel_api::{Block, BlockContent, Inline, LinkHref, Mark, ThreadId};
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
    assert_eq!(Extent::between(&have, &want), changed);
    let mut deeper = have.clone();
    deeper[1] = block("b", 1, have[1].content.clone());
    assert_eq!(Extent::between(&have, &deeper), changed);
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
        thread_id: ThreadId::try_from("t1".to_owned()).unwrap(),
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
    assert_eq!(Extent::between(&have, &bold), uncommented);
    // A link that only comes or goes leads nobody astray.
    let plain = marked(vec![]);
    assert_eq!(Extent::between(&have, &plain), uncommented);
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
    };
    let have = vec![block("a", 0, image)];
    assert_eq!(Extent::between(&have, &[]).letters_gone, 5);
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
