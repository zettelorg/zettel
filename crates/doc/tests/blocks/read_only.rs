//! Content that can only be read stays where it is, and nobody brings it to a page: one rule, which whoever has the
//! blocks of a page alone is told in the same words as whoever changes its document.

use proptest::collection::vec;
use proptest::prelude::*;
use zettel_api::Block;
use zettel_doc::blocks::{WriteError, check_new, read, replace};
use zettel_doc::engine::{DocEngine as _, Node};

use crate::generate::any_page;
use crate::support::{block_id, make, page, without_ids};
use crate::tidy::tidy;

/// Blocks of two pages in any order, some of them twice, without their id, or under that of another.
fn wanted(have: &[Block], other: &[Block], picks: &[(prop::sample::Index, u8)]) -> Vec<Block> {
    let mut wanted: Vec<Block> = Vec::new();
    for (pick, what) in picks {
        let from = if *what == 0 { other } else { have };
        if from.is_empty() {
            continue;
        }
        let mut block = pick.get(from).clone();
        match what {
            1 => block.id = None,
            2 => block.id = Some(block_id("b0")),
            3 => block.id = wanted.last().and_then(|above| above.id.clone()),
            _ => {}
        }
        wanted.push(block);
    }
    wanted
}

fn a_page_and_what_is_wanted() -> impl Strategy<Value = (Vec<Node>, Vec<Block>)> {
    let picks = vec((any::<prop::sample::Index>(), 0..12_u8), 0..12);
    (any_page(), any_page(), picks).prop_map(|(now, other, picks)| {
        let blocks = |nodes: &[Node]| read(&page(nodes.to_vec()).tree().unwrap());
        let wanted = wanted(&blocks(&now), &blocks(&other), &picks);
        (now, wanted)
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4_000))]

    #[test]
    fn a_page_refuses_just_what_its_blocks_alone_refuse((now, wanted) in a_page_and_what_is_wanted()) {
        let mut page = page(now);
        let tree = page.tree().unwrap();
        let said: Result<(), WriteError> = check_new(&read(&tree), &wanted);
        match replace(&tree, &wanted) {
            Err(refused) => prop_assert_eq!(said, Err(refused)),
            Ok(edits) => {
                prop_assert_eq!(said, Ok(()));
                make(&mut page, &edits);
                let after = read(&page.tree().unwrap());
                prop_assert_eq!(without_ids(&after), without_ids(&tidy(&wanted)));
            }
        }
    }
}
