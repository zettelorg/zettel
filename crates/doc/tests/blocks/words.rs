//! Places on a page that somebody names by the words that stand there.

use proptest::prelude::*;
use zettel_api::{Block, BlockContent, HeadingLevel, Inline, Mark, PageTitle, ThreadTarget};
use zettel_doc::blocks::{COMMENT_RANGE, read, thread_target, write, write_inside};
use zettel_doc::engine::{
    DocEngine, Edit, Element, Node, NodePath, OctoEngine, TextPlace, TextRun,
};
use zettel_doc::markdown::render;
use zettel_doc::words::{
    HeadingError, Likeness, MOST_HEADINGS, NotOne, QuoteError, headings, quoted, section, under,
    without_title,
};

use crate::generate::any_page;
use crate::markdown_support::{
    bulleted, code, heading, line, names, one, page, read as blocks_of, table, toggle,
};
use crate::support::{self, link, marked, page_id, paragraph, text, user_id};

fn open(blocks: &[Block]) -> OctoEngine {
    support::page(write(blocks).unwrap())
}

/// The text of the document that a comment on the quote would lie on, piece by piece.
fn words(blocks: &[Block], quote: &str) -> Result<Vec<String>, QuoteError> {
    let page = open(blocks);
    let tree = page.tree().unwrap();
    let places = quoted(&tree, &names(), quote)?;
    let range = page.range_between(tree.revision(), &places).unwrap();
    assert!(matches!(
        thread_target(&range),
        Ok(ThreadTarget::Text { .. })
    ));
    Ok(page.text_to_mark(&range, COMMENT_RANGE).unwrap())
}

fn mention() -> Inline {
    Inline::Mention {
        id: None,
        user_id: user_id(),
    }
}

#[test]
fn a_quote_is_found_over_marks_and_as_markdown() {
    let have = page(vec![
        (0, heading(HeadingLevel::Two, "Plan")),
        (
            0,
            BlockContent::Paragraph {
                text: vec![
                    text("We "),
                    marked("leave", &[Mark::Bold]),
                    text(" on 5 * 3 "),
                    marked("Monday", &[link("https://example.org")]),
                ],
            },
        ),
        (0, bulleted("“Bread”")),
    ]);
    let found = |quote: &str| words(&have, quote).unwrap().concat();
    assert_eq!(found("We leave on"), "We leave on");
    assert_eq!(found("e **leave** o"), "e leave o");
    assert_eq!(
        found(r"on 5 \* 3 [Monday](https://example.org)"),
        "on 5 * 3 Monday"
    );
    assert_eq!(found("- \"Bread\""), "“Bread”");
    assert_eq!(found("## Plan"), "Plan");
    assert_eq!(found("  leave  on "), "leave on");
}

#[test]
fn a_quote_goes_over_breaks_people_and_pages_and_ends_with_text() {
    let trip = Inline::PageLink { page_id: page_id() };
    let have = line(vec![
        text("one"),
        Inline::LineBreak,
        text("ask "),
        mention(),
        text(" about "),
        trip,
        text("!"),
    ]);
    let found = |quote: &str| words(&have, quote).map(|words| words.join("|"));
    assert_eq!(found("one\nask").unwrap(), "one|ask");
    assert_eq!(found("one ask").unwrap(), "one|ask");
    assert_eq!(
        found("ask @Ana_B about Trip [2026]!").unwrap(),
        "ask | about |!"
    );
    assert_eq!(found("@Ana_B about").unwrap(), " about");
    assert_eq!(found("@Ana_B"), Err(QuoteError::NoText));
    // As the server gives it in the Markdown of the page.
    let markdown = render(&have, &names()).unwrap().markdown;
    assert_eq!(found(&markdown).unwrap(), "one|ask | about |!");
}

