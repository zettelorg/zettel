//! What must hold for any blocks.

use std::collections::HashSet;

use proptest::collection::vec;
use proptest::prelude::*;
use zettel_api::Block;
use zettel_doc::blocks::{read, replace, write};
use zettel_doc::engine::DocEngine;

use crate::generate::any_blocks;
use crate::support::{block_id, make, page, through_a_document, without_ids};
use crate::tidy::tidy;

/// Another version of a page: blocks of the first one, in some order and some changed, among others.
fn versions() -> impl Strategy<Value = (Vec<Block>, Vec<Block>)> {
    (
        any_blocks(),
        any_blocks(),
        vec((any::<prop::sample::Index>(), 0..10_u8), 0..10),
    )
        .prop_map(|(have, new, picks)| {
            let mut want = Vec::new();
            let mut new = new.into_iter();
            for (pick, what) in picks {
                let mut next = new.next().map(|block| Block {
                    id: Some(block_id(&format!("n{}", want.len()))),
                    ..block
                });
                if !have.is_empty() && what < 8 {
                    let mut old = pick.get(&have).clone();
                    match (what, next) {
                        (0, Some(new)) => old.content = new.content,
                        (1, Some(new)) => old.indent = new.indent,
                        (2, _) => old.id = None,
                        (_, _) => {}
                    }
                    next = Some(old);
                }
                want.extend(next);
            }
            (have, want)
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1_000))]

    #[test]
    fn blocks_come_back_from_a_document(blocks in any_blocks()) {
        let read = through_a_document(&blocks);
        prop_assert_eq!(read, tidy(&blocks));
    }

    #[test]
    fn the_changes_make_the_wanted_page((have, want) in versions()) {
        let mut page = page(write(&have).unwrap());
        let before = page.tree().unwrap();
        let edits = replace(&before, &want).unwrap();
        make(&mut page, &edits);
        let after = read(&page.tree().unwrap());

        let ids: Vec<_> = after.iter().map(|block| &block.id).collect();
        let different: HashSet<_> = ids.iter().collect();
        prop_assert_eq!(different.len(), ids.len(), "{:?}", ids);

        // An id that is not given, or is given twice, is up to the page.
        let mut seen = Vec::new();
        for (have, want) in after.iter().zip(&want) {
            if let Some(id) = &want.id
                && !seen.contains(id)
            {
                prop_assert_eq!(have.id.as_ref(), Some(id));
                seen.push(id.clone());
            }
        }
        let want = tidy(&want);
        prop_assert_eq!(without_ids(&after), without_ids(&want));

        // Nothing is left to do.
        prop_assert_eq!(replace(&page.tree().unwrap(), &after).unwrap(), vec![]);
        prop_assert_eq!(replace(&page.tree().unwrap(), &without_ids(&want)).unwrap(), vec![]);
    }
}
