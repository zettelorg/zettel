//! Older versions of a page: what is different in them, and how one comes back.

use proptest::prelude::*;
use zettel_api::{Block, BlockChange, BlockContent, Inline, Mark, MarkdownLoss};
use zettel_doc::blocks::{
    KnownThreads, bring_back, compare, count_letters, put_back_among, read, replace, replace_among,
};
use zettel_doc::engine::{DocEngine as _, Edit, Element, Node, NodePath, Tree};

use crate::generate::any_page;
use crate::support::{
    block, block_id, commented, make, marked, page, paragraph, text_block, without_ids,
};
use crate::tidy::tidy;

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

/// What `page` becomes when it gets an older version back, and no thread of it is stored.
fn brought_back(
    nodes: Vec<zettel_doc::engine::Node>,
    older: Vec<Block>,
) -> (Vec<Block>, Vec<MarkdownLoss>) {
    brought_back_among(nodes, older, &KnownThreads::default())
}

/// The same for a page whose threads are `known`.
fn brought_back_among(
    nodes: Vec<zettel_doc::engine::Node>,
    older: Vec<Block>,
    known: &KnownThreads,
) -> (Vec<Block>, Vec<MarkdownLoss>) {
    let mut page = page(nodes);
    let tree = page.tree().unwrap();
    let (wanted, lost) = bring_back(&read(&tree), older, known);
    make(&mut page, &replace_among(&tree, &wanted, known).unwrap());
    let after = read(&page.tree().unwrap());
    (after, lost.into_iter().collect())
}

/// A comment is not part of a version. Its mark comes back with the words if its thread is still there, also
/// when no word of the page carries it any more. The mark of a thread that was deleted stays out, whether or
/// not the page still has it somewhere.
#[test]
fn a_comment_comes_back_only_if_its_thread_is_still_there() {
    let thread_id = crate::support::thread("t");
    let comment = Mark::Comment { thread_id };
    let words = |marks: &[Mark]| BlockContent::Paragraph {
        text: vec![marked("Eggs", marks)],
    };
    let older = vec![block("a", 0, words(&[Mark::Bold, comment.clone()]))];
    let known: KnownThreads = [thread_id].into_iter().collect();
    let without = vec![block("a", 0, words(&[Mark::Bold]))];

    // The thread is there and lost its words: it is on them again.
    let detached = || text_block("Milk").with_attribute("id", "b");
    let (after, lost) = brought_back_among(vec![detached().into()], older.clone(), &known);
    assert_eq!((after, lost), (older.clone(), vec![]));

    // It was deleted since.
    let (after, lost) = brought_back(vec![detached().into()], older.clone());
    assert_eq!(
        (after, lost),
        (without.clone(), vec![MarkdownLoss::Comment])
    );

    // It was deleted, and its mark is still on other words of the page: that is the mark of no thread.
    let left_over = Element::new("textBlock")
        .with_attribute("id", "b")
        .with_child(commented("Milk", "t"));
    let (after, lost) = brought_back(vec![left_over.into()], older);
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

/// The unknown blocks of a page, each with something in it that no editor writes: nobody can write one of them anew.
fn with_foreign(mut page: Vec<Node>) -> Tree {
    for node in &mut page {
        if let Node::Element(element) = node
            && !["textBlock", "codeBlock", "table"].contains(&element.name.as_str())
        {
            element.name = "canvas".to_owned();
            element.children.push(Node::Foreign);
        }
    }
    Tree::from(page)
}

/// Where each block that nobody can write anew is on the page, and whether any of the changes goes over it.
fn is_left_alone(tree: &Tree, edits: &[Edit], place: usize) -> bool {
    let goes_over = |edit: &Edit| match edit {
        Edit::Replace { parent, range, .. } => *parent == NodePath::ROOT && range.contains(&place),
        Edit::ReplaceAll { .. } => true,
        Edit::Insert { .. }
        | Edit::SetAttribute { .. }
        | Edit::ReplaceText { .. }
        | Edit::FormatText { .. }
        | Edit::AddMark { .. }
        | Edit::RemoveMark { .. } => false,
    };
    place < tree.children.len() && !edits.iter().any(goes_over)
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
    let (wanted, lost) = bring_back(&older, older.clone(), &KnownThreads::default());
    assert_eq!(lost.into_iter().collect::<Vec<_>>(), []);
    assert_eq!(replace(&tree, &wanted).unwrap(), []);

    // The other way around, each of the two is found again.
    let turned: Vec<Block> = older.iter().rev().cloned().collect();
    let (wanted, lost) = bring_back(&older, turned.clone(), &KnownThreads::default());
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
        let (wanted, lost) = bring_back(&read(&tree), older.clone(), &KnownThreads::default());
        prop_assert!(!lost.is_empty() || without_ids(&wanted) == without_ids(&older));
        make(&mut page, &replace(&tree, &wanted).unwrap());
        let after = read(&page.tree().unwrap());
        prop_assert_eq!(without_ids(&after), without_ids(&wanted));
    }

    /// The same for blocks that cannot be moved, wherever the version has them: it is never refused, and each of them that is
    /// still wanted stays where it is.
    #[test]
    fn a_version_comes_back_around_what_cannot_be_moved(
        (now, turn) in (any_page(), 0_usize..20)
    ) {
        let tree = with_foreign(now);
        prop_assume!(!tree.children.contains(&Node::Foreign));
        let have = read(&tree);
        let mut older = have.clone();
        older.reverse();
        older.rotate_left(turn % have.len().max(1));
        let known = KnownThreads::default();
        let (wanted, _) = bring_back(&have, older, &known);
        let edits = put_back_among(&tree, &wanted, &known);
        prop_assert!(edits.is_ok(), "{edits:?}");
        let edits = edits.unwrap();
        let nodes = tree.children.iter().enumerate();
        let fixed = nodes.filter(
            |(_, node)| matches!(node, Node::Element(it) if it.children.contains(&Node::Foreign)),
        );
        let stay = fixed.filter(|(place, _)| is_left_alone(&tree, &edits, *place));
        // One without an id comes back as its text, and is not wanted then.
        let unknown = |block: &&Block| matches!(block.content, BlockContent::Unsupported { .. });
        prop_assert_eq!(stay.count(), wanted.iter().filter(unknown).count(), "{:?}", edits);
    }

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

        let of_the_older = changes.iter().filter(|it| !matches!(it, BlockChange::Added { .. }));
        prop_assert_eq!(of_the_older.count(), older.len());
    }
}
