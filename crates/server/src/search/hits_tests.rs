use zettel_api::{Block, BlockContent, HeadingLevel, Inline};
use zettel_find::{Stage, Steps, TitleIndex, Typing};

use super::*;

#[test]
fn a_word_is_shown_as_it_was_typed() {
    for (text, folded, shown) in [
        ("annual Übermut, please", "ubermut", "Übermut"),
        ("(Café)", "cafe", "Café"),
        // One of several in one piece of text is shown as the analyzer has it.
        ("wi-fi", "fi", "fi"),
        ("something else", "soup", "soup"),
    ] {
        assert_eq!(as_typed(text, folded), shown);
    }
}

/// A long text is read in parts, and a piece of the third one stands under a heading of the first.
#[test]
fn a_piece_far_down_has_its_heading() {
    let words = |text: &str| {
        let (text, marks) = (text.to_owned(), Vec::new());
        vec![Inline::Text { text, marks }]
    };
    let line = |text: &str| Block::new(BlockContent::Paragraph { text: words(text) });
    let heading = |text: &str| {
        let level = HeadingLevel::Two;
        Block::new(BlockContent::Heading {
            level,
            text: words(text),
        })
    };
    let long = "It was warm, and nothing happened at all. ".repeat(PART / 80);
    let mut blocks = vec![heading("Winter"), line("Snow."), heading("Summer")];
    blocks.extend((0..5).map(|_| line(&long)));
    blocks.push(line("Then a swordfish came by."));
    let text = SearchText::of(&blocks);
    let nothing = TitleIndex::default();
    let mut steps = Steps::new("swordfish", Typing::Finished, &nothing);
    let step = std::iter::from_fn(|| steps.next(0, &nothing)).find(|it| it.stage == Stage::Typed);
    let terms = Marks::of_step(&step.unwrap(), "swordfish", Typing::Finished);
    let found = first_found(&text, &terms).unwrap();
    assert_eq!(found.heading.as_deref(), Some("Summer"));
    assert_eq!(found.start, zettel_text::Edge::Elided);
}
