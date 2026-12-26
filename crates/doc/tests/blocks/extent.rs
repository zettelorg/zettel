//! How much a change is about.

use proptest::prelude::*;
use zettel_api::{Block, BlockContent, Inline};
use zettel_doc::blocks::{Extent, SearchText};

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

fn letters(blocks: &[Block]) -> usize {
    let texts = blocks
        .iter()
        .map(|block| SearchText::of(std::slice::from_ref(block)));
    texts
        .map(|text| {
            text.lines()
                .map(|line| line.text.chars().count())
                .sum::<usize>()
        })
        .sum()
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
