//! What must hold for any page that is changed through its Markdown.

use std::collections::{BTreeMap, BTreeSet};

use proptest::collection::vec;
use proptest::prelude::*;
use zettel_api::{
    Block, BlockContent, BlockId, CellSpan, ImageAlign, Indent, Inline, LongLines, Mark,
    MarkdownLoss,
};
use zettel_doc::blocks::{read, replace, write};
use zettel_doc::engine::{DocEngine, Edit, NodePath};
use zettel_doc::markdown::{Losses, render};

use crate::generate::{any_markdown, any_page, any_page_with_marked_code, has_sound_code};
use crate::markdown_rewrite::{colored, exchange, sentence, whole};
use crate::markdown_support::{names, parse};
use crate::support::{self, make, marked, text, without_ids};

/// Everything that Markdown cannot say about each block that has an id of its own: which colours and
/// comments are on its text, and how often it has each other thing.
fn extras(blocks: &[Block]) -> BTreeMap<(BlockId, MarkdownLoss, String), usize> {
    let mut extras = BTreeMap::new();
    let mut ids = BTreeSet::new();
    for block in blocks {
        let Some(id) = block.id.clone().filter(|id| ids.insert(id.clone())) else {
            continue;
        };
        let mut add = |loss, what: String| {
            *extras.entry((id.clone(), loss, what)).or_default() += 1;
        };
        let mut marks = BTreeSet::new();
        let mut line = |line: &[Inline]| {
            for inline in line {
                if let Inline::Text { marks: of_text, .. } = inline {
                    marks.extend(of_text.iter().cloned());
                }
            }
        };
        if let Some((_, text)) = block.content.as_line() {
            line(text);
        }
        if let BlockContent::Table { rows } = &block.content {
            for cell in rows.iter().flat_map(|row| &row.cells) {
                line(&cell.text);
                if (cell.columns, cell.rows) != (CellSpan::MIN, CellSpan::MIN) {
                    let span = format!("{:?} {:?}", cell.columns, cell.rows);
                    add(MarkdownLoss::TableLayout, span);
                }
            }
        }
        if let BlockContent::Unsupported { name, text } = &block.content {
            add(MarkdownLoss::UnknownBlock, format!("{name} {text}"));
        }
        if let BlockContent::Image {
            width: Some(width), ..
        } = &block.content
        {
            add(MarkdownLoss::ImageWidth, format!("{width:?}"));
        }
        if let BlockContent::Image { align, .. } = &block.content
            && *align != ImageAlign::Start
        {
            add(MarkdownLoss::ImageAlign, format!("{align:?}"));
        }
        if let BlockContent::Code {
            long_lines: LongLines::Wrap,
            ..
        } = &block.content
        {
            add(MarkdownLoss::LongLines, "Wrap".to_owned());
        }
        if let BlockContent::Html {
            height: Some(height),
            ..
        } = &block.content
        {
            add(MarkdownLoss::HtmlHeight, format!("{height:?}"));
        }
        for mark in marks {
            if matches!(mark, Mark::Color { .. }) {
                add(MarkdownLoss::Color, format!("{mark:?}"));
            } else if matches!(mark, Mark::Comment { .. }) {
                add(MarkdownLoss::Comment, format!("{mark:?}"));
            }
        }
    }
    extras
}

/// The indent of each block with an id of its own, and its level in Markdown.
fn levels(blocks: &[Block]) -> BTreeMap<BlockId, (Indent, Indent)> {
    let markdown = render(blocks, &names()).unwrap().markdown;
    let plain = parse(&markdown).unwrap().blocks;
    let mut levels = BTreeMap::new();
    for (block, plain) in blocks.iter().zip(plain) {
        if let Some(id) = &block.id {
            levels
                .entry(id.clone())
                .or_insert((block.indent, plain.indent));
        }
    }
    levels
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
        nodes in any_page_with_marked_code(),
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
        prop_assert_eq!(normal(&rewritten.blocks), normal(&sent), "\n{}", markdown);

        // Whatever is gone is told.
        let still_there = render(&rewritten.blocks, &names()).unwrap().lost;
        for loss in render(&blocks, &names()).unwrap().lost {
            // A level that a block had goes with the block. Those that are still there are below.
            if loss == MarkdownLoss::Nesting {
                continue;
            }
            let is_told = still_there.contains(&loss) || rewritten.lost.contains(&loss);
            prop_assert!(is_told, "{:?}\n{}", loss, markdown);
        }
        let before = levels(&blocks);
        for (id, (indent, level)) in levels(&rewritten.blocks) {
            if let Some((old_indent, old_level)) = before.get(&id)
                && level == *old_level
                && indent < *old_indent
            {
                prop_assert!(rewritten.lost.contains(&MarkdownLoss::Nesting), "{:?}\n{}", id, markdown);
            }
        }
        let after = extras(&rewritten.blocks);
        for (extra, before) in extras(&blocks) {
            let is_there = after.get(&extra).is_some_and(|after| *after >= before);
            let is_told = is_there || rewritten.lost.contains(&extra.1);
            prop_assert!(is_told, "{:?}
{}", extra, markdown);
        }

        let edits = replace(&tree, &rewritten.blocks).unwrap();
        make(&mut page, &edits);
        prop_assert!(has_sound_code(&page.tree().unwrap()));
        prop_assert_eq!(
            without_ids(&read(&page.tree().unwrap())),
            without_ids(&rewritten.blocks)
        );
    }
}
