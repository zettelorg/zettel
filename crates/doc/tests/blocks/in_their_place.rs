//! What somebody types while a program writes the page anew is in the paragraph that they typed it into, or in
//! none: never in another one.

use proptest::prelude::*;
use zettel_api::{BlockContent, TableRow};
use zettel_doc::blocks::{read, replace, write};
use zettel_doc::engine::{DocEngine, NodePath};
use zettel_doc::markdown::{Exchange, Names, Occurs, Rewrite, render, rewrite};

use crate::changes::while_typing;
use crate::changes_tables::data;
use crate::support::{block, page, paragraph};

const MILK: &str = "Remember to buy the milk and the bread on Monday.";
const TRAIN: &str = "The train to Oslo leaves at nine from the main station.";
/// Changed at both ends, and still the same reminder.
const MILK_NOW: &str = "Please remember to buy the milk and the bread tomorrow?";

/// The Markdown of each block after a program has changed the page, and somebody has typed ` TYPED` at the same time.
fn typed_into(
    blocks: Vec<BlockContent>,
    (at, offset): (impl Into<NodePath>, usize),
    wanted: Rewrite<'_>,
) -> Vec<String> {
    let named = blocks.into_iter().enumerate();
    let blocks: Vec<_> = named
        .map(|(n, content)| block(&format!("b{n}"), 0, content))
        .collect();
    let mut page = page(write(&blocks).unwrap());
    let tree = page.tree().unwrap();
    let new = rewrite(&read(&tree), &Names::default(), wanted).unwrap();
    let edits = replace(&tree, &new.blocks).unwrap();
    while_typing(&mut page, at, offset, &edits);
    let blocks = read(&page.tree().unwrap()).into_iter();
    let markdown = blocks.map(|block| render(&[block], &Names::default()).unwrap().markdown);
    markdown.map(|text| text.trim_end().to_owned()).collect()
}

fn lines(lines: &[&str]) -> Vec<BlockContent> {
    lines.iter().map(|line| paragraph(line)).collect()
}

#[test]
fn a_paragraph_that_was_changed_at_both_ends_is_still_the_same() {
    let typed = "Please remember to buy the milk TYPED and the bread tomorrow?";
    // Behind "milk".
    let place = |line: usize| ([line, 0], 24);
    let page = format!("Top\n\n{TRAIN}\n\n{MILK_NOW}\n\nEnd\n");
    let now = typed_into(
        lines(&["Top", MILK, "End"]),
        place(1),
        Rewrite::Whole(&page),
    );
    assert_eq!(now, ["Top", TRAIN, typed, "End"], "with a new one above it");

    let page = format!("Top\n\n{MILK_NOW}\n\nEnd\n");
    let have = lines(&["Top", TRAIN, MILK, "End"]);
    let now = typed_into(have, place(2), Rewrite::Whole(&page));
    assert_eq!(now, ["Top", typed, "End"], "without the one above it");
}

/// As most assistants write.
#[test]
fn pieces_that_were_exchanged_leave_a_paragraph_the_same() {
    let piece = |old: &str, new: String| Exchange {
        old: old.to_owned(),
        new,
        occurs: Occurs::Once,
    };
    let pieces = [
        piece("Remember", format!("{TRAIN}\n\nPlease remember")),
        piece("on Monday.", "tomorrow?".to_owned()),
    ];
    let have = lines(&["Top", MILK, "End"]);
    let now = typed_into(have, ([1, 0], 24), Rewrite::Pieces(&pieces));
    let typed = "Please remember to buy the milk TYPED and the bread tomorrow?";
    assert_eq!(now, ["Top", TRAIN, typed, "End"]);
}

/// The editor of whoever types puts it back, in a line of its own.
#[test]
fn a_paragraph_that_says_something_else_is_another_one() {
    for offset in [0, 24, MILK.len()] {
        let page = format!("Top\n\n{TRAIN}\n\nEnd\n");
        let have = lines(&["Top", MILK, "End"]);
        let now = typed_into(have, ([1, 0], offset), Rewrite::Whole(&page));
        assert_eq!(now, ["Top", TRAIN, "End"], "typed at {offset}");
    }
}

/// Nothing tells two short lines apart but their place. A new word there is a correction.
#[test]
fn a_short_line_stays_the_same_whatever_it_says() {
    let have = lines(&["Top", "Milk", "End"]);
    let now = typed_into(have, ([1, 0], 4), Rewrite::Whole("Top\n\nBread\n\nEnd\n"));
    assert_eq!(now, ["Top", "Bread TYPED", "End"]);
}

