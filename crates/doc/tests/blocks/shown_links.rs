//! A line that is one link, shown as a preview or a player: when it is one, and that it keeps its words.

use zettel_api::{Block, BlockContent, Inline, Mark, WebLink};
use zettel_doc::blocks::{
    Extent, OneLink, SearchText, ShownAs, bring_back, links, read, replace, write,
};
use zettel_doc::engine::{Attributes, DocEngine as _, Edit, Element, MarkName, Node, TextRun};

use crate::support::{
    block, commented, link, make, marked, page, paragraph, text, text_block, thread,
    through_a_document, tree,
};

pub(crate) const TRIP: &str = "https://example.org/trip";
pub(crate) const WORDS: &str = "Our plan for June";

pub(crate) fn web(address: &str) -> WebLink {
    WebLink::try_from(address.to_owned()).unwrap()
}

/// The line of a link that says `words`.
pub(crate) fn line_of(words: &str, address: &str) -> Vec<Inline> {
    vec![marked(words, &[link(address)])]
}

/// A preview of a link whose line is its address, written out.
pub(crate) fn preview(address: &str) -> BlockContent {
    ShownAs::Preview.around(line_of(address, address))
}

pub(crate) fn embed(address: &str) -> BlockContent {
    ShownAs::Embed.around(line_of(address, address))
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

fn bold(run: TextRun) -> TextRun {
    run.with_mark(MarkName::plain("bold"), Attributes::new())
}

/// The line of a link that somebody has given words, bold ones, shown as a preview.
pub(crate) fn preview_with_words() -> Element {
    of_kind("link_preview", vec![bold(linked(WORDS, TRIP))]).with_attribute("id", "a")
}

fn read_one(element: Element) -> BlockContent {
    let mut blocks = read(&tree(vec![element.into()]));
    assert_eq!(blocks.len(), 1, "{blocks:?}");
    blocks.remove(0).content
}

fn children(node: &Node) -> &[Node] {
    let Node::Element(element) = node else {
        panic!("an element");
    };
    &element.children
}

#[test]
fn a_line_that_is_one_link_to_the_web_is_shown_as_its_kind_says() {
    for (kind, shown) in [
        ("link_preview", ShownAs::Preview),
        ("embed", ShownAs::Embed),
    ] {
        let lines = [
            vec![linked(TRIP, TRIP)],
            // What the line says is the author's, and so is how it looks.
            vec![linked("The trip ", TRIP), bold(linked("there", TRIP))],
            // Whoever types the address leaves a space behind it.
            vec![TextRun::new(" "), linked(TRIP, TRIP), TextRun::new("  ")],
        ];
        for runs in lines {
            let content = read_one(of_kind(kind, runs.clone()));
            let as_paragraph = read_one(of_kind("paragraph", runs));
            let (_, words) = as_paragraph.as_line().unwrap();
            assert_eq!(content, shown.around(words.to_vec()), "{kind}");
            let (as_what, link) = OneLink::shown(&content).unwrap();
            assert_eq!((as_what, link.href()), (shown, &web(TRIP)), "{kind}");
            assert_eq!(link.line(), words, "{kind}");
        }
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
            assert!(matches!(as_kind, BlockContent::Paragraph { .. }));
        }
        // A mention or a line break in the line is more than the link, too.
        let broken = of_kind(kind, vec![linked(TRIP, TRIP)]).with_child(Element::new("hardBreak"));
        assert!(matches!(read_one(broken), BlockContent::Paragraph { .. }));
    }
}

/// There is no way to a block that shows a link which its line is not: not by making one, and not by sending one.
#[test]
fn no_block_shows_a_link_that_its_line_is_not() {
    let more = vec![text("See "), marked(TRIP, &[link(TRIP)])];
    let as_line = BlockContent::Paragraph { text: more.clone() };
    for shown in ShownAs::ALL {
        assert_eq!(shown.around(more.clone()), as_line);
    }
    let sent = [
        block("a", 0, BlockContent::LinkPreview { text: more }),
        block("b", 0, BlockContent::Embed { text: Vec::new() }),
    ];
    for block in &sent {
        assert_eq!(OneLink::shown(&block.content), None);
    }
    assert_eq!(links(&sent).previews, [].into());
    for node in write(&sent).unwrap() {
        let Node::Element(element) = node else {
            panic!("an element");
        };
        assert_eq!(element.attributes.get("kind"), None);
    }
    let empty = BlockContent::Paragraph { text: Vec::new() };
    let read = [block("a", 0, as_line), block("b", 0, empty)];
    assert_eq!(through_a_document(&sent), read);
}

#[test]
fn it_is_written_with_its_words_under_the_link_and_read_back() {
    let with_words = read_one(preview_with_words());
    let blocks = [block("a", 0, with_words), block("b", 1, embed(TRIP))];
    let nodes = write(&blocks).unwrap();
    let lines = [bold(linked(WORDS, TRIP)), linked(TRIP, TRIP)];
    for ((node, kind), line) in nodes.iter().zip(["link_preview", "embed"]).zip(lines) {
        let Node::Element(element) = node else {
            panic!("an element");
        };
        assert_eq!(element.name, "textBlock");
        assert_eq!(element.attributes["kind"].as_text(), Some(kind));
        assert_eq!(element.children, vec![Node::Text(vec![line])]);
    }
    assert_eq!(through_a_document(&blocks), blocks);
    // The address is that of the line, and is there once.
    let named = links(&blocks);
    assert_eq!(named.web, [web(TRIP)].into());
    assert_eq!(named.previews, [web(TRIP)].into());
    assert_eq!(links(&blocks[1..]).previews, [].into());
}

