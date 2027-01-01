//! What is in the pieces of a page.

use proptest::prelude::*;
use zettel_meaning::{OfText, Piece, cut, cut_comment};
use zettel_text::{Block, BlockKind};

use crate::support::{blocks, body, line, pieces, section};

fn said(title: &str, text: &str) -> Vec<String> {
    let pieces = pieces(title, &body(text));
    pieces.iter().map(|it| it.said().to_string()).collect()
}

fn letters(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// The text of a page once, in its order: its title, each heading where it begins, and the lines.
fn once(pieces: &[Piece<'_, OfText>]) -> String {
    let mut all = String::new();
    let mut above = ("", "".as_ptr());
    all.push_str(pieces.first().map_or("", Piece::title));
    for piece in pieces {
        // The same heading in the next piece is the same bytes, and one that says the same elsewhere is not.
        let heading = (piece.heading(), piece.heading().as_ptr());
        if heading != above {
            all.push_str(piece.heading());
        }
        above = heading;
        all.extend(piece.lines().iter().copied());
    }
    letters(&all)
}

#[test]
fn a_piece_has_the_title_and_the_heading_in_front() {
    let page = "Before\n# Soup\nBoil it.\n\nEat it.\n# Bread\n# Wine\nRed";
    let expected = [
        "Food\nBefore",
        "Food\nSoup\nBoil it.\nEat it.",
        "Food\nBread",
        "Food\nWine\nRed",
    ];
    assert_eq!(said("Food", page), expected);
}

#[test]
fn a_page_without_text_is_its_title() {
    assert_eq!(said("Food", ""), ["Food"]);
    assert_eq!(said(" Food ", " \n# \n\t"), ["Food"]);
    assert_eq!(said("Food", "# Soup"), ["Food\nSoup"]);
    assert_eq!(said("", "# Soup\nHot"), ["Soup\nHot"]);
    assert!(said("", "").is_empty());
    assert!(said(" ", "\n \n#  ").is_empty());
}

#[test]
fn paragraphs_are_joined_as_long_as_there_is_room() {
    let paragraph = "word ".repeat(59);
    let page = [paragraph.as_str(); 7].join("\n");
    let pieces = pieces("Title", &body(&page));
    let lines: Vec<usize> = pieces.iter().map(|piece| piece.lines().len()).collect();
    assert_eq!(lines, [3, 3, 1]);
}

#[test]
fn a_long_title_is_text_as_well() {
    let title = "all of the words ".repeat(40);
    let pieces = pieces(&title, &body("Text\n# Heading\nMore"));
    assert!(
        pieces
            .iter()
            .all(|piece| piece.title() == pieces[0].title())
    );
    assert!(pieces[0].title().len() <= 200);
    assert_eq!(once(&pieces), letters(&format!("{title}TextHeadingMore")));
}

#[test]
fn a_comment_is_in_pieces_of_its_own() {
    let comment = "I would add salt.\n\nAnd pepper.";
    let pieces: Vec<_> = cut_comment("Soup", comment).collect();
    assert_eq!(pieces.len(), 1);
    assert_eq!(
        pieces[0].said().to_string(),
        "Soup\nI would add salt.\nAnd pepper."
    );
    // A comment that says nothing is no piece, not even with the title.
    assert_eq!(cut_comment("Soup", " \n").count(), 0);
}

/// What a title has beyond what stands in front of every piece was said by nobody.
#[test]
fn a_long_title_is_no_part_of_a_comment() {
    let title = "all of the words ".repeat(40);
    let pieces: Vec<_> = cut_comment(&title, "Good.").collect();
    assert_eq!(pieces.len(), 1);
    assert_eq!(pieces[0].lines(), ["Good."]);
    assert!(pieces[0].title().len() <= 200);
    assert_eq!(cut_comment(&title, "").count(), 0);
}

/// A table, or a list of words: each line is as much as a word more.
#[test]
fn a_piece_has_fewer_short_lines() {
    let lines = "ab\n".repeat(1_000);
    let pieces = pieces("Title", &body(&lines));
    assert!(pieces.iter().all(|piece| piece.lines().len() <= 225));
}

#[test]
fn the_same_words_have_the_same_hash() {
    let hash = |title: &str, text: &str| pieces(title, &body(text))[0].hash();
    assert_eq!(hash("Soup", "Hot"), hash("Soup", " Hot "));
    assert_ne!(hash("Soup", "Hot"), hash("Soup", "hot"));
    assert_ne!(hash("Soup", "Hot"), hash("Stew", "Hot"));
}

/// Whoever takes only some of the pieces of a huge page does not wait for the others, nor keep them.
#[test]
fn a_page_is_cut_as_far_as_somebody_asks() {
    let endless = std::iter::repeat(Block {
        kind: BlockKind::Text,
        text: "word",
    });
    assert_eq!(cut("Title", endless).take(3).count(), 3);
}

#[test]
fn a_page_of_eight_megabytes_is_cut_quickly() {
    let word = "x".repeat(zettel_text::SEARCHED_TEXT);
    let one = pieces("Title", &body(&word));
    assert_eq!(one.len(), word.len().div_ceil(900));
    let lines = "Some words that say little.\n".repeat(word.len() / 28);
    assert!(pieces("Title", &body(&lines)).len() > 8_000);
}

proptest! {
    #[test]
    fn no_text_is_lost(title in line(), sections in prop::collection::vec(section(), 0..6)) {
        let blocks = blocks(&sections);
        let text: String = blocks.iter().map(|block| block.text).collect();
        prop_assert_eq!(once(&pieces(&title, &blocks)), letters(&format!("{title}{text}")));
    }

    #[test]
    fn a_piece_is_never_empty_nor_too_long(sections in prop::collection::vec(section(), 0..6)) {
        let pieces = pieces("Title", &blocks(&sections));
        for piece in &pieces {
            let says_title_alone = piece.heading().is_empty() && piece.lines().is_empty();
            prop_assert!(!says_title_alone || pieces.len() == 1);
            prop_assert!(piece.lines().iter().all(|line| !line.trim().is_empty()));
            let lines = piece.lines().iter().map(|line| line.chars().count());
            prop_assert!(lines.sum::<usize>() <= 900);
            prop_assert!(piece.heading().chars().count() <= 200);
        }
    }

    #[test]
    fn an_edit_changes_the_pieces_up_to_the_next_heading(
        before in prop::collection::vec(section(), 0..4),
        (heading, lines) in section(),
        edited in prop::collection::vec(line(), 0..8),
        after in prop::collection::vec(section(), 0..4),
    ) {
        prop_assume!(!heading.trim().is_empty());
        let hashes = |lines: Vec<String>| {
            let page = [before.clone(), vec![(heading.clone(), lines)], after.clone()].concat();
            let hashes = |sections: &[(String, Vec<String>)]| {
                let pieces = pieces("Title", &blocks(sections));
                pieces.iter().map(Piece::hash).collect::<Vec<_>>()
            };
            // A page that begins with no heading has one more piece, for its title alone.
            let begins = if before.is_empty() { Vec::new() } else { hashes(&before) };
            (begins, hashes(&page), hashes(&after))
        };
        // Sections that begin without a heading go on with the one before, so they are no sections.
        prop_assume!(after.iter().all(|(heading, _)| !heading.trim().is_empty()));
        prop_assume!(before.iter().any(|(heading, _)| !heading.trim().is_empty()) || before.is_empty());
        for lines in [lines, edited] {
            let (begins, page, ends) = hashes(lines);
            prop_assert!(page.starts_with(&begins));
            prop_assert!(after.is_empty() || page.ends_with(&ends));
        }
    }
}
