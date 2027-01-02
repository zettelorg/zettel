//! Paragraphs that stand for a block, in whatever they can stand in: what is written as Markdown is the page that is read.

use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::select;
use zettel_api::{Block, BlockColor, BlockContent, Inline, LinkHref, Mark, MarkdownLoss};
use zettel_doc::markdown::{Losses, render};

use crate::markdown_support::{
    bulleted, callout, code, names, numbered, page, parse, quote, toggle,
};
use crate::support::without_ids;

/// What a paragraph can be in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Around {
    Bulleted,
    Numbered,
    Quote,
    Callout,
    Toggle,
}

impl Around {
    const ALL: [Self; 5] = [
        Self::Bulleted,
        Self::Numbered,
        Self::Quote,
        Self::Callout,
        Self::Toggle,
    ];

    /// What its first line has before the rest, and each further one.
    fn signs(self) -> (&'static str, &'static str) {
        match self {
            Self::Bulleted => ("- ", "  "),
            Self::Numbered => ("1. ", "   "),
            Self::Quote | Self::Callout => ("> ", "> "),
            Self::Toggle => ("", ""),
        }
    }

    /// Its own lines, before what is inside.
    fn head(self) -> &'static [&'static str] {
        match self {
            Self::Callout => &["[!NOTE]", "x", ""],
            Self::Toggle => &["<details><summary>x</summary>", ""],
            Self::Bulleted | Self::Numbered | Self::Quote => &["x", ""],
        }
    }

    fn content(self) -> BlockContent {
        match self {
            Self::Bulleted => bulleted("x"),
            Self::Numbered => numbered(None, "x"),
            Self::Quote => quote("x"),
            Self::Callout => callout(BlockColor::Blue, None, "x"),
            Self::Toggle => toggle("x"),
        }
    }
}

/// A line of a formula.
#[derive(Debug, Clone)]
struct Line {
    /// As many columns are before it as its paragraph has, and these.
    indent: usize,
    text: &'static str,
    /// Without the signs of what is around it, which a further line of a paragraph can leave out.
    is_lazy: bool,
}

/// A line that would begin a block of its own is a line of the paragraph only if it is far enough in.
fn any_line() -> impl Strategy<Value = Line> {
    const WORDS: [&str; 11] = [
        "a > b", "\\{c\\}", "\\\\", "\\> d", "&gt; 1", "*e*", "[toc]", "[f](g)", "`x`", "<b>",
        "é_1",
    ];
    const SIGNS: [&str; 7] = ["> b", ">> c", ">", "> > d", "- 1", "1. e", "# f"];
    let plain = (0..3_usize, select(&WORDS[..]), any::<bool>());
    let signs = (4..7_usize, select(&SIGNS[..]), Just(false));
    // Its white space stands for that of every list around it.
    let lazy_signs = (20..23_usize, select(&SIGNS[..]), Just(true));
    let line = prop_oneof![2 => plain, 1 => signs, 1 => lazy_signs];
    line.prop_map(|(indent, text, is_lazy)| Line {
        indent,
        text,
        is_lazy,
    })
}

/// Pieces that Markdown takes for one thing, such as code, which goes on in the lines below.
fn any_open_line() -> impl Strategy<Value = Line> {
    const OPEN: [&str; 11] = [
        "``a''",
        "b > ``c''",
        "`",
        "a ` > b",
        "<b",
        "c> > d",
        "[a](b",
        "c) > d",
        "![x",
        "\\`",
        "y",
    ];
    let line = (0..3_usize, select(&OPEN[..]), any::<bool>());
    line.prop_map(|(indent, text, is_lazy)| Line {
        indent,
        text,
        is_lazy,
    })
}

