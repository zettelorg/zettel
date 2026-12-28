//! Older versions of a page: what is different in them, and how one comes back.

use proptest::prelude::*;
use zettel_api::{Block, BlockChange, BlockContent, Inline, Mark, MarkdownLoss, ThreadId};
use zettel_doc::blocks::{Extent, bring_back, compare, count_letters, read, replace};
use zettel_doc::engine::{DocEngine as _, Element};

use crate::generate::{any_page, tidy};
use crate::support::{
    block, block_id, commented, make, marked, page, paragraph, text_block, without_ids,
};

fn lines(lines: &[(&str, &str)]) -> Vec<Block> {
    let blocks = lines.iter();
    blocks
        .map(|(id, line)| block(id, 0, paragraph(line)))
        .collect()
}

/// `=a`, `+a`, `-a`, `>a` for one that has moved, and `a~b`.
fn said(changes: &[BlockChange]) -> Vec<String> {
    let line = |block: &Block| match block.content.as_line() {
        Some((_, [Inline::Text { text, .. }])) => text.clone(),
        Some(_) | None => format!("{block:?}"),
    };
    let changes = changes.iter().map(|change| match change {
        BlockChange::Same { block } => format!("={}", line(block)),
        BlockChange::Added { block } => format!("+{}", line(block)),
        BlockChange::Removed { block } => format!("-{}", line(block)),
        BlockChange::Moved { block } => format!(">{}", line(block)),
        BlockChange::Changed { before, after } => format!("{}~{}", line(before), line(after)),
    });
    changes.collect()
}

#[test]
fn every_block_is_said_once_and_a_removed_one_where_it_was() {
    let older = lines(&[
        ("a", "Eggs"),
        ("b", "Milk"),
        ("c", "Flour"),
        ("d", "Salt"),
        ("e", "Tea"),
    ]);
    let newer = lines(&[
        ("e", "Tea"),
        ("a", "Eggs"),
        ("c", "Brown flour"),
        ("n", "Sugar"),
        ("d", "Salt"),
    ]);
    let changes = compare(&older, &newer);
    assert_eq!(
        said(&changes),
        [
            ">Tea",
            "=Eggs",
            "-Milk",
            "Flour~Brown flour",
            "+Sugar",
            "=Salt"
        ]
    );
    assert_eq!(
        said(&compare(&[], &older[..2])),
        ["+Eggs", "+Milk"],
        "the first version"
    );
    assert_eq!(said(&compare(&older[..1], &[])), ["-Eggs"]);
    assert_eq!(count_letters(&older), "EggsMilkFlourSaltTea".len());
}

/// The same text by another id is the same block: somebody may have cut it out and put it back.
#[test]
fn a_block_that_was_put_back_is_the_same() {
    let older = lines(&[("a", "Eggs"), ("b", "Milk")]);
    let newer = lines(&[("a", "Eggs"), ("n", "Milk")]);
    assert_eq!(said(&compare(&older, &newer)), ["=Eggs", "=Milk"]);
}

/// What `page` becomes when it gets an older version back.
fn brought_back(
    nodes: Vec<zettel_doc::engine::Node>,
    older: Vec<Block>,
) -> (Vec<Block>, Vec<MarkdownLoss>) {
    let mut page = page(nodes);
    let tree = page.tree().unwrap();
    let (wanted, lost) = bring_back(&read(&tree), older);
    make(&mut page, &replace(&tree, &wanted).unwrap());
    let after = read(&page.tree().unwrap());
    (after, lost.into_iter().collect())
}

#[test]
fn a_comment_comes_back_only_if_the_page_still_has_it() {
    let thread_id = ThreadId::try_from("t".to_owned()).unwrap();
    let comment = Mark::Comment { thread_id };
    let words = |marks: &[Mark]| BlockContent::Paragraph {
        text: vec![marked("Eggs", marks)],
    };
    let older = vec![block("a", 0, words(&[Mark::Bold, comment.clone()]))];

    let there = Element::new("textBlock")
        .with_attribute("id", "b")
        .with_child(commented("Milk", "t"));
    let (after, lost) = brought_back(vec![there.into()], older.clone());
    assert_eq!((after, lost), (older.clone(), vec![]));

    let gone = text_block("Milk").with_attribute("id", "b");
    let (after, lost) = brought_back(vec![gone.into()], older);
    let without = vec![block("a", 0, words(&[Mark::Bold]))];
    assert_eq!((after, lost), (without, vec![MarkdownLoss::Comment]));
}

#[test]
fn a_block_that_this_version_does_not_know_comes_back_as_its_text() {
    let unknown = || {
        Element::new("poll")
            .with_attribute("id", "p")
            .with_child(zettel_doc::engine::TextRun::new("Soup or salad?"))
    };
    let older = read(&page(vec![unknown().into()]).tree().unwrap());
    assert!(
        matches!(older[0].content, BlockContent::Unsupported { .. }),
        "{older:?}"
    );

    let line = text_block("Milk").with_attribute("id", "b");
    let (after, lost) = brought_back(vec![line.clone().into(), unknown().into()], older.clone());
    assert_eq!((&after, lost), (&older, vec![]));

    let (after, lost) = brought_back(vec![line.into()], older);
    assert_eq!(after, [block("p", 0, paragraph("Soup or salad?"))]);
    assert_eq!(lost, [MarkdownLoss::UnknownBlock]);
}

