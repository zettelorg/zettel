//! What must hold for Markdown in both directions.

use proptest::prelude::*;
use zettel_api::{Block, BlockContent};
use zettel_doc::blocks::{lines_mut, whole_formulas};
use zettel_doc::markdown::render;

use crate::generate::{any_blocks, any_markdown, plain_blocks};
use crate::markdown_support::{names, parse};
use crate::support::without_ids;
use crate::tidy::tidy;

/// Leaves out the numbers that an item has without them.
fn without_needless_numbers(blocks: &[Block]) -> Vec<Block> {
    let mut blocks = blocks.to_vec();
    let mut last: Vec<Option<u32>> = Vec::new();
    for block in &mut blocks {
        let level = usize::from(block.indent.get());
        let before = last.get(level).copied().flatten();
        last.resize(level, None);
        last.push(None);
        if let BlockContent::Numbered { start, .. } = &mut block.content {
            let expected = before.map_or(1, |before| before + 1);
            last[level] = Some(start.unwrap_or(expected));
            *start = start.filter(|start| *start != expected);
        }
    }
    blocks
}

/// Markdown has a formula as one: what has a mark on a part of it comes back without that.
fn with_whole_formulas(mut blocks: Vec<Block>) -> Vec<Block> {
    for block in &mut blocks {
        for line in lines_mut(&mut block.content) {
            *line = whole_formulas(std::mem::take(line));
        }
    }
    blocks
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2_000))]

    #[test]
    fn blocks_come_back_from_markdown(blocks in plain_blocks()) {
        let rendered = render(&blocks, &names()).unwrap();
        prop_assert!(rendered.lost.is_empty(), "{:?}", rendered.lost);
        let parsed = parse(&rendered.markdown).unwrap();
        let wanted = with_whole_formulas(tidy(&blocks));
        let wanted = without_needless_numbers(&without_ids(&wanted));
        prop_assert_eq!(&parsed.blocks, &wanted, "\n{}", rendered.markdown);
        prop_assert!(parsed.lost.is_empty(), "{:?}", parsed.lost);
    }

    #[test]
    fn a_second_time_changes_nothing(blocks in any_blocks()) {
        let first = parse(&render(&blocks, &names()).unwrap().markdown).unwrap();
        let again = render(&first.blocks, &names()).unwrap();
        let second = parse(&again.markdown).unwrap();
        prop_assert_eq!(&second.blocks, &first.blocks, "\n{}", again.markdown);
    }

    #[test]
    fn no_text_is_lost_in_silence((markdown, words) in any_markdown()) {
        let parsed = parse(&markdown).unwrap();
        prop_assert_eq!(&tidy(&parsed.blocks), &parsed.blocks);
        if parsed.lost.is_empty() {
            let text = serde_json::to_string(&parsed.blocks).unwrap();
            for word in (0..words).map(|word| format!("w{word}w")) {
                prop_assert!(text.contains(&word), "{word} is missing: {text}");
            }
        }
        // And the blocks come back from the Markdown that they give.
        let rendered = render(&parsed.blocks, &names()).unwrap();
        if rendered.lost.is_empty() {
            let again = parse(&rendered.markdown).unwrap();
            let again = without_needless_numbers(&again.blocks);
            prop_assert_eq!(again, parsed.blocks, "\n{}", rendered.markdown);
        }
    }

    /// Whoever reads the same names, and only they, has the same Markdown and the same fingerprint.
    #[test]
    fn a_fingerprint_changes_with_the_names_that_are_written(blocks in any_blocks()) {
        let before = render(&blocks, &names()).unwrap();
        prop_assert_eq!(names().fingerprint(&blocks), before.names);
        let mut without_page = names();
        without_page.pages.clear();
        let mut without_person = names();
        without_person.people.clear();
        for names in [without_page, without_person] {
            let after = render(&blocks, &names).unwrap();
            prop_assert_eq!(after.names == before.names, after.markdown == before.markdown);
        }
    }
}
