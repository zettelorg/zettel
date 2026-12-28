//! A line that is one link, shown as a preview or a player: when it is one, and what stays of it.

use zettel_api::{Block, BlockContent, Inline, MarkdownLoss, WebLink};
use zettel_doc::blocks::{Extent, SearchText, links, read, replace, write};
use zettel_doc::engine::{Attributes, DocEngine as _, Element, MarkName, Node, TextRun};
use zettel_doc::markdown::{Losses, render};

use crate::markdown_support::{assert_both_ways, names, one, parse};
use crate::support::{
    block, commented, link, make, marked, page, paragraph, text, through_a_document, tree,
};

const TRIP: &str = "https://example.org/trip";

fn web(address: &str) -> WebLink {
    WebLink::try_from(address.to_owned()).unwrap()
}

fn preview(address: &str) -> BlockContent {
    BlockContent::LinkPreview { href: web(address) }
}

fn embed(address: &str) -> BlockContent {
    BlockContent::Embed { href: web(address) }
}

/// A block of text of this kind, with these pieces of text.
fn of_kind(kind: &str, runs: Vec<TextRun>) -> Element {
    let block = Element::new("textBlock").with_attribute("kind", kind);
    match runs.is_empty() {
        true => block,
        false => block.with_child(Node::Text(runs)),
    }
}

fn under_link(run: TextRun, address: &str) -> TextRun {
    let attributes: Attributes = [("href".to_owned(), address.into())].into_iter().collect();
    run.with_mark(MarkName::plain("link"), attributes)
}

fn linked(words: &str, address: &str) -> TextRun {
    under_link(TextRun::new(words), address)
}

fn read_one(element: Element) -> BlockContent {
    let mut blocks = read(&tree(vec![element.into()]));
    assert_eq!(blocks.len(), 1, "{blocks:?}");
    blocks.remove(0).content
}

#[test]
fn a_line_that_is_one_link_to_the_web_is_shown_as_its_kind_says() {
    for (kind, shown) in [("link_preview", preview(TRIP)), ("embed", embed(TRIP))] {
        assert_eq!(read_one(of_kind(kind, vec![linked(TRIP, TRIP)])), shown);
        // What the line says is not what is shown, and neither is how it looks.
        let bold = linked("there", TRIP).with_mark(MarkName::plain("bold"), Attributes::new());
        let pieces = vec![linked("The trip ", TRIP), bold];
        assert_eq!(read_one(of_kind(kind, pieces)), shown, "{kind}");
        // Whoever types the address leaves a space behind it.
        let spaced = vec![TextRun::new(" "), linked(TRIP, TRIP), TextRun::new("  ")];
        assert_eq!(read_one(of_kind(kind, spaced)), shown, "{kind}");
    }
}

#[test]
fn a_line_that_is_more_or_less_than_one_link_is_a_line() {
    let trip = || linked(TRIP, TRIP);
    let lines = [
        vec![],
        vec![TextRun::new("  ")],
        vec![TextRun::new(TRIP)],
        vec![trip(), TextRun::new("\u{a0}")],
        vec![trip(), TextRun::new(" and more")],
        vec![TextRun::new("See "), trip()],
        vec![trip(), linked("elsewhere", "https://example.org/other")],
        vec![linked("Ana", "mailto:ana@example.org")],
        vec![linked(
            "A page",
            "zettel:page/0190b2f0-7c3a-7e4b-9a51-0242ac120001",
        )],
    ];
    for kind in ["link_preview", "embed"] {
        for runs in &lines {
            let as_kind = read_one(of_kind(kind, runs.clone()));
            let as_paragraph = read_one(of_kind("paragraph", runs.clone()));
            assert_eq!(as_kind, as_paragraph, "{kind} {runs:?}");
            assert!(as_kind.as_line().is_some());
        }
        // A mention or a line break in the line is more than the link, too.
        let broken = of_kind(kind, vec![linked(TRIP, TRIP)]).with_child(Element::new("hardBreak"));
        assert!(read_one(broken).as_line().is_some());
    }
}

#[test]
fn it_is_written_as_its_address_under_a_link_and_read_back() {
    let blocks = [block("a", 0, preview(TRIP)), block("b", 1, embed(TRIP))];
    let nodes = write(&blocks).unwrap();
    for (node, kind) in nodes.iter().zip(["link_preview", "embed"]) {
        let Node::Element(element) = node else {
            panic!("an element");
        };
        assert_eq!(element.name, "textBlock");
        assert_eq!(element.attributes["kind"].as_text(), Some(kind));
        assert_eq!(element.children, vec![Node::Text(vec![linked(TRIP, TRIP)])]);
    }
    assert_eq!(through_a_document(&blocks), blocks);
    let named = links(&blocks);
    assert_eq!(named.web, [web(TRIP)].into());
    assert_eq!(named.previews, [web(TRIP)].into());
    assert_eq!(links(&blocks[1..]).previews, [].into());
}

#[test]
fn a_comment_on_its_line_stays_and_the_block_is_the_same() {
    let half = under_link(commented("https://example", "t"), TRIP);
    let rest = linked(".org/trip", TRIP);
    assert_eq!(
        read_one(of_kind("link_preview", vec![half, rest])),
        preview(TRIP)
    );
}

