//! What must hold for any page of which pieces are exchanged.

use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::{Index, select};
use zettel_api::{Block, BlockContent, Inline};
use zettel_doc::blocks::{read, write};
use zettel_doc::engine::DocEngine;
use zettel_doc::markdown::{Exchanged, Losses, RewriteError, render};
use zettel_doc::words::{NotOne, Written};

use crate::generate::{any_blocks, any_markdown, any_page};
use crate::markdown_pieces::everywhere;
use crate::markdown_rewrite::{colored, exchange, sentence};
use crate::markdown_support::{bulleted, code, names, page, table};
use crate::support::{self, block, marked, paragraph, text};

/// What somebody makes of Markdown who repeats it from memory.
#[derive(Debug, Clone, Copy)]
enum Slip {
    /// No sign has an escape.
    NoEscapes,
    /// Every sign has one.
    AllEscapes,
    WideSpaces,
    DeepLines,
    OtherLineEnds,
}

impl Slip {
    const ALL: [Self; 5] = [
        Self::NoEscapes,
        Self::AllEscapes,
        Self::WideSpaces,
        Self::DeepLines,
        Self::OtherLineEnds,
    ];

    /// `None` where it would say something else, whatever that is read as.
    fn on(self, markdown: &str) -> Option<String> {
        Some(match self {
            Self::NoEscapes if [r"\\", r"\."].iter().any(|it| markdown.contains(it)) => {
                return None;
            }
            Self::NoEscapes => {
                let mut signs = String::new();
                let mut chars = markdown.chars().peekable();
                while let Some(c) = chars.next() {
                    if c != '\\' || !chars.peek().is_some_and(char::is_ascii_punctuation) {
                        signs.push(c);
                    }
                }
                signs.replace("&lt;", "<").replace("&amp;", "&")
            }
            Self::AllEscapes if ["\\", "&", ".."].iter().any(|it| markdown.contains(it)) => {
                return None;
            }
            Self::AllEscapes => markdown
                .chars()
                .map(|c| match c.is_ascii_punctuation() {
                    true => format!("\\{c}"),
                    false => c.to_string(),
                })
                .collect(),
            Self::WideSpaces => markdown.replace(' ', "  "),
            Self::DeepLines => markdown.replace('\n', "\n  "),
            Self::OtherLineEnds => markdown.replace('\n', "\r\n"),
        })
    }
}

/// From one word of a text to another one, without the white space around them. `None` if a character that is written
/// with several is at an end of it and is white space.
fn stretch(markdown: &str, from: Index, words: usize) -> Option<&str> {
    let all: Vec<&str> = markdown.split_whitespace().collect();
    if all.is_empty() {
        return None;
    }
    let first = from.index(all.len());
    let last = all.get(first + words).or(all.last())?;
    let start = all.get(first)?.as_ptr().addr() - markdown.as_ptr().addr();
    let end = last.as_ptr().addr() - markdown.as_ptr().addr() + last.len();
    let stretch = markdown.get(start..end)?;
    let is_open = stretch.starts_with("&#")
        || stretch.ends_with(';') && stretch.contains("&#")
        || stretch.ends_with('\\');
    (!is_open).then_some(stretch)
}

/// What is put in the place of `old`: all that Markdown has, and what was there with more around it.
fn new_text(old: &str) -> impl Strategy<Value = String> + use<> {
    let changed = [
        format!("`{old}`"),
        format!("*{old}*"),
        format!("{old}\n    - c"),
        format!("{old}\n- c\n  - d"),
        format!("- {old}\n\nmore"),
        format!("```\n{old}\n```"),
        "w".to_owned(),
        String::new(),
    ];
    prop_oneof![
        select(changed.to_vec()),
        any_markdown().prop_map(|(markdown, _)| markdown)
    ]
}

/// A page, a stretch of its Markdown, the same with a slip, and what is to be there.
fn any_exchange() -> impl Strategy<Value = (Vec<Block>, String, String, String)> {
    let page = (
        any_blocks(),
        any::<Index>(),
        0..12_usize,
        select(&Slip::ALL[..]),
    );
    let exchange = page.prop_filter_map("no stretch", |(blocks, from, words, slip)| {
        let markdown = render(&blocks, &names()).unwrap().markdown;
        let exact = stretch(&markdown, from, words)?;
        let old = slip.on(exact)?;
        // What is there as it is written is another matter.
        (!markdown.contains(&old)).then(|| (blocks, exact.to_owned(), old))
    });
    exchange.prop_flat_map(|(blocks, exact, old)| {
        let new = new_text(&old);
        new.prop_map(move |new| (blocks.clone(), exact.clone(), old.clone(), new))
    })
}

/// All that a person reads in a block.
fn letters(block: &Block) -> String {
    let of_line = |line: &[Inline]| -> String {
        let text = line.iter().map(|inline| match inline {
            Inline::Text { text, .. } => text.as_str(),
            Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => "\n",
        });
        text.collect()
    };
    if let BlockContent::Code { text, .. } = &block.content {
        return text.clone();
    }
    if let BlockContent::Table { rows } = &block.content {
        let cells = rows.iter().flat_map(|row| &row.cells);
        return cells.map(|cell| of_line(&cell.text) + "|").collect();
    }
    of_line(block.content.as_line().unwrap().1)
}

