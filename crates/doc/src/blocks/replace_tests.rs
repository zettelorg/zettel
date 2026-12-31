//! How much work a change may be, whatever is on the page. What a page reads as after it is tried from outside
//! (`tests/blocks/replace.rs`).

use proptest::prelude::*;

use super::*;
use crate::blocks::read;
use crate::engine::TextRun;

/// A line, or something that nobody can write anew.
fn node_of(number: usize, is_fixed: bool) -> Node {
    let id = format!("b{number}");
    let name = if is_fixed { "poll" } else { "textBlock" };
    let element = Element::new(name).with_attribute(attribute::ID, id.as_str());
    let element = element.with_child(TextRun::new(&format!("{}", number % 5)));
    match is_fixed {
        true => element.with_child(Node::Foreign).into(),
        false => element.into(),
    }
}

/// So much the changes are at least: each goes past all that is on the page.
fn work(edits: &[Edit], tree: &Tree) -> usize {
    edits.len() * tree.children.len()
}

/// Every line gets other words, or goes, or changes places with the next one.
fn changed(tree: &Tree, how: &[u8]) -> Vec<Block> {
    let mut wanted = Vec::new();
    for (mut block, how) in read(tree).into_iter().zip(how.iter().cycle()) {
        let is_line = matches!(block.content, BlockContent::Paragraph { .. });
        match how {
            0 if is_line => {
                block.content = BlockContent::Paragraph { text: Vec::new() };
                wanted.push(block);
            }
            1 if is_line => {}
            2 if is_line => wanted.insert(wanted.len().saturating_sub(1), block),
            _ => wanted.push(block),
        }
    }
    wanted
}

/// One such block in the middle would have every change of a long page made by itself, for ten seconds in which nobody can
/// type.
#[test]
fn a_long_page_with_a_block_that_cannot_be_copied_is_changed_in_two() {
    let nodes = (0..20_000).map(|number| node_of(number, number == 10_000));
    let tree = Tree::from(nodes.collect::<Vec<_>>());
    let wanted = changed(&tree, &[0, 3]);
    let edits = replace(&tree, &wanted).unwrap();
    let ranges: Vec<_> = edits
        .iter()
        .map(|edit| match edit {
            Edit::Replace { range, nodes, .. } => (range.clone(), nodes.len()),
            Edit::ReplaceAll { .. }
            | Edit::Insert { .. }
            | Edit::SetAttribute { .. }
            | Edit::ReplaceText { .. }
            | Edit::FormatText { .. }
            | Edit::AddMark { .. }
            | Edit::RemoveMark { .. } => panic!("{edit:?}"),
        })
        .collect();
    assert_eq!(ranges, [(10_002..19_999, 9_997), (0..9_999, 9_999)]);
    assert!(work(&edits, &tree) <= MAX_STEPS);

    // With one after every second line there is no short way, and it is refused as something that cannot be written.
    let nodes = (0..20_000).map(|number| node_of(number, number % 3 == 2));
    let tree = Tree::from(nodes.collect::<Vec<_>>());
    let wanted = changed(&tree, &[0]);
    let refused = replace(&tree, &wanted);
    assert!(
        matches!(refused, Err(WriteError::Unsupported { block: 2, .. })),
        "{:?}",
        refused.map(|edits| edits.len())
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2_000))]

    /// Whatever is on the page and is wanted, no change is more work than there may be, but for one that covers all.
    #[test]
    fn no_change_is_more_work_than_there_may_be(
        page in prop::collection::vec(prop::bool::weighted(0.2), 1..60),
        how in prop::collection::vec(0_u8..5, 1..60),
        most in 0_usize..2_000,
        is_a_version in any::<bool>(),
    ) {
        let nodes = page.iter().enumerate();
        let nodes = nodes.map(|(number, is_fixed)| node_of(number, *is_fixed));
        let tree = Tree::from(nodes.collect::<Vec<_>>());
        let wanted = changed(&tree, &how);
        let unmovable = if is_a_version { Unmovable::Stays } else { Unmovable::IsRefused };
        let known = KnownThreads::default();
        let edits = changes_to(&tree, &wanted, &known, (unmovable, most));
        match edits {
            Ok(edits) => {
                let one = tree.children.len();
                prop_assert!(work(&edits, &tree) <= most.max(one), "{} of {most}", edits.len());
            }
            Err(error) => {
                prop_assert!(page.contains(&true), "{error}");
                // Without such a limit it can be done.
                prop_assert!(changes_to(&tree, &wanted, &known, (unmovable, usize::MAX)).is_ok());
            }
        }
    }
}