#[test]
fn a_comment_on_its_line_stays_on_its_words() {
    let half = under_link(commented("https://example", "t"), TRIP);
    let rest = linked(".org/trip", TRIP);
    let content = read_one(of_kind("link_preview", vec![half, rest]));
    let (shown, link) = OneLink::shown(&content).unwrap();
    assert_eq!((shown, link.href()), (ShownAs::Preview, &web(TRIP)));
    let Some(Inline::Text { marks, .. }) = link.line().first() else {
        panic!("text");
    };
    let comment = Mark::Comment {
        thread_id: thread("t"),
    };
    assert!(marks.contains(&comment), "{marks:?}");
}

#[test]
fn the_words_of_its_line_are_what_is_searched_for() {
    let with_words = ShownAs::Preview.around(line_of(WORDS, TRIP));
    let blocks = [block("a", 0, with_words), block("b", 0, embed(TRIP))];
    let text = SearchText::of(&blocks);
    assert_eq!(text.to_stored(), format!("{WORDS}\n{TRIP}"));
}

#[test]
fn turning_a_line_into_a_preview_changes_its_kind_and_nothing_of_its_text() {
    let words = line_of("The trip", TRIP);
    let line = BlockContent::Paragraph {
        text: words.clone(),
    };
    let mut document = page(write(&[block("a", 0, line)]).unwrap());
    let wanted = [block("a", 0, ShownAs::Preview.around(words))];
    let edits = replace(&document.tree().unwrap(), &wanted).unwrap();
    let only_kind = matches!(edits.as_slice(), [Edit::SetAttribute { name, .. }] if name == "kind");
    assert!(only_kind, "{edits:?}");
    make(&mut document, &edits);
    let tree = document.tree().unwrap();
    assert_eq!(read(&tree), wanted);
    let line = vec![Node::Text(vec![linked("The trip", TRIP)])];
    assert_eq!(children(&tree.children[0]), line);
    // And the same block again changes nothing.
    assert!(replace(&tree, &wanted).unwrap().is_empty());
    // Other words, or another address, are a change to its line like to any other.
    let other = "https://example.org/other";
    let wanted = [block(
        "a",
        0,
        ShownAs::Embed.around(line_of("A trip", other)),
    )];
    let edits = replace(&tree, &wanted).unwrap();
    make(&mut document, &edits);
    let tree = document.tree().unwrap();
    assert_eq!(read(&tree), wanted);
    let line = vec![Node::Text(vec![linked("A trip", other)])];
    assert_eq!(children(&tree.children[0]), line);
}

/// A kind that shows a link sleeps under a line that is more than the link. What a program writes over that
/// line as a paragraph is one, also when it is the link alone.
#[test]
fn a_paragraph_that_is_written_over_a_longer_line_of_such_a_kind_stays_a_paragraph() {
    for kind in ["link_preview", "embed"] {
        let runs = vec![TextRun::new("See "), linked(TRIP, TRIP)];
        let longer = of_kind(kind, runs).with_attribute("id", "a");
        let mut document = page(vec![longer.into()]);
        let tree = document.tree().unwrap();
        assert!(matches!(
            read(&tree)[0].content,
            BlockContent::Paragraph { .. }
        ));
        let alone = BlockContent::Paragraph {
            text: line_of(TRIP, TRIP),
        };
        let wanted = [block("a", 0, alone)];
        make(&mut document, &replace(&tree, &wanted).unwrap());
        assert_eq!(read(&document.tree().unwrap()), wanted, "{kind}");
    }
}

/// The version has the preview with its words. The page has since lost the block. The version comes back.
#[test]
fn a_version_that_is_brought_back_has_the_words_of_its_link_again() {
    let older = read(&tree(vec![preview_with_words().into()]));
    let mut now = page(vec![text_block("Something else").into()]);
    let tree = now.tree().unwrap();
    let known = zettel_doc::blocks::KnownThreads::default();
    let (wanted, lost) = bring_back(&read(&tree), older.clone(), &known);
    assert_eq!(lost, [].into());
    make(&mut now, &replace(&tree, &wanted).unwrap());
    let after = now.tree().unwrap();
    assert_eq!(read(&after), older);
    let line = vec![Node::Text(vec![bold(linked(WORDS, TRIP))])];
    assert_eq!(children(&after.children[0]), line);
}

#[test]
fn the_kind_is_what_has_changed_between_a_line_and_its_preview() {
    let line = BlockContent::Paragraph {
        text: line_of(WORDS, TRIP),
    };
    let shown =
        |shown: ShownAs, address: &str| [block("a", 0, shown.around(line_of(WORDS, address)))];
    let before = [block("a", 0, line)];
    let after = shown(ShownAs::Preview, TRIP);
    let extent = Extent::between(&before, &after);
    let expected = Extent {
        blocks: 1,
        changed: 1,
        formatted: 1,
        ..Extent::default()
    };
    assert_eq!(extent, expected);
    let player = shown(ShownAs::Embed, TRIP);
    assert_eq!(Extent::between(&after, &player), expected);
    let elsewhere = shown(ShownAs::Preview, "https://example.org/trip2");
    let extent = Extent::between(&after, &elsewhere);
    assert_eq!((extent.led_elsewhere, extent.formatted), (1, 0));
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