/// Lines with signs of which Markdown writes some with an escape, and the letters of how HTML writes them.
fn signs() -> impl Strategy<Value = Vec<Block>> {
    let line = "[ab lt&*_#~\\\\\\[\\]3mp]{1,10}";
    let content = (0..4_u8, line, line).prop_map(|(kind, line, other)| match kind {
        0 => code(None, &line),
        1 => bulleted(&line),
        2 => table(&[&[&line, &other], &[&other, &line]]),
        _ => paragraph(&line),
    });
    vec(content, 1..5).prop_map(|blocks| page(blocks.into_iter().map(|it| (0, it)).collect()))
}

proptest! {
    #![proptest_config(ProptestConfig {
        max_global_rejects: 100_000,
        ..ProptestConfig::with_cases(1_000)
    })]

    /// **A piece that is not written as the page has it does what it does if it is, or nothing.** Then it is quoted, and
    /// what is quoted does it.
    #[test]
    fn a_piece_with_a_slip_ends_like_the_exact_one((blocks, exact, old, new) in any_exchange()) {
        let wanted = exchange(&blocks, &[(&exact, &new)]);
        match exchange(&blocks, &[(&old, &new)]) {
            Ok(rewritten) => match wanted {
                Ok(wanted) => prop_assert_eq!(rewritten, wanted, "{:?} for {:?}", old, exact),
                // Its letters are also the beginning of something else, such as two dots of three.
                Err(error) => {
                    let is_several = matches!(error, RewriteError::NotOne { why: NotOne::Several { .. }, .. });
                    prop_assert!(is_several, "{:?}: {}", exact, error);
                }
            },
            Err(RewriteError::Unlike { piece: 1, written: Written::Whole(written) }) => {
                prop_assert_eq!(&written, &exact, "{:?}", old);
                prop_assert!(wanted.is_ok(), "{:?}: {:?}", exact, wanted);
            }
            Err(RewriteError::Unlike { .. } | RewriteError::NotOne { why: NotOne::Several { .. }, .. }) => {}
            Err(error) => prop_assert!(false, "{:?} for {:?}: {}", old, exact, error),
        }
    }

    /// The blocks around the one with the piece stay as they are, and so does what is beside it in there.
    #[test]
    fn a_piece_without_its_escapes_touches_one_block(nodes in any_page(), place in any::<Index>()) {
        let with = |number: u8| sentence(vec![
            marked("some", &[colored()]), text(&format!(" *** 5 * {number} <unique>")),
        ]);
        let place = place.index(nodes.len() + 1);
        let mut nodes = nodes;
        nodes.splice(place..place, write(&[block("u", 0, with(3))]).unwrap());
        let blocks = read(&support::page(nodes).tree().unwrap());
        let rewritten = exchange(&blocks, &[("5 * 3 <unique>", "5 * 4 <unique>")]).unwrap();
        prop_assert_eq!(rewritten.lost, Losses::new());
        let parts = |blocks: Vec<Block>| -> Vec<_> {
            blocks.into_iter().map(|block| (block.id, block.content)).collect()
        };
        let mut want = blocks;
        let changed = want.iter_mut().find(|block| block.content == with(3)).unwrap();
        changed.content = with(4);
        prop_assert_eq!(parts(rewritten.blocks), parts(want));
    }

    /// Whatever a sign is written with: as many of them are another as was said, and no other letter is.
    #[test]
    fn a_sign_that_is_exchanged_everywhere_takes_nothing_along(
        blocks in signs(),
        sign in select(&["*", "&", "_", "#", "~", "\\", "[", "]", "a", "l", "t", "m", "p", "3"][..]),
    ) {
        let have: Vec<String> = blocks.iter().map(letters).collect();
        let count = |texts: &[String], what: &str| -> usize {
            texts.iter().map(|text| text.matches(what).count()).sum()
        };
        match everywhere(&blocks, sign, "Z") {
            Ok(rewritten) => {
                let now: Vec<String> = rewritten.blocks.iter().map(letters).collect();
                let back: Vec<String> = now.iter().map(|text| text.replace('Z', sign)).collect();
                prop_assert_eq!(&back, &have);
                let [Exchanged::Everywhere { places, alike }] = rewritten.exchanged[..] else {
                    panic!("one piece, everywhere");
                };
                prop_assert_eq!(count(&now, "Z"), places);
                prop_assert_eq!(count(&have, sign), places + alike);
            }
            Err(RewriteError::Unlike { written: Written::Whole(written), .. }) => {
                let rewritten = everywhere(&blocks, &written, "Z");
                prop_assert!(rewritten.is_ok(), "{:?}: {:?}", written, rewritten);
            }
            Err(RewriteError::NotOne { why: NotOne::Nowhere { .. }, .. }) => {
                prop_assert_eq!(count(&have, sign), 0);
            }
            Err(RewriteError::NotOne { why: NotOne::Several { found, .. }, .. }) => {
                prop_assert_eq!(count(&have, sign), found);
            }
            Err(error) => prop_assert!(false, "{}", error),
        }
    }
}
