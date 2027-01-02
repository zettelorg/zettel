//! Formulas that no page draws.
//!
//! Whether a formula has a mistake is only known where it is drawn, and its source stands there then. What is too long is known here:
//! it stays as code, and that is told.

use zettel_api::{BlockContent, CodeLanguage, ImportWarning, Inline, Mark, WIRE_LIMITS};
use zettel_doc::blocks::lines_mut;

use super::blocks::Draft;

/// The language of a block that is a formula, and of one that shows the source of one.
const DRAWN: &str = "math";
const SOURCE: &str = "latex";

fn is_too_long(source: &str) -> bool {
    source
        .encode_utf16()
        .nth(WIRE_LIMITS.formula_chars)
        .is_some()
}

/// Makes code of every formula that is longer than one can be.
pub(super) fn check(draft: &mut Draft) {
    let mut refused = 0;
    for block in &mut draft.blocks {
        if let BlockContent::Code { language, text, .. } = &mut block.content {
            let is_drawn = language.as_ref().is_some_and(|it| it.as_str() == DRAWN);
            if is_drawn && is_too_long(text) {
                *language = CodeLanguage::try_from(SOURCE.to_owned()).ok();
                refused += 1;
            }
        }
        for inline in lines_mut(&mut block.content).into_iter().flatten() {
            let Inline::Text { text, marks } = inline else {
                continue;
            };
            if is_too_long(text)
                && let Some(mark) = marks.iter_mut().find(|mark| **mark == Mark::Math)
            {
                *mark = Mark::Code;
                refused += 1;
            }
        }
    }
    draft.tally.add(ImportWarning::FormulaAsText, refused);
}

#[cfg(test)]
mod tests {
    use zettel_api::{Block, LongLines};

    use super::*;

    #[test]
    fn a_formula_that_is_too_long_stays_as_code() {
        let block = |source: &str| {
            Block::new(BlockContent::Code {
                language: CodeLanguage::try_from(DRAWN.to_owned()).ok(),
                long_lines: LongLines::default(),
                text: source.to_owned(),
            })
        };
        let line = |source: &str| {
            let text = Inline::Text {
                text: source.to_owned(),
                marks: vec![Mark::Bold, Mark::Math],
            };
            Block::new(BlockContent::Paragraph { text: vec![text] })
        };
        let (long, most) = ("x".repeat(5_001), "x".repeat(5_000));
        let mut draft = Draft {
            blocks: vec![block(&most), line(&most), block(&long), line(&long)],
            ..Draft::default()
        };
        check(&mut draft);
        assert_eq!(draft.blocks[..2], [block(&most), line(&most)]);
        let told = draft.tally.counts();
        assert_eq!(
            (told[0].warning, told[0].count),
            (ImportWarning::FormulaAsText, 2)
        );
        let rest = format!("{:?}", &draft.blocks[2..]);
        assert!(!rest.contains("Math") && !rest.contains("math") && rest.contains("latex"));
    }
}
