//! What must hold for any page that is changed through its Markdown.

use std::collections::BTreeMap;

use proptest::collection::vec;
use proptest::prelude::*;
use zettel_api::{Block, BlockContent, Inline, Mark, MarkdownLoss};
use zettel_doc::blocks::{read, replace, write};
use zettel_doc::engine::{DocEngine, Edit, NodePath};
use zettel_doc::markdown::{Losses, render};

use crate::generate::{any_markdown, any_page};
use crate::markdown_rewrite::{colored, exchange, sentence, whole};
use crate::markdown_support::{names, parse};
use crate::support::{self, make, marked, text, without_ids};

/// How much of each thing that Markdown cannot say there is.
fn extras(blocks: &[Block]) -> BTreeMap<MarkdownLoss, usize> {
    let mut extras = BTreeMap::new();
    let mut add = |loss, amount| *extras.entry(loss).or_default() += amount;
    for block in blocks {
        let mut lines: Vec<&[Inline]> = Vec::new();
        lines.extend(block.content.as_line().map(|(_, line)| line));
        if let BlockContent::Table { rows } = &block.content {
            let cells = rows.iter().flat_map(|row| &row.cells);
            lines.extend(cells.map(|cell| cell.text.as_slice()));
        }
        if matches!(block.content, BlockContent::Unsupported { .. }) {
            add(MarkdownLoss::UnknownBlock, 1);
        }
        if matches!(block.content, BlockContent::Image { width: Some(_), .. }) {
            add(MarkdownLoss::ImageWidth, 1);
        }
        for inline in lines.into_iter().flatten() {
            let Inline::Text { text, marks } = inline else {
                continue;
            };
            for mark in marks {
                if matches!(mark, Mark::Color { .. }) {
                    add(MarkdownLoss::Color, text.chars().count());
                } else if matches!(mark, Mark::Comment { .. }) {
                    add(MarkdownLoss::Comment, text.chars().count());
                }
            }
        }
    }
    extras
}

/// Lines of Markdown changed at random, as a careless program might.
fn changed(markdown: &str, changes: &[(u8, prop::sample::Index, String)]) -> String {
    let mut lines: Vec<String> = markdown.lines().map(str::to_owned).collect();
    for (what, place, new) in changes {
        let place = place.index(lines.len() + 1);
        if place == lines.len() {
            lines.push(new.clone());
            continue;
        }
        match what {
            0 => {
                lines.remove(place);
            }
            1 => lines.insert(place, lines[place].clone()),
            2 => lines.insert(place, new.clone()),
            3 => lines[place].push_str(new),
            4 => {
                let line = lines.remove(place);
                lines.insert(place / 2, line);
            }
            _ => {
                let last = lines[place].pop();
                lines[place].insert_str(0, if last.is_some() { "x" } else { "" });
            }
        }
    }
    lines.join("\n")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1_000))]

    #[test]
    fn an_unchanged_page_gets_no_edit_at_all(nodes in any_page()) {
        let tree = support::page(nodes).tree().unwrap();
        let blocks = read(&tree);
        let rendered = render(&blocks, &names()).unwrap();
        let rewritten = whole(&blocks, &rendered.markdown);
        prop_assert_eq!(rewritten.lost, Losses::new());
        prop_assert_eq!(replace(&tree, &rewritten.blocks).unwrap(), vec![]);
        prop_assert_eq!(rewritten.blocks, blocks);
    }

    #[test]
    fn one_word_touches_one_block(nodes in any_page(), place in any::<prop::sample::Index>()) {
        let word = support::block("u", 0, sentence(vec![
            marked("some", &[colored()]), text(" unique word"),
        ]));
        let place = place.index(nodes.len() + 1);
        let mut nodes = nodes;
        nodes.splice(place..place, write(&[word]).unwrap());
        let mut page = support::page(nodes);
        let tree = page.tree().unwrap();
        let blocks = read(&tree);
        let rewritten = exchange(&blocks, &[("unique", "single")]).unwrap();
        prop_assert_eq!(rewritten.lost, Losses::new());
        let edits = replace(&tree, &rewritten.blocks).unwrap();
        prop_assert_eq!(edits.len(), 1, "{:?}", edits);
        let is_there = matches!(&edits[0], Edit::ReplaceText { text, .. } if *text == NodePath::from([place, 0]));
        prop_assert!(is_there, "{:?}", edits);
        make(&mut page, &edits);
        let after = read(&page.tree().unwrap());
        prop_assert_eq!(without_ids(&after), without_ids(&rewritten.blocks));
    }

    #[test]
    fn the_result_is_what_was_sent(
        nodes in any_page(),
        changes in vec((0..6_u8, any::<prop::sample::Index>(), any_markdown()), 0..4),
    ) {
        let mut page = support::page(nodes);
        let tree = page.tree().unwrap();
        let blocks = read(&tree);
        let changes: Vec<_> = changes
            .into_iter()
            .map(|(what, place, (new, _))| (what, place, new))
            .collect();
        let markdown = changed(&render(&blocks, &names()).unwrap().markdown, &changes);
        let rewritten = whole(&blocks, &markdown);
        let normal = |blocks: &[Block]| {
            let markdown = render(blocks, &names()).unwrap().markdown;
            parse(&markdown).unwrap().blocks
        };
        let sent = parse(&markdown).unwrap().blocks;
        // A fence around everything is taken off.
        let is_code = |block: &Block| matches!(block.content, BlockContent::Code { .. });
        prop_assume!(sent.len() != 1 || !sent.iter().all(is_code));
        prop_assert_eq!(normal(&rewritten.blocks), normal(&sent), "\n{}", markdown);

        // Whatever is gone is told.
        for (loss, before) in extras(&blocks) {
            let after = extras(&rewritten.blocks).get(&loss).copied().unwrap_or(0);
            prop_assert!(after >= before || rewritten.lost.contains(&loss), "{:?}", loss);
        }

        let edits = replace(&tree, &rewritten.blocks).unwrap();
        make(&mut page, &edits);
        prop_assert_eq!(
            without_ids(&read(&page.tree().unwrap())),
            without_ids(&rewritten.blocks)
        );
    }
}
