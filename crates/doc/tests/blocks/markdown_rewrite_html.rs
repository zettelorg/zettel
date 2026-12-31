//! Changing an HTML block through the Markdown of its page.

use zettel_api::{BlockContent, CodeLanguage, HtmlHeight, LongLines, MarkdownLoss};

use crate::markdown_rewrite::{assert_rewritten, exchange};
use crate::markdown_support::page;

/// The words behind the fence say which of the two it is, and the block stays the same one.
#[test]
fn an_html_block_keeps_its_height_and_can_become_code() {
    let html = |height: Option<u16>, text: &str| BlockContent::Html {
        height: height.map(|height| HtmlHeight::try_from(height).unwrap()),
        text: text.to_owned(),
    };
    let code = BlockContent::Code {
        language: Some(CodeLanguage::try_from("html".to_owned()).unwrap()),
        long_lines: LongLines::default(),
        text: "<b>a</b>".to_owned(),
    };
    let current = page(vec![(0, html(Some(240), "<b>a</b>"))]);
    let mut wanted = current.clone();

    wanted[0].content = html(Some(240), "<b>new</b>");
    let rewritten = exchange(&current, &[("a</b>", "new</b>")]).unwrap();
    assert_rewritten(rewritten, &wanted, &[]);

    wanted[0].content = code;
    let rewritten = exchange(&current, &[("html preview", "html")]).unwrap();
    assert_rewritten(rewritten, &wanted, &[MarkdownLoss::HtmlHeight]);

    let current = wanted.clone();
    wanted[0].content = html(None, "<b>a</b>");
    let rewritten = exchange(&current, &[("```html", "```html preview")]).unwrap();
    assert_rewritten(rewritten, &wanted, &[]);
}
