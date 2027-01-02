//! The rows of a database as a block: in Markdown it is a link to the page of the database, with a word behind the address.

use zettel_api::{BlockContent, MarkdownLoss};
use zettel_doc::blocks::{links, read};
use zettel_doc::engine::{Element, TextRun};
use zettel_doc::markdown::Losses;

use crate::markdown_support::{assert_both_ways, names, one, parse};
use crate::support::{PAGE, VIEW, page_id, tree, view_id, without_ids};

fn rows(view: bool) -> BlockContent {
    BlockContent::Database {
        page_id: page_id(),
        view_id: view.then(view_id),
    }
}

#[test]
fn in_markdown_it_is_a_link_that_says_so_and_names_its_view() {
    let title = names().page(page_id()).to_owned();
    assert_both_ways(
        &one(rows(false)),
        &format!("[{title}](zettel:page/{PAGE} \"database\")\n"),
    );
    assert_both_ways(
        &one(rows(true)),
        &format!("[{title}](zettel:page/{PAGE} \"database {VIEW}\")\n"),
    );
}

#[test]
fn whoever_writes_one_can_call_it_what_they_like() {
    for written in [
        format!("[Whatever it is called](zettel:page/{PAGE} \"Database {VIEW}\")"),
        format!(
            "[](zettel:page/{PAGE} \" database  {} \")",
            VIEW.replace('-', "")
        ),
    ] {
        let parsed = parse(&written).unwrap();
        assert_eq!(parsed.blocks, without_ids(&one(rows(true))), "{written}");
        assert_eq!(parsed.lost, Losses::new(), "{written}");
    }
}

#[test]
fn among_other_words_or_with_no_view_that_there_can_be_it_is_a_link() {
    for written in [
        format!("See [this](zettel:page/{PAGE} \"database\")"),
        format!("[this](zettel:page/{PAGE} \"database first\")"),
        "[this](https://example.org \"database\")".to_owned(),
    ] {
        let parsed = parse(&written).unwrap();
        let is_line = matches!(
            &parsed.blocks[..],
            [block] if matches!(block.content, BlockContent::Paragraph { .. })
        );
        assert!(is_line, "{written}: {:?}", parsed.blocks);
        assert!(parsed.lost.contains(&MarkdownLoss::LinkTitle), "{written}");
    }
}

#[test]
fn the_page_names_its_database_and_has_none_of_its_rows() {
    let blocks = one(rows(true));
    let named = links(&blocks);
    assert_eq!(named.pages.into_iter().collect::<Vec<_>>(), [page_id()]);
}

#[test]
fn one_that_names_nothing_or_has_text_in_it_is_none() {
    let nothing = Element::new("databaseBlock");
    let text = nothing
        .clone()
        .with_attribute("pageId", PAGE)
        .with_child(TextRun::new("inside"));
    for element in [nothing, text] {
        let blocks = read(&tree(vec![element.into()]));
        let is_rows = |content: &BlockContent| matches!(content, BlockContent::Database { .. });
        assert!(!blocks.iter().any(|block| is_rows(&block.content)));
    }
}