/// "the" and "and" are in both sentences, and are no place to put something. It is all in one piece beside the new one.
#[test]
fn words_that_two_sentences_share_by_chance_hold_no_text() {
    let new =
        "Olga will buy the bread, the cheese and the apples, and Adam can remember to get wine.";
    let old = "Remember to buy the milk and the bread and the wine on Monday after work.";
    for (offset, _) in old.match_indices(' ') {
        let have = lines(&["Top", old, "End"]);
        let now = typed_into(
            have,
            ([1, 0], offset),
            Rewrite::Whole(&format!("Top\n\n{new}\n\nEnd\n")),
        );
        let [start, end] = [format!(" TYPED{new}"), new.replace("wine.", "wine TYPED.")];
        assert!([start, end].contains(&now[1]), "typed at {offset}: {now:?}");
    }
}

#[test]
fn a_row_that_was_changed_in_all_of_its_cells_is_still_the_same() {
    let row = |cells: &[&str]| TableRow {
        cells: cells.iter().map(|line| data(line)).collect(),
    };
    let rows = vec![
        row(&["What", "Who"]),
        row(&["Buy the milk and the bread", "Olga"]),
        row(&["Clean the kitchen", "Adam"]),
    ];
    let markdown = "| What | Who |\n| --- | --- |\n| Book a train to Oslo | Mia |\n\
        | Please buy the milk and the bread today | Olga and Adam |\n| Clean the kitchen | Adam |\n";
    let have = vec![BlockContent::Table { rows }];
    let now = typed_into(have, ([0, 1, 0, 0], 12), Rewrite::Whole(markdown));
    let typed = "Please buy the milk TYPED and the bread today";
    assert!(now[0].contains(typed), "{}", now[0]);
}

/// What a program does with a paragraph.
#[derive(Debug, Clone, Copy)]
enum Fate {
    Stays,
    InTheMiddle,
    AtBothEnds,
    Goes,
}

/// Each paragraph has words that no other one has.
fn words(paragraph: usize) -> Vec<String> {
    let letters = ('a'..='h').map(|letter| format!("{letter}word{paragraph}"));
    letters.collect()
}

fn after(paragraph: usize, fate: Fate) -> Option<String> {
    let mut words = words(paragraph);
    match fate {
        Fate::Stays => {}
        Fate::InTheMiddle => words[3] = "middle".to_owned(),
        Fate::AtBothEnds => {
            words[0] = "Now".to_owned();
            words[7] = "then".to_owned();
        }
        Fate::Goes => return None,
    }
    Some(format!("{}.", words.join(" ")))
}

fn a_fate() -> impl Strategy<Value = Fate> {
    prop_oneof![
        Just(Fate::Stays),
        Just(Fate::InTheMiddle),
        Just(Fate::AtBothEnds),
        Just(Fate::Goes),
    ]
}

proptest! {
    /// Any paragraph can go, be changed or get a new one above it, all with one change.
    #[test]
    fn typed_text_never_goes_to_another_paragraph(
        fates in prop::collection::vec((a_fate(), any::<bool>()), 1..7),
        typing in any::<prop::sample::Index>(),
        word in 1_usize..8,
    ) {
        let have: Vec<_> = (0..fates.len()).map(|n| format!("{}.", words(n).join(" "))).collect();
        let have: Vec<_> = have.iter().map(String::as_str).collect();
        let mut wanted = Vec::new();
        for (n, (fate, is_below_a_new_one)) in fates.iter().enumerate() {
            if *is_below_a_new_one {
                wanted.push(format!("{}.", words(100 + n).join(" ")));
            }
            wanted.extend(after(n, *fate));
        }
        let typing = typing.index(fates.len());
        let offset = words(typing)[..word].join(" ").len();
        let now = typed_into(lines(&have), ([typing, 0], offset), Rewrite::Whole(&wanted.join("\n\n")));
        let typed: Vec<_> = now.iter().filter(|line| line.contains("TYPED")).collect();
        let own = &words(typing)[1..3];
        let is_in_place = typed.iter().all(|line| own.iter().all(|word| line.contains(word.as_str())));
        prop_assert!(is_in_place, "typed into {typing}: {now:#?}");
        prop_assert_eq!(typed.len(), usize::from(!matches!(fates[typing].0, Fate::Goes)));
    }
}