/// A document can have a text without a letter, such as one between a break and a mention that somebody has emptied.
#[test]
fn a_text_without_letters_is_no_end_of_a_quote() {
    let mention = || {
        let line = write(&line(vec![mention()])).unwrap();
        let [Node::Element(line)] = line.as_slice() else {
            panic!("one block");
        };
        line.children[0].clone()
    };
    let line = Element::new("textBlock")
        .with_child(TextRun::new("one"))
        .with_child(Element::new("hardBreak"))
        .with_child(Node::Text(Vec::new()))
        .with_child(mention())
        .with_child(Node::Text(Vec::new()))
        .with_child(Element::new("hardBreak"))
        .with_child(TextRun::new("two"));
    let tree = support::tree(vec![line.into()]);
    let found = |quote: &str| {
        let places = quoted(&tree, &names(), quote).unwrap();
        let place = |at: TextPlace| (at.text, at.offset);
        (place(places.start), place(places.end))
    };
    let (one, two) = (NodePath::from([0, 0]), NodePath::from([0, 6]));
    assert_eq!(found("one\n@Ana_B"), ((one.clone(), 0), (one.clone(), 3)));
    assert_eq!(found("@Ana_B\ntwo"), ((two.clone(), 0), (two.clone(), 3)));
    assert_eq!(found("one\n@Ana_B\ntwo"), ((one, 0), (two, 3)));
}

#[test]
fn a_quote_is_in_one_block_or_cell_and_never_in_code() {
    let have = page(vec![
        (0, paragraph("one")),
        (0, paragraph("two")),
        (0, code(None, "let x = 1")),
        (0, table(&[&["Name", "Day"], &["Ana", "Monday"]])),
    ]);
    assert_eq!(words(&have, "Monday").unwrap(), ["Monday"]);
    for quote in [
        "one\n\ntwo",
        "one two",
        "onetwo",
        "AnaMonday",
        "let x = 1",
        "one\0two",
        "one&#0;two",
        "one&#x0;two",
    ] {
        let result = words(&have, quote);
        assert!(
            matches!(result, Err(QuoteError::NotOne(NotOne::Nowhere { .. }))),
            "{quote:?}: {result:?}"
        );
    }
}

#[test]
fn a_quote_that_is_not_one_place_says_what_there_is() {
    let have = page(vec![
        (0, paragraph("Bring the bread")),
        (0, paragraph("Buy the bread")),
    ]);
    let Err(QuoteError::NotOne(NotOne::Several { found, how, places })) = words(&have, "the bread")
    else {
        panic!("it is there twice");
    };
    assert_eq!((found, how), (2, Likeness::Exact));
    let places: Vec<_> = places.iter().map(ToString::to_string).collect();
    assert_eq!(places, ["Bring the bread", "Buy the bread"]);
    let error = words(&have, "Bring the braed").unwrap_err().to_string();
    assert!(error.contains("Bring the bread"), "{error}");
    let empty = QuoteError::NotOne(NotOne::Empty);
    assert_eq!(words(&have, "  "), Err(empty));
}

/// Puts a paragraph under a heading, and gives the texts of the page then, each with its indent.
fn put_under(have: &[Block], under: &str) -> Result<Vec<String>, HeadingError> {
    let mut page = open(have);
    let tree = page.tree().unwrap();
    let section = section(&tree, &names(), under)?;
    let edit = Edit::Insert {
        parent: NodePath::ROOT,
        index: section.end(),
        nodes: write_inside(&blocks_of("NEW"), section.depth()).unwrap(),
    };
    page.edit(tree.revision(), &edit).unwrap();
    let now = read(&page.tree().unwrap());
    // All that was there is there, with its id and all that it has.
    let old: Vec<_> = now.iter().filter(|block| have.contains(block)).collect();
    assert_eq!(old.len(), have.len());
    let shown = |block: &Block| {
        let (_, line) = block.content.as_line().unwrap();
        let text = line.iter().map(|inline| match inline {
            Inline::Text { text, .. } => text.as_str(),
            Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => "?",
        });
        format!(
            "{}{}",
            " ".repeat(block.indent.get().into()),
            text.collect::<String>()
        )
    };
    Ok(now.iter().map(shown).collect())
}