fn canvas(id: &str) -> Element {
    Element::new("canvas").with_attribute("id", id)
}

/// Two people who turn a block into two kinds leave two blocks with one id, and a version can be kept before
/// the editor has put that right.
#[test]
fn a_version_with_an_id_twice_comes_back() {
    let line = |id: &str| Element::new("textBlock").with_attribute("id", id);
    let then = vec![line("b0").into(), canvas("b0").into(), line("b1").into()];
    let older = read(&page(then).tree().unwrap());
    let now = vec![canvas("b0").into(), text_block("a").into()];

    let (after, lost) = brought_back(now, older.clone());
    assert_eq!(without_ids(&after), without_ids(&older));
    assert_eq!(lost, []);
    // The block that nobody can write is the one of the page, and the other one is new.
    assert_eq!(after[1].id, Some(block_id("b0")));
    assert_ne!(after[0].id, after[1].id);
}

/// The page has such a block once, so it is that for one block of the version.
#[test]
fn a_block_that_nobody_can_write_stays_once() {
    let plan = || canvas("p").with_child(text_block("Floor plan"));
    let older = read(&page(vec![plan().into(), plan().into()]).tree().unwrap());
    assert_eq!(older[0].id, older[1].id, "as the document has it");

    let (after, lost) = brought_back(vec![plan().into()], older.clone());
    assert_eq!(after[0], older[0]);
    assert_eq!(after[1].content, paragraph("Floor plan"));
    assert_eq!(lost, [MarkdownLoss::UnknownBlock]);
}

/// The page still has both blocks with one id. Nothing is different then, whichever of them has it.
#[test]
fn a_page_with_an_id_twice_gets_its_own_version_back() {
    let now = || {
        vec![
            text_block("Eggs").with_attribute("id", "b0").into(),
            canvas("b0").into(),
        ]
    };
    let older = read(&page(now()).tree().unwrap());
    let mut page = page(now());
    let tree = page.tree().unwrap();
    let (wanted, lost) = bring_back(&older, older.clone());
    assert_eq!(lost.into_iter().collect::<Vec<_>>(), []);
    assert_eq!(replace(&tree, &wanted).unwrap(), []);

    // The other way around, each of the two is found again.
    let turned: Vec<Block> = older.iter().rev().cloned().collect();
    let (wanted, lost) = bring_back(&older, turned.clone());
    assert_eq!(lost.into_iter().collect::<Vec<_>>(), []);
    make(&mut page, &replace(&tree, &wanted).unwrap());
    assert_eq!(
        without_ids(&read(&page.tree().unwrap())),
        without_ids(&turned)
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1_000))]

    /// Whatever an older version has on it, it is never refused.
    #[test]
    fn any_version_can_come_back((now, then) in (any_page(), any_page())) {
        let older = read(&page(then).tree().unwrap());
        let mut page = page(now);
        let tree = page.tree().unwrap();
        let (wanted, lost) = bring_back(&read(&tree), older.clone());
        prop_assert!(!lost.is_empty() || without_ids(&wanted) == without_ids(&older));
        make(&mut page, &replace(&tree, &wanted).unwrap());
        let after = read(&page.tree().unwrap());
        prop_assert_eq!(without_ids(&after), without_ids(&wanted));
    }

    /// The list and the numbers that a person approves a change by come to the same.
    #[test]
    fn a_comparison_has_all_of_both_versions((older, newer) in (any_page(), any_page())) {
        let older = read(&page(older).tree().unwrap());
        // Most of it is as before.
        let mut newer = read(&page(newer).tree().unwrap());
        newer.extend(older.iter().step_by(2).cloned());
        let changes = compare(&older, &newer);

        let shown: Vec<_> = changes.iter().filter_map(|change| match change {
            BlockChange::Same { block } | BlockChange::Added { block } | BlockChange::Moved { block } => Some(block.clone()),
            BlockChange::Changed { after, .. } => Some(after.clone()),
            BlockChange::Removed { .. } => None,
        }).collect();
        // An id that is there twice counts once.
        prop_assert_eq!(without_ids(&shown), without_ids(&tidy(&newer)));

        let count = |fits: fn(&BlockChange) -> bool| changes.iter().filter(|it| fits(it)).count();
        let extent = Extent::between(&older, &newer);
        prop_assert_eq!(extent.gone, count(|it| matches!(it, BlockChange::Removed { .. })));
        prop_assert_eq!(extent.new, count(|it| matches!(it, BlockChange::Added { .. })));
        prop_assert_eq!(extent.moved, count(|it| matches!(it, BlockChange::Moved { .. })));
        prop_assert_eq!(extent.changed, count(|it| matches!(it, BlockChange::Changed { .. })));
        let same = count(|it| matches!(it, BlockChange::Same { .. }));
        prop_assert_eq!(same + extent.gone + extent.moved + extent.changed, older.len());
    }
}
