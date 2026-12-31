//! Changing code whose long lines are broken through the Markdown of its page.

use zettel_api::{Block, BlockContent, CodeLanguage, LongLines, MarkdownLoss};

use crate::markdown_rewrite::{assert_rewritten, exchange};
use crate::markdown_support::page;
use crate::support::paragraph;

/// Markdown does not say it, so whoever changes the code there leaves it as it is.
#[test]
fn code_keeps_its_long_lines_broken_for_as_long_as_it_is_code() {
    let code = |language: &str, text: &str| BlockContent::Code {
        language: Some(CodeLanguage::try_from(language.to_owned()).unwrap()),
        long_lines: LongLines::Wrap,
        text: text.to_owned(),
    };
    let current = page(vec![(0, code("rust", "let a;"))]);
    let mut wanted = current.clone();

    wanted[0].content = code("rust", "let b;");
    let rewritten = exchange(&current, &[("let a;", "let b;")]).unwrap();
    assert_rewritten(rewritten, &wanted, &[]);

    wanted[0].content = code("go", "let a;");
    let rewritten = exchange(&current, &[("```rust", "```go")]).unwrap();
    assert_rewritten(rewritten, &wanted, &[]);

    // A paragraph is another block.
    wanted[0] = Block::new(paragraph("let a;"));
    let rewritten = exchange(&current, &[("```rust\nlet a;\n```", "let a;")]).unwrap();
    assert_rewritten(rewritten, &wanted, &[MarkdownLoss::LongLines]);
}
