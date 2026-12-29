//! Every line that a person can make of one link, shown as a preview and as a player, out to Markdown and back:
//! the words, how they look, the spaces around them and the address come back as they were, and nobody is told
//! of a loss.

use zettel_api::{Inline, Mark};
use zettel_doc::blocks::{OneLink, ShownAs};
use zettel_doc::markdown::{Losses, render};

use crate::markdown_support::{names, one, parse};
use crate::shown_links::TRIP;
use crate::support::{link, marked, text, without_ids};

/// Words under a link to `address`, with these marks beside the link.
fn under(words: &str, marks: &[Mark], address: &str) -> Inline {
    let marks: Vec<Mark> = marks.iter().cloned().chain([link(address)]).collect();
    marked(words, &marks)
}

/// The lines, each with what it is about.
fn lines() -> Vec<(&'static str, Vec<Inline>)> {
    let plain = |words: &str| under(words, &[], TRIP);
    let to = |address: &str| vec![under("Our plan", &[], address)];
    vec![
        ("words", vec![plain("Our plan for June")]),
        ("emoji", vec![plain("Our plan 👩‍💻 for June 🏖️")]),
        ("bold", vec![under("Our plan", &[Mark::Bold], TRIP)]),
        (
            "bold in a part",
            vec![
                plain("Our "),
                under("plan", &[Mark::Bold], TRIP),
                plain(" for June"),
            ],
        ),
        (
            "italic, code and struck through",
            vec![
                under("a", &[Mark::Italic], TRIP),
                under("b", &[Mark::Code], TRIP),
                under("c", &[Mark::Strike], TRIP),
            ],
        ),
        (
            "underlined",
            vec![under("Our plan", &[Mark::Underline], TRIP)],
        ),
        (
            "a space behind the link",
            vec![plain("Our plan"), text(" ")],
        ),
        (
            "spaces beside the link",
            vec![text(" "), plain("Our plan"), text("  ")],
        ),
        ("a space at the end of the words", vec![plain("Our plan ")]),
        ("a space at their beginning", vec![plain(" Our plan")]),
        (
            "two halves with a space between them",
            vec![plain("Our plan"), text(" "), plain("for June")],
        ),
        ("brackets", vec![plain("Our [plan] (June)")]),
        ("quotes", vec![plain("Our \"plan\"")]),
        ("stars and underscores", vec![plain("2 * 3 * 4 _x_")]),
        ("an address with a quote", to("https://example.org/a\"b")),
        (
            "an address with brackets",
            to("https://example.org/a(b)c)d"),
        ),
        ("an address with angles", to("https://example.org/a<b>c")),
        (
            "an address with a backslash",
            to("https://example.org/a\\b"),
        ),
        ("the address as its words", vec![plain(TRIP)]),
        (
            "words that are another address",
            vec![plain("https://bank.example/login")],
        ),
        (
            "words that look like the end of a link and a word of their own",
            vec![plain("x](https://other.example \"embed\") [y")],
        ),
    ]
}

#[test]
fn markdown_out_and_in_gives_every_line_back_as_it_was() {
    for (about, line) in lines() {
        for shown in ShownAs::ALL {
            let content = shown.around(line.clone());
            assert!(OneLink::shown(&content).is_some(), "{about}: no one link");
            let blocks = one(content);
            let rendered = render(&blocks, &names()).unwrap();
            assert_eq!(rendered.lost, Losses::new(), "{about} as {shown:?}");
            let back = parse(&rendered.markdown).unwrap();
            assert_eq!(back.lost, Losses::new(), "{about} as {shown:?}");
            assert_eq!(
                without_ids(&back.blocks),
                without_ids(&blocks),
                "{about} as {shown:?}: {:?}",
                rendered.markdown
            );
        }
    }
}