#[test]
fn only_the_address_is_searched_for() {
    let blocks = [block("a", 0, preview(TRIP)), block("b", 0, embed(TRIP))];
    let text = SearchText::of(&blocks);
    assert_eq!(text.to_stored(), format!("{TRIP}\n{TRIP}"));
}

#[test]
fn turning_a_line_into_a_preview_changes_its_kind_and_nothing_of_its_text() {
    let line = BlockContent::Paragraph {
        text: vec![marked("The trip", &[link(TRIP)])],
    };
    let mut document = page(write(&[block("a", 0, line)]).unwrap());
    let wanted = [block("a", 0, preview(TRIP))];
    let edits = replace(&document.tree().unwrap(), &wanted).unwrap();
    make(&mut document, &edits);
    let tree = document.tree().unwrap();
    assert_eq!(read(&tree), wanted);
    // The words that somebody gave the link are still there, for whoever turns it back.
    let Node::Element(element) = &tree.children[0] else {
        panic!("an element");
    };
    assert_eq!(
        element.children,
        vec![Node::Text(vec![linked("The trip", TRIP)])]
    );
    // And the same block again changes nothing.
    assert!(replace(&tree, &wanted).unwrap().is_empty());
    // Another address is another line.
    let other = "https://example.org/other";
    let wanted = [block("a", 0, embed(other))];
    let edits = replace(&tree, &wanted).unwrap();
    make(&mut document, &edits);
    let tree = document.tree().unwrap();
    assert_eq!(read(&tree), wanted);
    let Node::Element(element) = &tree.children[0] else {
        panic!("an element");
    };
    assert_eq!(
        element.children,
        vec![Node::Text(vec![linked(other, other)])]
    );
}

#[test]
fn the_kind_is_what_has_changed_between_a_line_and_its_preview() {
    let line = BlockContent::Paragraph {
        text: vec![marked(TRIP, &[link(TRIP)])],
    };
    let before = [block("a", 0, line)];
    let after = [block("a", 0, preview(TRIP))];
    let extent = Extent::between(&before, &after);
    let expected = Extent {
        blocks: 1,
        changed: 1,
        formatted: 1,
        ..Extent::default()
    };
    assert_eq!(extent, expected);
    let player = [block("a", 0, embed(TRIP))];
    assert_eq!(Extent::between(&after, &player), expected);
    let elsewhere = [block("a", 0, preview("https://example.org/trip2"))];
    let extent = Extent::between(&after, &elsewhere);
    assert_eq!((extent.led_elsewhere, extent.formatted), (1, 0));
}

#[test]
fn in_markdown_it_is_a_link_alone_with_a_word_behind_its_address() {
    assert_both_ways(
        &one(preview(TRIP)),
        "[https://example.org/trip](https://example.org/trip \"preview\")\n",
    );
    assert_both_ways(
        &one(embed("https://vimeo.com/76979871")),
        "[https://vimeo.com/76979871](https://vimeo.com/76979871 \"embed\")\n",
    );
    // The words of the link are the author's, and are not what is shown.
    let read = parse("[The *trip*](https://example.org/trip \"Preview\")\n").unwrap();
    assert_eq!(read.lost, Losses::new());
    assert_eq!(read.blocks[0].content, preview(TRIP));
}

#[test]
fn the_word_says_nothing_where_the_link_cannot_be_shown_so() {
    let lost = Losses::from([MarkdownLoss::LinkTitle]);
    let linked = |words: &str, address: &str| marked(words, &[link(address)]);
    let cases = [
        // Not alone.
        (
            "See [the trip](https://example.org/trip \"preview\").\n",
            vec![text("See "), linked("the trip", TRIP), text(".")],
        ),
        // Any other word.
        (
            "[the trip](https://example.org/trip \"a trip\")\n",
            vec![linked("the trip", TRIP)],
        ),
        // Not on the web.
        (
            "[Ana](mailto:ana@example.org \"embed\")\n",
            vec![linked("Ana", "mailto:ana@example.org")],
        ),
    ];
    for (markdown, line) in cases {
        let read = parse(markdown).unwrap();
        assert_eq!(read.lost, lost, "{markdown}");
        let content = BlockContent::Paragraph { text: line };
        assert_eq!(read.blocks[0].content, content, "{markdown}");
    }
    // An item of a list is a line of its own kind.
    let read = parse("- [the trip](https://example.org/trip \"embed\")\n").unwrap();
    assert_eq!(read.lost, lost);
    let text = vec![linked("the trip", TRIP)];
    assert_eq!(read.blocks[0].content, BlockContent::Bulleted { text });
    // A link that a paragraph has alone is no preview without the word.
    let plain = one(BlockContent::Paragraph {
        text: vec![linked(TRIP, TRIP)],
    });
    let markdown = render(&plain, &names()).unwrap().markdown;
    assert!(!markdown.contains('"'), "{markdown}");
    assert_eq!(
        parse(&markdown).unwrap().blocks[0].content,
        plain[0].content
    );
}

#[test]
fn a_paragraph_is_still_what_an_unknown_kind_is() {
    let line: Vec<Inline> = vec![text("a")];
    let block = of_kind("link_card", vec![TextRun::new("a")]);
    assert_eq!(read_one(block), BlockContent::Paragraph { text: line });
    let blocks: Vec<Block> = vec![block_of(paragraph("a"))];
    assert_eq!(through_a_document(&blocks), blocks);
}

fn block_of(content: BlockContent) -> Block {
    block("a", 0, content)
}