#[test]
fn new_text_goes_to_the_end_of_what_is_under_a_heading() {
    let colored = marked("a", &[crate::markdown_rewrite::colored()]);
    let have = page(vec![
        (0, heading(HeadingLevel::One, "Trip")),
        (
            0,
            BlockContent::Paragraph {
                text: vec![colored],
            },
        ),
        (0, heading(HeadingLevel::Two, "“Food” & drink")),
        (0, bulleted("b")),
        (1, bulleted("c")),
        (0, heading(HeadingLevel::Three, "Breakfast")),
        (0, paragraph("d")),
        (0, heading(HeadingLevel::Two, "Way")),
        (0, heading(HeadingLevel::One, "Costs")),
    ]);
    let texts = put_under(&have, "Costs").unwrap();
    let old: Vec<String> = texts[..texts.len() - 1].to_vec();
    assert_eq!(texts.last().unwrap(), "NEW");
    for (under, at) in [
        ("Trip", 8),
        ("# Trip", 8),
        ("“Food” & drink", 7),
        ("## \"Food\" &amp; drink", 7),
        ("Breakfast", 7),
        ("Way", 8),
    ] {
        let mut want = old.clone();
        want.insert(at, "NEW".to_owned());
        assert_eq!(put_under(&have, under).unwrap(), want, "{under}");
    }
}

/// A heading inside of a toggle ends with the toggle, and one below it is no end of the section around it.
#[test]
fn a_section_stays_in_what_its_heading_is_in() {
    let have = page(vec![
        (0, heading(HeadingLevel::One, "Top")),
        (0, toggle("more")),
        (1, heading(HeadingLevel::One, "Inside")),
        (1, paragraph("a")),
        (0, paragraph("b")),
    ]);
    let inside = put_under(&have, "Inside").unwrap();
    assert_eq!(inside, ["Top", "more", " Inside", " a", " NEW", "b"]);
    let top = put_under(&have, "Top").unwrap();
    assert_eq!(top, ["Top", "more", " Inside", " a", "b", "NEW"]);
}

#[test]
fn a_heading_that_is_not_one_is_refused_with_all_that_there_are() {
    let have = page(vec![
        (0, heading(HeadingLevel::One, "Notes")),
        (0, heading(HeadingLevel::Two, "Notes")),
        (0, heading(HeadingLevel::Two, "Plan")),
        (0, heading(HeadingLevel::Two, "Plan")),
        (0, paragraph("Bread")),
    ]);
    // The level can say which one.
    assert_eq!(put_under(&have, "# Notes").unwrap().last().unwrap(), "NEW");
    for (under, count) in [
        ("Notes", 2),
        ("## Plan", 2),
        ("Bread", 0),
        ("Not", 0),
        ("", 0),
    ] {
        let error = put_under(&have, under).unwrap_err();
        let headings = match &error {
            HeadingError::Ambiguous { found, headings } => {
                assert_eq!(*found, count, "{under}");
                headings
            }
            HeadingError::Missing { headings } => {
                assert_eq!(count, 0, "{under}");
                headings
            }
        };
        assert_eq!((headings.listed().len(), headings.others()), (4, 0));
        assert!(
            error
                .to_string()
                .ends_with(":\n# Notes\n## Notes\n## Plan\n## Plan")
        );
        let says_what_to_do = error.to_string().contains("The number of # can tell");
        assert_eq!(says_what_to_do, count > 0, "{error}");
    }
    let error = put_under(&one(paragraph("a")), "a").unwrap_err();
    assert!(
        error.to_string().ends_with("The page has no heading."),
        "{error}"
    );
}