#[derive(Debug, Clone)]
enum Paragraph {
    Formula(Vec<Line>),
    /// `[toc]`, in one of the ways to write it.
    Contents(&'static str),
}

fn any_paragraph() -> impl Strategy<Value = Paragraph> {
    prop_oneof![
        3 => vec(any_line(), 1..5).prop_map(Paragraph::Formula),
        2 => vec(any_open_line(), 1..6).prop_map(Paragraph::Formula),
        1 => select(vec!["[TOC]", "[toc]", "[[_TOC_]]"]).prop_map(Paragraph::Contents),
    ]
}

const ADDRESS: &str = "https://example.org/toc";

/// Somebody else's Markdown: the lines, with the signs of everything that is around them.
fn written(around: &[Around], paragraph: &Paragraph, has_definition: bool) -> String {
    let mut lines = Vec::new();
    let mut before = String::new();
    for one in around {
        let (first, further) = one.signs();
        for (at, line) in one.head().iter().enumerate() {
            let sign = if at == 0 { first } else { further };
            lines.push(format!("{before}{sign}{line}"));
        }
        before.push_str(further);
    }
    match paragraph {
        Paragraph::Contents(sign) => lines.push(format!("{before}{sign}")),
        Paragraph::Formula(formula) => {
            lines.push(format!("{before}$$"));
            lines.extend(formula.iter().map(|line| {
                let before = if line.is_lazy { "" } else { &before };
                format!("{before}{}{}", " ".repeat(line.indent), line.text)
            }));
            lines.push(format!("{before}$$"));
        }
    }
    if has_definition {
        lines.push(format!("{before}\n{before}[toc]: {ADDRESS}"));
    }
    lines.join("\n") + "\n"
}

/// What the page has for such a paragraph. With an address for its name `[toc]` is a link.
fn meant(paragraph: &Paragraph, is_flat: bool, has_definition: bool) -> BlockContent {
    let link = |words: &str| Inline::Text {
        text: words.to_owned(),
        marks: vec![Mark::Link {
            href: LinkHref::parse(ADDRESS).unwrap(),
        }],
    };
    match paragraph {
        Paragraph::Formula(lines) => {
            let line = |line: &Line| match is_flat {
                true => format!("{}{}", " ".repeat(line.indent), line.text),
                false => line.text.to_owned(),
            };
            code(
                Some("math"),
                &lines.iter().map(line).collect::<Vec<_>>().join("\n"),
            )
        }
        Paragraph::Contents(words) if has_definition && !words.contains('_') => {
            BlockContent::Paragraph {
                text: vec![link(&words[1..words.len() - 1])],
            }
        }
        Paragraph::Contents(_) => BlockContent::Contents,
    }
}

fn expected(around: &[Around], paragraph: BlockContent) -> Vec<Block> {
    let contents = around.iter().map(|one| one.content()).chain([paragraph]);
    without_ids(&page((0_u8..).zip(contents).collect()))
}

#[test]
fn a_formula_keeps_every_sign_that_no_quote_has_written() {
    for (markdown, formula) in [
        ("- x\n\n  $$\n  a\n      > b\n  $$\n", "a\n> b"),
        ("> x\n>\n> $$\n> a\n>     > b\n> $$\n", "a\n> b"),
        // Without the sign of its quote, and with one that belongs to the formula.
        ("> x\n>\n> $$\n> a\n     > b\n> $$\n", "a\n> b"),
        ("> x\n>\n> $$\n> \\> b\n> \\\\\n> $$\n", "\\> b\n\\\\"),
        // Two lines that Markdown takes for one piece of code.
        (
            "> x\n>\n> $$\n> ``a''\n> b > ``c''\n> $$\n",
            "``a''\nb > ``c''",
        ),
    ] {
        let read = parse(markdown).unwrap();
        let formula = code(Some("math"), formula);
        assert_eq!(read.blocks[1].content, formula, "{markdown}");
        assert_eq!(read.lost, Losses::new());
    }
}

#[test]
fn a_word_with_an_address_is_a_link_and_no_list_of_headings() {
    let markdown = format!("[toc]\n\n[toc]\n\n[toc]: {ADDRESS}\n");
    let read = parse(&markdown).unwrap();
    let link = meant(&Paragraph::Contents("[toc]"), true, true);
    assert_eq!(
        read.blocks,
        without_ids(&page(vec![(0, link.clone()), (0, link)]))
    );
    assert_eq!(read.lost, Losses::new());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4_000))]

    #[test]
    fn a_sign_is_read_wherever_a_block_can_be_and_written_as_the_same_block(
        around in vec(select(&Around::ALL[..]), 0..4),
        paragraph in any_paragraph(),
        has_definition in any::<bool>(),
    ) {
        let is_flat = around.iter().all(|one| *one == Around::Toggle);
        let markdown = written(&around, &paragraph, has_definition);
        let meant = meant(&paragraph, is_flat, has_definition);
        // An address that nothing uses is lost, and a formula uses none.
        let is_unused = has_definition && !matches!(meant, BlockContent::Paragraph { .. });
        let lost = is_unused.then_some(MarkdownLoss::LinkDefinition);

        let read = parse(&markdown).unwrap();
        let blocks = expected(&around, meant);
        prop_assert_eq!(&read.blocks, &blocks, "\n{}", markdown);
        prop_assert_eq!(read.lost, lost.into_iter().collect::<Losses>(), "\n{}", markdown);

        let again = render(&blocks, &names()).unwrap();
        prop_assert_eq!(&parse(&again.markdown).unwrap().blocks, &blocks, "\n{}", again.markdown);
    }
}
