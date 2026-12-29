//! A line that is one link, shown as a preview or a player, in Markdown: its words stay, and a word behind the
//! address says as what it is shown.

use zettel_api::{BlockContent, Mark, MarkdownLoss};
use zettel_doc::blocks::{SearchText, ShownAs, read};
use zettel_doc::markdown::{Losses, render};

use crate::markdown_support::{assert_both_ways, names, one, parse};
use crate::shown_links::{TRIP, WORDS, embed, line_of, preview, preview_with_words};
use crate::support::{link, marked, text, tree};

#[test]
fn in_markdown_it_is_its_line_with_a_word_behind_the_address() {
    assert_both_ways(
        &one(preview(TRIP)),
        "[https://example.org/trip](https://example.org/trip \"preview\")\n",
    );
    assert_both_ways(
        &one(embed("https://vimeo.com/76979871")),
        "[https://vimeo.com/76979871](https://vimeo.com/76979871 \"embed\")\n",
    );
    // The words of the link are the author's, and so is how they look.
    let under = |words: &str, marks: &[Mark]| {
        let marks: Vec<Mark> = marks.iter().cloned().chain([link(TRIP)]).collect();
        marked(words, &marks)
    };
    let words = vec![
        under("Our ", &[]),
        under("plan", &[Mark::Bold]),
        under(" for June", &[]),
    ];
    assert_both_ways(
        &one(ShownAs::Preview.around(words)),
        "[Our **plan** for June](https://example.org/trip \"preview\")\n",
    );
    // A space that somebody left between two halves of the link is no other line.
    let halves = vec![under("Our plan", &[]), text(" "), under("for June", &[])];
    assert_both_ways(
        &one(ShownAs::Embed.around(halves)),
        "[Our plan](https://example.org/trip \"embed\") [for June](https://example.org/trip \"embed\")\n",
    );
}

/// The words are in what is exported, and a search finds the page by them.
#[test]
fn the_words_of_a_link_that_is_shown_as_a_preview_are_exported_and_searched() {
    let blocks = read(&tree(vec![preview_with_words().into()]));
    let rendered = render(&blocks, &names()).unwrap();
    assert_eq!(
        rendered.markdown,
        "[**Our plan for June**](https://example.org/trip \"preview\")\n"
    );
    assert_eq!(rendered.lost, Losses::new());
    let back = parse(&rendered.markdown).unwrap();
    assert_eq!(back.lost, Losses::new());
    assert_eq!(back.blocks[0].content, blocks[0].content);
    assert_eq!(SearchText::of(&blocks).to_stored(), WORDS);
}

/// Markdown that was written elsewhere: the word in any case, and words of the author's own.
#[test]
fn markdown_from_elsewhere_is_read_with_the_words_of_its_link() {
    let report = "https://example.org/q3";
    let read = parse("[Quarterly report](https://example.org/q3 \"Preview\")\n").unwrap();
    assert_eq!(read.lost, Losses::new());
    let content = &read.blocks[0].content;
    assert!(matches!(content, BlockContent::LinkPreview { .. }));
    assert_eq!(
        *content,
        ShownAs::Preview.around(line_of("Quarterly report", report))
    );
    let read = parse("[The *trip*](https://example.org/trip \"EMBED\")\n").unwrap();
    assert_eq!(read.lost, Losses::new());
    let words = vec![
        marked("The ", &[link(TRIP)]),
        marked("trip", &[Mark::Italic, link(TRIP)]),
    ];
    let content = &read.blocks[0].content;
    assert!(matches!(content, BlockContent::Embed { .. }));
    assert_eq!(*content, ShownAs::Embed.around(words));
}

#[test]
fn the_word_says_nothing_where_the_link_cannot_be_shown_so() {
    let lost = Losses::from([MarkdownLoss::LinkTitle]);
    let linked = |words: &str, address: &str| marked(words, &[link(address)]);
    let cases = [
        // More than the link.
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
        // Two links.
        (
            "[the trip](https://example.org/trip \"embed\") [there](https://example.org/there \"embed\")\n",
            vec![
                linked("the trip", TRIP),
                text(" "),
                linked("there", "https://example.org/there"),
            ],
        ),
    ];
    for (markdown, line) in cases {
        let read = parse(markdown).unwrap();
        assert_eq!(read.lost, lost, "{markdown}");
        let content = BlockContent::Paragraph { text: line };
        assert_eq!(read.blocks[0].content, content, "{markdown}");
    }
    // Two words about one link: the first one counts, and the other is said to be lost.
    let two =
        "[the](https://example.org/trip \"embed\") [trip](https://example.org/trip \"preview\")\n";
    let read = parse(two).unwrap();
    assert_eq!(read.lost, lost);
    let halves = vec![linked("the", TRIP), text(" "), linked("trip", TRIP)];
    assert_eq!(read.blocks[0].content, ShownAs::Embed.around(halves));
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