#[test]
fn the_title_at_the_top_of_a_new_page_is_dropped() {
    let title = |title: &str| PageTitle::try_from(title.to_owned()).unwrap();
    let left = |markdown: &str, of: &str| without_title(blocks_of(markdown), &title(of));
    assert_eq!(
        left("# “Trip” &amp; more\n\ntext", "“Trip” & more"),
        blocks_of("text")
    );
    assert_eq!(left("## **Trip**\n\n# Trip", "Trip"), blocks_of("# Trip"));
    assert_eq!(left("# Trip", "Trip"), []);
    for (markdown, of) in [
        ("# Trip 2\n\ntext", "Trip"),
        // Only like it: whoever wrote the quotes would lose them.
        ("# “Trip”\n\ntext", "\"Trip\""),
        ("# a\\*b\n\ntext", "a\\*b"),
        ("text\n\n# Trip", "Trip"),
        ("Trip\n\ntext", "Trip"),
        // It would take the link along.
        ("# [Trip](https://example.org)\n\ntext", "Trip"),
        ("#\n\ntext", ""),
        ("", "Trip"),
    ] {
        assert_eq!(left(markdown, of), blocks_of(markdown), "{markdown}");
    }
}

proptest! {
    /// Whatever a page has: each of its lines is found by what it says, or is there more than once.
    #[test]
    fn a_line_is_found_by_its_own_text(nodes in any_page()) {
        let page = support::page(nodes);
        let tree = page.tree().unwrap();
        for block in read(&tree) {
            let Some((_, line)) = block.content.as_line() else {
                continue;
            };
            let [Inline::Text { text, .. }] = line else {
                continue;
            };
            match quoted(&tree, &names(), text) {
                Ok(places) => {
                    let range = page.range_between(tree.revision(), &places).unwrap();
                    let found = page.text_to_mark(&range, COMMENT_RANGE).unwrap().concat();
                    prop_assert_eq!(found.trim(), text.trim());
                }
                Err(QuoteError::NotOne(NotOne::Several { .. })) => {}
                Err(QuoteError::NotOne(NotOne::Empty)) => prop_assert_eq!(text.trim(), ""),
                Err(error) => prop_assert!(false, "{:?} in {:?}: {}", text, tree, error),
            }
        }
    }
}

/// Whoever asks for one of them sends it back as it is listed, whatever it has in it.
#[test]
fn each_heading_that_is_listed_finds_itself() {
    let long = "a".repeat(161);
    let have = page(vec![
        (0, heading(HeadingLevel::One, "Trip")),
        (0, heading(HeadingLevel::Two, "2 * 3 * 4 = [24](x)")),
        (0, toggle("more")),
        (1, heading(HeadingLevel::Two, "# of people")),
        (0, heading(HeadingLevel::Three, "")),
        (0, heading(HeadingLevel::Three, &long)),
        (0, heading(HeadingLevel::Three, "&lt; `b`")),
        (0, paragraph("c")),
    ]);
    let listed = headings(&have, &names());
    let expected = [
        "# Trip",
        "## 2 * 3 * 4 = [24](x)",
        "## # of people",
        "### &lt; `b`",
    ];
    assert_eq!(listed, expected);
    for line in listed {
        let found = under(&have, &names(), &line).unwrap();
        let words = line.trim_start_matches('#').trim_start();
        let first = found.of(&have).first().unwrap();
        let text = heading(HeadingLevel::One, words);
        let (_, said) = first.content.as_line().unwrap();
        // One of them begins with a `#` of its own.
        let is_it = text.as_line().unwrap().1 == said || line == "## # of people";
        assert!(is_it, "{line}: {first:?}");
    }
    assert_eq!(under(&have, &names(), "Trip").unwrap().of(&have), have);
}

#[test]
fn of_very_many_headings_the_highest_are_listed_in_their_order() {
    let level = |number: usize| match number % 3 {
        0 => HeadingLevel::Three,
        1 => HeadingLevel::Two,
        _ => HeadingLevel::One,
    };
    let all: Vec<_> = (0..180)
        .map(|n| (0, heading(level(n), &n.to_string())))
        .collect();
    let listed = headings(&page(all), &names());
    assert_eq!(listed.len(), MOST_HEADINGS);
    let count = |marker: &str| listed.iter().filter(|it| it.starts_with(marker)).count();
    assert_eq!((count("# "), count("## "), count("### ")), (60, 40, 0));
    assert_eq!(listed[..3], ["## 1", "# 2", "## 4"]);
}
