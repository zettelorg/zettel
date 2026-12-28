//! A page for a reader who is told of nobody.

use proptest::prelude::*;
use zettel_api::{Block, Inline};
use zettel_doc::blocks::{lines_mut, links, without_people};

use crate::generate::any_blocks;

/// The pieces of every line, and how many of them mention somebody.
fn pieces(blocks: &mut [Block]) -> (usize, usize) {
    let lines = blocks.iter_mut().flat_map(|it| lines_mut(&mut it.content));
    let pieces: Vec<&Inline> = lines.flat_map(|line| line.iter()).collect();
    let is_mention = |piece: &&&Inline| matches!(piece, Inline::Mention { .. });
    (pieces.len(), pieces.iter().filter(is_mention).count())
}

proptest! {
    #[test]
    fn a_page_without_people_names_nobody_and_is_the_same_otherwise(mut blocks in any_blocks()) {
        let before = links(&blocks);
        let (all, _) = pieces(&mut blocks);
        let kinds: Vec<_> = blocks.iter().map(|it| (it.id.clone(), it.indent)).collect();

        without_people(&mut blocks);

        let after = links(&blocks);
        prop_assert!(after.people.is_empty());
        prop_assert_eq!(&after.pages, &before.pages);
        prop_assert_eq!(&after.files, &before.files);
        prop_assert_eq!(pieces(&mut blocks), (all, 0));
        let still: Vec<_> = blocks.iter().map(|it| (it.id.clone(), it.indent)).collect();
        prop_assert_eq!(still, kinds);
        let text = serde_json::to_string(&blocks).unwrap();
        prop_assert!(!text.contains("user_id"), "{}", text);
    }
}
